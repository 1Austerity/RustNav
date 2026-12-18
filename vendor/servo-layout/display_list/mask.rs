/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: `mask-image`, `clip-path` con `polygon()` o `path()` y
//! `background-clip: text`.
//!
//! WebRender sabe recortar con una imagen de un solo canal, así que las máscaras se dibujan
//! aquí, en la CPU, y se guardan mientras se sigan usando. Para el texto no hay recorte
//! posible: se pinta por franjas, cada una con el color que el fondo tiene en ese sitio.

use std::collections::HashMap;
use std::sync::Arc;

use app_units::Au;
use euclid::{Point2D, Size2D};
use malloc_size_of_derive::MallocSizeOf;
use net_traits::image_cache::Image as CachedImage;
use paint_api::{CrossProcessPaintApi, SerializableImageData};
use pixels::{PixelFormat, RasterImage};
use servo_base::generic_channel::GenericSharedMemory;
use servo_base::id::{ScrollTreeNodeId, WebViewId};
use style::computed_values::mask_composite::single_value::T as MaskComposite;
use style::computed_values::mask_mode::single_value::T as MaskMode;
use style::dom::OpaqueNode;
use style::properties::ComputedValues;
use style::values::computed::basic_shape::{BasicShape, ClipPath};
use style::values::computed::image::Image;
use style::values::generics::basic_shape::{
    ArcSize, ArcSweep, CommandEndPoint, ControlPoint, FillRule, GenericPathOrShapeFunction,
    GenericShapeCommand, ShapeBox, ShapeGeometryBox,
};
use style::values::specified::background::{BackgroundClip, BackgroundOrigin};
use webrender_api::units::{DeviceIntSize, LayoutPoint, LayoutRect, LayoutSize};
use webrender_api::{self as wr, BorderRadius, ClipChainId, ImageKey};

use super::background::{Tiling, get_cyclic, layout_tiling};
use super::conversions::ToWebRender;
use super::gradient::{self, GradientShape, ResolvedGradient};
use super::paint_traversal::TraversalState;
use super::{BuilderForBoxFragment, DisplayListBuilder, offset_radii, rgba};
use crate::context::{ImageResolver, ResolvedImage};
use crate::fragment_tree::{BoxFragment, BoxFragmentWithStyle, TextFragment};
use crate::geom::PhysicalPoint;
use crate::replaced::NaturalSizes;

/// Píxeles que puede tener una máscara. Las mayores se dibujan a menos resolución.
const MAX_MASK_AREA: f32 = 2_000_000.;
const MAX_MASK_SIDE: f32 = 4096.;
/// Listas de dibujo seguidas sin usar una máscara antes de soltarla.
const UNUSED_BUILDS_BEFORE_DROPPING: u64 = 12;
/// Claves de imagen que se piden de una vez.
const IMAGE_KEY_BATCH: usize = 16;

// ---------------------------------------------------------------------------
// Caché de máscaras
// ---------------------------------------------------------------------------

struct CachedMask {
    key: ImageKey,
    last_used: u64,
}

/// Las máscaras que ya tiene la gráfica, según los datos con los que se dibujaron.
#[derive(Default)]
pub(crate) struct MaskImageCache {
    masks: HashMap<Vec<u32>, CachedMask>,
    spare_keys: Vec<ImageKey>,
    build: u64,
}

impl MaskImageCache {
    pub(crate) fn begin_display_list(&mut self) {
        self.build += 1;
    }

    /// Se llama cuando la lista nueva ya está enviada.
    pub(crate) fn finish_display_list(&mut self, paint_api: &CrossProcessPaintApi) {
        let build = self.build;
        self.masks.retain(|_, mask| {
            let keep = build - mask.last_used < UNUSED_BUILDS_BEFORE_DROPPING;
            if !keep {
                paint_api.delete_image(mask.key);
            }
            keep
        });
    }

    pub(crate) fn clear(&mut self, paint_api: &CrossProcessPaintApi) {
        for (_, mask) in self.masks.drain() {
            paint_api.delete_image(mask.key);
        }
    }

    fn image_key(
        &mut self,
        paint_api: &CrossProcessPaintApi,
        webview_id: WebViewId,
    ) -> Option<ImageKey> {
        if self.spare_keys.is_empty() {
            // Cada clave cuesta una ida y vuelta con el hilo que pinta. Pidiendo varias a la
            // vez, una página con muchos iconos solo espera una.
            std::thread::scope(|scope| {
                let requests: Vec<_> = (0..IMAGE_KEY_BATCH)
                    .map(|_| {
                        let paint_api = paint_api.clone();
                        scope.spawn(move || paint_api.generate_image_key_blocking(webview_id))
                    })
                    .collect();
                self.spare_keys.extend(
                    requests
                        .into_iter()
                        .filter_map(|request| request.join().ok().flatten()),
                );
            });
        }
        self.spare_keys.pop()
    }

    fn get_or_draw(
        &mut self,
        paint_api: &CrossProcessPaintApi,
        webview_id: WebViewId,
        description: Vec<u32>,
        size: Size2D<usize, ()>,
        draw: impl FnOnce() -> Vec<u8>,
    ) -> Option<ImageKey> {
        let build = self.build;
        if let Some(mask) = self.masks.get_mut(&description) {
            mask.last_used = build;
            return Some(mask.key);
        }

        let key = self.image_key(paint_api, webview_id)?;
        let pixels = draw();
        debug_assert_eq!(pixels.len(), size.width * size.height);
        paint_api.add_image(
            key,
            wr::ImageDescriptor::new(
                size.width as i32,
                size.height as i32,
                wr::ImageFormat::R8,
                wr::ImageDescriptorFlags::empty(),
            ),
            SerializableImageData::Raw(GenericSharedMemory::from_bytes(&pixels)),
            false,
        );
        self.masks.insert(
            description,
            CachedMask {
                key,
                last_used: build,
            },
        );
        Some(key)
    }
}

// ---------------------------------------------------------------------------
// Capas: lo que pinta una imagen de CSS, evaluado punto a punto
// ---------------------------------------------------------------------------

enum LayerSource {
    Gradient(ResolvedGradient),
    Color([f32; 4]),
    Image(RasterImage),
    /// Una imagen ya llevada al tamaño de la baldosa, solo con su opacidad.
    Coverage(Plane),
}

struct Layer {
    source: LayerSource,
    tiling: Tiling,
    clip: LayoutRect,
    radii: BorderRadius,
}

impl Layer {
    /// El color, con el alfa premultiplicado, en un punto de la página.
    fn sample(&self, point: LayoutPoint, pixel: LayoutSize) -> [f32; 4] {
        let coverage = rounded_rect_coverage(&self.clip, &self.radii, point, pixel);
        if coverage <= 0. {
            return [0.; 4];
        }
        let Some((local, coverage)) = self.tile_position(point, pixel, coverage) else {
            return [0.; 4];
        };
        let color = match &self.source {
            LayerSource::Gradient(gradient) => gradient.sample(local),
            LayerSource::Color(color) => *color,
            LayerSource::Image(image) => {
                sample_raster_image(image, local.x / self.tiling.tile_size.width, local.y / self.tiling.tile_size.height)
            },
            LayerSource::Coverage(plane) => {
                let value = plane.sample(
                    local.x / self.tiling.tile_size.width,
                    local.y / self.tiling.tile_size.height,
                );
                [value; 4]
            },
        };
        color.map(|channel| channel * coverage)
    }

    fn tile_position(
        &self,
        point: LayoutPoint,
        pixel: LayoutSize,
        coverage: f32,
    ) -> Option<(LayoutPoint, f32)> {
        let Tiling {
            bounds,
            tile_size,
            tile_spacing,
            repeat,
        } = &self.tiling;
        let coverage = coverage *
            rounded_rect_coverage(bounds, &BorderRadius::zero(), point, pixel);
        if coverage <= 0. {
            return None;
        }
        let mut local = (point - bounds.min).to_point();
        if *repeat {
            local.x = local.x.rem_euclid(tile_size.width + tile_spacing.width);
            local.y = local.y.rem_euclid(tile_size.height + tile_spacing.height);
            if local.x > tile_size.width || local.y > tile_size.height {
                return None;
            }
        }
        local.x = local.x.clamp(0., tile_size.width);
        local.y = local.y.clamp(0., tile_size.height);
        Some((local, coverage))
    }

    /// Añade a la descripción todo lo que cambia el dibujo, relativo a `origin`.
    fn describe(&self, origin: LayoutPoint, description: &mut Vec<u32>) {
        // Un dieciseisavo de píxel basta para distinguir dos máscaras.
        let mut push = |value: f32| description.push((value * 16.).round() as i32 as u32);
        for rect in [&self.tiling.bounds, &self.clip] {
            push(rect.min.x - origin.x);
            push(rect.min.y - origin.y);
            push(rect.width());
            push(rect.height());
        }
        for size in [
            self.tiling.tile_size,
            self.tiling.tile_spacing,
            self.radii.top_left,
            self.radii.top_right,
            self.radii.bottom_left,
            self.radii.bottom_right,
        ] {
            push(size.width);
            push(size.height);
        }
        description.push(self.tiling.repeat as u32);
        match &self.source {
            LayerSource::Gradient(gradient) => {
                let values = match gradient.shape {
                    GradientShape::Linear { start, end } => [1., start.x, start.y, end.x, end.y],
                    GradientShape::Radial { center, radii } => {
                        [2., center.x, center.y, radii.width, radii.height]
                    },
                    GradientShape::Conic { center, angle } => [3., center.x, center.y, angle, 0.],
                };
                description.extend(values.map(f32::to_bits));
                description.push((gradient.extend_mode == wr::ExtendMode::Repeat) as u32);
                description.push(gradient.stops.len() as u32);
                for stop in &gradient.stops {
                    let color = stop.color;
                    description.extend(
                        [stop.offset, color.r, color.g, color.b, color.a].map(f32::to_bits),
                    );
                }
            },
            LayerSource::Color(color) => {
                description.push(4);
                description.extend(color.map(f32::to_bits));
            },
            LayerSource::Image(_) => description.push(5),
            LayerSource::Coverage(plane) => {
                description.push(6);
                description.extend(plane.identity);
            },
        }
    }

    /// Si el valor no cambia al moverse en horizontal, y lo mismo en vertical, dentro de `rect`.
    fn constant_axes(&self, rect: &LayoutRect) -> (bool, bool) {
        let covers = |outer: &LayoutRect| {
            let outer = outer.inflate(0.01, 0.01);
            (
                outer.min.x <= rect.min.x && outer.max.x >= rect.max.x,
                outer.min.y <= rect.min.y && outer.max.y >= rect.max.y,
            )
        };
        if !self.radii.is_zero() {
            return (false, false);
        }
        let (bounds_x, bounds_y) = covers(&self.tiling.bounds);
        let (clip_x, clip_y) = covers(&self.clip);
        let single_x = !self.tiling.repeat || self.tiling.tile_size.width >= rect.width() - 0.01;
        let single_y = !self.tiling.repeat || self.tiling.tile_size.height >= rect.height() - 0.01;
        let (source_x, source_y) = match &self.source {
            LayerSource::Color(_) => (true, true),
            LayerSource::Gradient(ResolvedGradient {
                shape: GradientShape::Linear { start, end },
                ..
            }) => (
                (start.x - end.x).abs() < 0.001,
                (start.y - end.y).abs() < 0.001,
            ),
            _ => (false, false),
        };
        (
            source_x && bounds_x && clip_x && single_x,
            source_y && bounds_y && clip_y && single_y,
        )
    }
}

/// Un solo canal, de 0 a 1.
struct Plane {
    width: usize,
    height: usize,
    values: Vec<f32>,
    identity: [u32; 5],
}

impl Plane {
    /// Interpola en la posición dada como fracción del ancho y del alto.
    fn sample(&self, x: f32, y: f32) -> f32 {
        let (x0, x1, fraction_x) = interpolation(x, self.width);
        let (y0, y1, fraction_y) = interpolation(y, self.height);
        let value = |x: usize, y: usize| self.values[y * self.width + x];
        let top = value(x0, y0) + (value(x1, y0) - value(x0, y0)) * fraction_x;
        let bottom = value(x0, y1) + (value(x1, y1) - value(x0, y1)) * fraction_x;
        top + (bottom - top) * fraction_y
    }

    /// La opacidad (o la luminancia) de una imagen, reducida o ampliada al tamaño pedido.
    fn from_image(image: &RasterImage, size: DeviceIntSize, luminance: bool) -> Option<Self> {
        let width = image.metadata.width as usize;
        let height = image.metadata.height as usize;
        if width == 0 || height == 0 {
            return None;
        }
        let mut values = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let [red, green, blue, alpha] = read_pixel(image, x, y);
                values.push(if luminance {
                    0.2126 * red + 0.7152 * green + 0.0722 * blue
                } else {
                    alpha
                });
            }
        }
        let (new_width, new_height) = (size.width.max(1) as usize, size.height.max(1) as usize);
        let values = resize_rows(&values, width, height, new_width);
        let values = transpose(&values, new_width, height);
        let values = resize_rows(&values, height, new_width, new_height);
        let values = transpose(&values, new_height, new_width);

        let address = Arc::as_ptr(&image.bytes) as u64;
        let (first, second) = image.id.map_or(
            (address as u32, (address >> 32) as u32),
            |key| (key.0.0, key.1),
        );
        Some(Self {
            width: new_width,
            height: new_height,
            values,
            identity: [
                first,
                second,
                new_width as u32,
                new_height as u32,
                luminance as u32,
            ],
        })
    }
}

fn interpolation(position: f32, length: usize) -> (usize, usize, f32) {
    let position = (position * length as f32 - 0.5).clamp(0., (length - 1) as f32);
    let start = position as usize;
    (
        start,
        (start + 1).min(length - 1),
        position - start as f32,
    )
}

/// Reescala cada fila con un filtro triangular, que al reducir promedia todos los píxeles.
fn resize_rows(values: &[f32], width: usize, height: usize, new_width: usize) -> Vec<f32> {
    if width == new_width {
        return values.to_vec();
    }
    let scale = width as f32 / new_width as f32;
    let radius = scale.max(1.);
    let weights: Vec<(usize, Vec<f32>)> = (0..new_width)
        .map(|x| {
            let center = (x as f32 + 0.5) * scale - 0.5;
            let start = (center - radius).ceil().max(0.) as usize;
            let end = ((center + radius).floor() as usize).min(width - 1);
            let start = start.min(end);
            let mut weights: Vec<f32> = (start..=end)
                .map(|source| (1. - (source as f32 - center).abs() / radius).max(0.))
                .collect();
            let total: f32 = weights.iter().sum();
            if total > 0. {
                weights.iter_mut().for_each(|weight| *weight /= total);
            } else {
                weights[0] = 1.;
            }
            (start, weights)
        })
        .collect();
    let mut resized = Vec::with_capacity(new_width * height);
    for row in values.chunks_exact(width) {
        resized.extend(weights.iter().map(|(start, weights)| {
            weights
                .iter()
                .zip(&row[*start..])
                .map(|(weight, value)| weight * value)
                .sum::<f32>()
        }));
    }
    resized
}

fn transpose(values: &[f32], width: usize, height: usize) -> Vec<f32> {
    (0..width)
        .flat_map(|x| (0..height).map(move |y| values[y * width + x]))
        .collect()
}

/// Un píxel del primer fotograma, con el alfa premultiplicado.
fn read_pixel(image: &RasterImage, x: usize, y: usize) -> [f32; 4] {
    let start = image.frames.first().map_or(0, |frame| frame.byte_range.start);
    let width = image.metadata.width as usize;
    let channels = match image.format {
        PixelFormat::K8 => 1,
        PixelFormat::KA8 => 2,
        PixelFormat::RGB8 => 3,
        PixelFormat::RGBA8 | PixelFormat::BGRA8 => 4,
    };
    let index = start + (y * width + x) * channels;
    let Some(pixel) = image.bytes.get(index..index + channels) else {
        return [0.; 4];
    };
    let channel = |index: usize| pixel[index] as f32 / 255.;
    match image.format {
        PixelFormat::K8 => [channel(0), channel(0), channel(0), 1.],
        PixelFormat::KA8 => [channel(0), channel(0), channel(0), channel(1)],
        PixelFormat::RGB8 => [channel(0), channel(1), channel(2), 1.],
        PixelFormat::RGBA8 => [channel(0), channel(1), channel(2), channel(3)],
        PixelFormat::BGRA8 => [channel(2), channel(1), channel(0), channel(3)],
    }
}

fn sample_raster_image(image: &RasterImage, x: f32, y: f32) -> [f32; 4] {
    let width = image.metadata.width as usize;
    let height = image.metadata.height as usize;
    if width == 0 || height == 0 {
        return [0.; 4];
    }
    let (x0, x1, fraction_x) = interpolation(x, width);
    let (y0, y1, fraction_y) = interpolation(y, height);
    let corners = [
        read_pixel(image, x0, y0),
        read_pixel(image, x1, y0),
        read_pixel(image, x0, y1),
        read_pixel(image, x1, y1),
    ];
    std::array::from_fn(|channel| {
        let top = corners[0][channel] + (corners[1][channel] - corners[0][channel]) * fraction_x;
        let bottom = corners[2][channel] + (corners[3][channel] - corners[2][channel]) * fraction_x;
        top + (bottom - top) * fraction_y
    })
}

/// Qué parte de un píxel centrado en `point` queda dentro de un rectángulo redondeado.
fn rounded_rect_coverage(
    rect: &LayoutRect,
    radii: &BorderRadius,
    point: LayoutPoint,
    pixel: LayoutSize,
) -> f32 {
    let axis = |min: f32, max: f32, center: f32, size: f32| {
        (((center + size / 2.).min(max) - (center - size / 2.).max(min)) / size).clamp(0., 1.)
    };
    let coverage = axis(rect.min.x, rect.max.x, point.x, pixel.width) *
        axis(rect.min.y, rect.max.y, point.y, pixel.height);
    if coverage <= 0. || radii.is_zero() {
        return coverage;
    }
    let left = point.x - rect.min.x;
    let right = rect.max.x - point.x;
    let top = point.y - rect.min.y;
    let bottom = rect.max.y - point.y;
    for (radius, x, y) in [
        (radii.top_left, left, top),
        (radii.top_right, right, top),
        (radii.bottom_left, left, bottom),
        (radii.bottom_right, right, bottom),
    ] {
        if radius.width <= 0. || radius.height <= 0. || x >= radius.width || y >= radius.height {
            continue;
        }
        let distance = ((radius.width - x) / radius.width).hypot((radius.height - y) / radius.height);
        let radius = radius.width.min(radius.height);
        return coverage * ((1. - distance) * radius / pixel.width + 0.5).clamp(0., 1.);
    }
    coverage
}

// ---------------------------------------------------------------------------
// Máscaras
// ---------------------------------------------------------------------------

/// Lo que hay que recortar de un contexto de apilamiento.
pub(super) enum MaskClip {
    None,
    /// Solo se ve lo que deja pasar este recorte.
    Clip(ClipChainId),
}

/// Si el estilo necesita un recorte que se dibuja en este módulo.
pub(super) fn style_has_mask(style: &ComputedValues) -> bool {
    let svg = style.get_svg();
    svg.mask_image
        .0
        .iter()
        .any(|image| !matches!(image, Image::None)) ||
        clip_path_needs_mask(&svg.clip_path)
}

fn clip_path_needs_mask(clip_path: &ClipPath) -> bool {
    matches!(
        clip_path,
        ClipPath::Shape(shape, _)
            if matches!(**shape, BasicShape::Polygon(_) |
                BasicShape::PathOrShape(GenericPathOrShapeFunction::Path(_)))
    )
}

impl DisplayListBuilder<'_> {
    /// Crea los recortes de `mask-image` y de `clip-path` para una caja. `parent` es el
    /// recorte que ya tenía.
    pub(super) fn build_mask_clip(
        &mut self,
        fragment: &BoxFragmentWithStyle<'_>,
        containing_block_origin: PhysicalPoint<Au>,
        scroll_tree_node_id: ScrollTreeNodeId,
        parent: Option<ClipChainId>,
    ) -> MaskClip {
        let style = fragment.style();
        if !style_has_mask(style) {
            return MaskClip::None;
        }
        let fragment_builder = BuilderForBoxFragment::new(fragment, containing_block_origin);
        let mut clip = parent;
        let mut masked = false;
        for mask in [
            self.mask_for_clip_path(&fragment_builder, style),
            self.mask_for_mask_image(&fragment_builder, style),
        ]
        .into_iter()
        .flatten()
        {
            let spatial_id = self.spatial_id(scroll_tree_node_id);
            let clip_id = match mask {
                DrawnMask::Image { key, rect } => self.wr().define_clip_image_mask(
                    spatial_id,
                    wr::ImageMask { image: key, rect },
                    &[],
                    wr::FillRule::Nonzero,
                ),
                DrawnMask::Nothing => self.wr().define_clip_rect(spatial_id, LayoutRect::zero()),
            };
            clip = Some(self.wr().define_clip_chain(clip, [clip_id]));
            masked = true;
        }
        match clip {
            Some(clip) if masked => MaskClip::Clip(clip),
            _ => MaskClip::None,
        }
    }

    fn mask_for_mask_image(
        &mut self,
        fragment_builder: &BuilderForBoxFragment<'_>,
        style: &ComputedValues,
    ) -> Option<DrawnMask> {
        let svg = style.get_svg();
        if svg
            .mask_image
            .0
            .iter()
            .all(|image| matches!(image, Image::None))
        {
            return None;
        }
        // Un `<mask>` de la propia página no se sabe dibujar: mejor verlo sin máscara.
        if svg.mask_image.0.iter().any(is_reference_to_element) {
            return None;
        }

        let scale = self.device_pixel_ratio.get();
        let node = fragment_builder.fragment.base.tag.map(|tag| tag.node);
        let image_resolver = self.image_resolver.clone();
        let mut layers: Vec<(Option<Layer>, MaskComposite)> = Vec::new();
        for (index, image) in svg.mask_image.0.iter().enumerate() {
            let (clip, radii) = clip_area(
                fragment_builder,
                *get_cyclic(&svg.mask_clip.0, index),
            );
            let positioning_area = origin_area(
                fragment_builder,
                *get_cyclic(&svg.mask_origin.0, index),
            );
            let luminance = *get_cyclic(&svg.mask_mode.0, index) == MaskMode::Luminance;
            let layer = resolve_layer(
                &image_resolver,
                node,
                style,
                image,
                scale,
                Some(luminance),
                |natural_sizes| {
                    layout_tiling(
                        clip,
                        positioning_area,
                        get_cyclic(&svg.mask_size.0, index),
                        get_cyclic(&svg.mask_repeat.0, index),
                        get_cyclic(&svg.mask_position_x.0, index),
                        get_cyclic(&svg.mask_position_y.0, index),
                        natural_sizes,
                    )
                },
            )
            .map(|(source, tiling)| Layer {
                source,
                tiling: snap_single_tile(tiling, scale),
                clip,
                radii,
            });
            layers.push((layer, *get_cyclic(&svg.mask_composite.0, index)));
        }

        let Some(rect) = layers
            .iter()
            .filter_map(|(layer, _)| layer.as_ref())
            .map(|layer| layer.clip)
            .reduce(|one, other| one.union(&other))
            .filter(|rect| !rect.is_empty())
        else {
            return Some(DrawnMask::Nothing);
        };
        let (rect, mut size) = mask_raster_area(rect, scale)?;
        let (constant_x, constant_y) = layers.iter().fold((true, true), |(x, y), (layer, _)| {
            let (layer_x, layer_y) = layer
                .as_ref()
                .map_or((true, true), |layer| layer.constant_axes(&rect));
            (x && layer_x, y && layer_y)
        });
        if constant_x {
            size.width = 1;
        }
        if constant_y {
            size.height = 1;
        }

        let mut description = vec![1, size.width as u32, size.height as u32];
        for (layer, composite) in &layers {
            description.push(*composite as u32);
            match layer {
                Some(layer) => layer.describe(rect.min, &mut description),
                None => description.push(0),
            }
        }
        let key = self.mask_images.get_or_draw(
            self.paint_api,
            self.webview_id,
            description,
            size,
            || draw_mask_layers(&layers, &rect, size),
        )?;
        Some(DrawnMask::Image { key, rect })
    }

    fn mask_for_clip_path(
        &mut self,
        fragment_builder: &BuilderForBoxFragment<'_>,
        style: &ComputedValues,
    ) -> Option<DrawnMask> {
        let ClipPath::Shape(shape, geometry_box) = &style.get_svg().clip_path else {
            return None;
        };
        let reference_box = match geometry_box {
            ShapeGeometryBox::ShapeBox(ShapeBox::ContentBox) => *fragment_builder.content_rect(),
            ShapeGeometryBox::ShapeBox(ShapeBox::PaddingBox) => *fragment_builder.padding_rect(),
            ShapeGeometryBox::ShapeBox(ShapeBox::MarginBox) => *fragment_builder.margin_rect(),
            _ => fragment_builder.border_rect,
        };
        let (outlines, fill_rule) = match &**shape {
            BasicShape::Polygon(polygon) => {
                let width = Au::from_f32_px(reference_box.width());
                let height = Au::from_f32_px(reference_box.height());
                let outline = polygon
                    .coordinates
                    .iter()
                    .map(|coordinate| {
                        Point2D::new(
                            coordinate.0.to_used_value(width).to_f32_px(),
                            coordinate.1.to_used_value(height).to_f32_px(),
                        )
                    })
                    .collect();
                (vec![outline], polygon.fill)
            },
            BasicShape::PathOrShape(GenericPathOrShapeFunction::Path(path)) => {
                (flatten_path(&path.path), path.fill)
            },
            _ => return None,
        };

        let points = || outlines.iter().flatten();
        let Some(first) = points().next() else {
            return Some(DrawnMask::Nothing);
        };
        let bounds = points().fold(LayoutRect::new(*first, *first), |bounds, point| {
            LayoutRect::new(bounds.min.min(*point), bounds.max.max(*point))
        });
        // Muchas páginas usan coordenadas enormes para decir «sin límite por este lado».
        let limit = LayoutRect::from_size(reference_box.size()).inflate(1000., 1000.);
        let Some(bounds) = bounds
            .translate(reference_box.min.to_vector())
            .intersection(&limit.translate(reference_box.min.to_vector()))
            .filter(|bounds| !bounds.is_empty())
        else {
            return Some(DrawnMask::Nothing);
        };
        let (rect, size) = mask_raster_area(bounds, self.device_pixel_ratio.get())?;
        let offset = reference_box.min - rect.min;

        let mut description = vec![
            2,
            size.width as u32,
            size.height as u32,
            fill_rule as u32,
            (offset.x * 16.).round() as i32 as u32,
            (offset.y * 16.).round() as i32 as u32,
            rect.width().to_bits(),
            rect.height().to_bits(),
        ];
        for outline in &outlines {
            description.push(outline.len() as u32);
            for point in outline {
                description.push((point.x * 16.).round() as i32 as u32);
                description.push((point.y * 16.).round() as i32 as u32);
            }
        }
        let scale = (
            size.width as f32 / rect.width(),
            size.height as f32 / rect.height(),
        );
        let key = self.mask_images.get_or_draw(
            self.paint_api,
            self.webview_id,
            description,
            size,
            || {
                let outlines: Vec<Vec<(f32, f32)>> = outlines
                    .iter()
                    .map(|outline| {
                        outline
                            .iter()
                            .map(|point| {
                                (
                                    (point.x + offset.x) * scale.0,
                                    (point.y + offset.y) * scale.1,
                                )
                            })
                            .collect()
                    })
                    .collect();
                fill_outlines(&outlines, fill_rule, size)
            },
        )?;
        Some(DrawnMask::Image { key, rect })
    }
}

enum DrawnMask {
    Image { key: ImageKey, rect: LayoutRect },
    /// No queda nada a la vista.
    Nothing,
}

fn is_reference_to_element(image: &Image) -> bool {
    let Image::Url(url) = image else {
        return false;
    };
    url.url().is_some_and(|url| {
        url.fragment().is_some_and(|fragment| !fragment.is_empty()) &&
            url.scheme() != "data" &&
            !url.path().ends_with(".svg")
    })
}

fn clip_area(
    fragment_builder: &BuilderForBoxFragment<'_>,
    clip: BackgroundClip,
) -> (LayoutRect, BorderRadius) {
    let radii = fragment_builder.border_radius();
    let fragment = fragment_builder.fragment;
    match clip {
        BackgroundClip::ContentBox => (
            *fragment_builder.content_rect(),
            offset_radii(
                radii,
                -(fragment.border() + fragment.padding()).to_webrender(),
            ),
        ),
        BackgroundClip::PaddingBox => (
            *fragment_builder.padding_rect(),
            offset_radii(radii, -fragment.border().to_webrender()),
        ),
        _ => (fragment_builder.border_rect, radii),
    }
}

fn origin_area(
    fragment_builder: &BuilderForBoxFragment<'_>,
    origin: BackgroundOrigin,
) -> LayoutRect {
    match origin {
        BackgroundOrigin::ContentBox => *fragment_builder.content_rect(),
        BackgroundOrigin::PaddingBox => *fragment_builder.padding_rect(),
        BackgroundOrigin::BorderBox => fragment_builder.border_rect,
    }
}

/// Resuelve una imagen de CSS. Con `coverage` solo interesa lo opaca que es en cada punto, y
/// vale `true` si hay que mirar la luminancia. Devuelve `None` si de momento no pinta nada.
fn resolve_layer(
    image_resolver: &ImageResolver,
    node: Option<OpaqueNode>,
    style: &ComputedValues,
    image: &Image,
    scale: f32,
    coverage: Option<bool>,
    tiling: impl FnOnce(NaturalSizes) -> Option<Tiling>,
) -> Option<(LayerSource, Tiling)> {
    let luminance = coverage == Some(true);
    let as_luminance = |color: [f32; 4]| {
        if luminance {
            [0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]; 4]
        } else {
            color
        }
    };
    match image_resolver.resolve_image(node, image).ok()? {
        ResolvedImage::Gradient(gradient) => {
            let tiling = tiling(NaturalSizes::empty())?;
            let mut gradient = gradient::resolve(style, gradient, tiling.tile_size);
            if luminance {
                for stop in &mut gradient.stops {
                    let color = stop.color;
                    let value = as_luminance([
                        color.r * color.a,
                        color.g * color.a,
                        color.b * color.a,
                        color.a,
                    ])[0];
                    stop.color = wr::ColorF::new(1., 1., 1., value);
                }
            }
            Some((LayerSource::Gradient(gradient), tiling))
        },
        ResolvedImage::Color(color) => {
            let tiling = tiling(NaturalSizes::empty())?;
            let color = rgba(style.resolve_color(color)).premultiplied();
            Some((
                LayerSource::Color(as_luminance([color.r, color.g, color.b, color.a])),
                tiling,
            ))
        },
        ResolvedImage::Image { image, size, .. } => {
            let tiling = tiling(NaturalSizes::from_width_and_height(size.width, size.height))?;
            let tile_pixels = DeviceIntSize::new(
                ((tiling.tile_size.width * scale).round() as i32).clamp(1, MAX_MASK_SIDE as i32),
                ((tiling.tile_size.height * scale).round() as i32).clamp(1, MAX_MASK_SIDE as i32),
            );
            let raster = match &image {
                CachedImage::Raster(image) => (**image).clone(),
                CachedImage::Vector(vector) => image_resolver.rasterize_vector_image(
                    vector.id,
                    tile_pixels,
                    node?,
                    vector.svg_id,
                )?,
            };
            let source = match coverage {
                Some(luminance) => {
                    LayerSource::Coverage(Plane::from_image(&raster, tile_pixels, luminance)?)
                },
                None => LayerSource::Image(raster),
            };
            Some((source, tiling))
        },
    }
}

/// Encaja en los píxeles una imagen que no se repite, para que un icono no salga borroso.
fn snap_single_tile(mut tiling: Tiling, scale: f32) -> Tiling {
    if !tiling.repeat {
        let snapped = LayoutPoint::new(
            (tiling.bounds.min.x * scale).round() / scale,
            (tiling.bounds.min.y * scale).round() / scale,
        );
        tiling.bounds = tiling.bounds.translate(snapped - tiling.bounds.min);
    }
    tiling
}

/// Agranda el recuadro hasta los bordes de los píxeles y elige la resolución.
fn mask_raster_area(rect: LayoutRect, scale: f32) -> Option<(LayoutRect, Size2D<usize, ()>)> {
    let rect = LayoutRect::new(
        LayoutPoint::new(
            (rect.min.x * scale + 0.01).floor() / scale,
            (rect.min.y * scale + 0.01).floor() / scale,
        ),
        LayoutPoint::new(
            (rect.max.x * scale - 0.01).ceil() / scale,
            (rect.max.y * scale - 0.01).ceil() / scale,
        ),
    );
    let width = rect.width() * scale;
    let height = rect.height() * scale;
    if !(width > 0. && height > 0. && width.is_finite() && height.is_finite()) {
        return None;
    }
    let reduction = (MAX_MASK_AREA / (width * height)).sqrt().min(1.);
    let pixels = |length: f32| (length * reduction).round().clamp(1., MAX_MASK_SIDE) as usize;
    Some((rect, Size2D::new(pixels(width), pixels(height))))
}

fn draw_mask_layers(
    layers: &[(Option<Layer>, MaskComposite)],
    rect: &LayoutRect,
    size: Size2D<usize, ()>,
) -> Vec<u8> {
    let pixel = LayoutSize::new(
        rect.width() / size.width as f32,
        rect.height() / size.height as f32,
    );
    let mut mask = Vec::with_capacity(size.width * size.height);
    for y in 0..size.height {
        for x in 0..size.width {
            let point = LayoutPoint::new(
                rect.min.x + (x as f32 + 0.5) * pixel.width,
                rect.min.y + (y as f32 + 0.5) * pixel.height,
            );
            // Cada capa se combina con el resultado de todas las que tiene debajo.
            let mut result: Option<f32> = None;
            for (layer, composite) in layers.iter().rev() {
                let source = layer
                    .as_ref()
                    .map_or(0., |layer| layer.sample(point, pixel)[3]);
                result = Some(match result {
                    None => source,
                    Some(below) => match composite {
                        MaskComposite::Add => source + below * (1. - source),
                        MaskComposite::Subtract => source * (1. - below),
                        MaskComposite::Intersect => source * below,
                        MaskComposite::Exclude => source * (1. - below) + below * (1. - source),
                    },
                });
            }
            mask.push((result.unwrap_or(0.).clamp(0., 1.) * 255. + 0.5) as u8);
        }
    }
    mask
}

// ---------------------------------------------------------------------------
// Trazados
// ---------------------------------------------------------------------------

/// Rellena unos contornos cerrados con los bordes suavizados.
fn fill_outlines(
    outlines: &[Vec<(f32, f32)>],
    fill_rule: FillRule,
    size: Size2D<usize, ()>,
) -> Vec<u8> {
    const LINES_PER_PIXEL: usize = 4;
    let mut mask = Vec::with_capacity(size.width * size.height);
    let mut row = vec![0f32; size.width];
    let mut crossings: Vec<(f32, i32)> = Vec::new();
    for y in 0..size.height {
        row.fill(0.);
        for line in 0..LINES_PER_PIXEL {
            let line_y = y as f32 + (line as f32 + 0.5) / LINES_PER_PIXEL as f32;
            crossings.clear();
            for outline in outlines {
                for (index, start) in outline.iter().enumerate() {
                    let end = &outline[(index + 1) % outline.len()];
                    if (start.1 <= line_y) == (end.1 <= line_y) {
                        continue;
                    }
                    let progress = (line_y - start.1) / (end.1 - start.1);
                    crossings.push((
                        start.0 + (end.0 - start.0) * progress,
                        if end.1 > start.1 { 1 } else { -1 },
                    ));
                }
            }
            crossings.sort_by(|one, other| one.0.total_cmp(&other.0));
            let mut winding = 0;
            for pair in crossings.windows(2) {
                winding += pair[0].1;
                let inside = match fill_rule {
                    FillRule::Nonzero => winding != 0,
                    FillRule::Evenodd => winding % 2 != 0,
                };
                if inside {
                    add_span(&mut row, pair[0].0, pair[1].0);
                }
            }
        }
        mask.extend(row.iter().map(|coverage| {
            ((coverage / LINES_PER_PIXEL as f32).clamp(0., 1.) * 255. + 0.5) as u8
        }));
    }
    mask
}

fn add_span(row: &mut [f32], start: f32, end: f32) {
    let start = start.clamp(0., row.len() as f32);
    let end = end.clamp(0., row.len() as f32);
    if end <= start {
        return;
    }
    let first = start as usize;
    let last = (end.ceil() as usize).min(row.len());
    for (x, coverage) in row.iter_mut().enumerate().take(last).skip(first) {
        *coverage += end.min(x as f32 + 1.) - start.max(x as f32);
    }
}

fn flatten_path(path: &style::values::specified::svg_path::SVGPathData) -> Vec<Vec<LayoutPoint>> {
    let end_point = |point: &CommandEndPoint<_, f32>| match point {
        CommandEndPoint::ToPosition(style::values::generics::position::GenericPosition {
            horizontal,
            vertical,
        }) => LayoutPoint::new(*horizontal, *vertical),
        CommandEndPoint::ByCoordinate(pair) => LayoutPoint::new(pair.x, pair.y),
    };
    let control_point = |point: &ControlPoint<_, f32>| match point {
        ControlPoint::Absolute(style::values::generics::position::GenericPosition {
            horizontal,
            vertical,
        }) => LayoutPoint::new(*horizontal, *vertical),
        // `normalize` ya los ha convertido todos en absolutos.
        ControlPoint::Relative(_) => LayoutPoint::zero(),
    };

    let mut outlines: Vec<Vec<LayoutPoint>> = Vec::new();
    let mut current = LayoutPoint::zero();
    let mut start = current;
    let path = path.normalize(true);
    for command in path.commands() {
        if !matches!(
            command,
            GenericShapeCommand::Move { .. } | GenericShapeCommand::Close
        ) && outlines.last().is_none_or(Vec::is_empty)
        {
            outlines.pop();
            outlines.push(vec![current]);
        }
        match command {
            GenericShapeCommand::Move { point } => {
                current = end_point(point);
                start = current;
                outlines.push(vec![current]);
            },
            GenericShapeCommand::Line { point } => {
                current = end_point(point);
                push_point(&mut outlines, current);
            },
            GenericShapeCommand::CubicCurve {
                point,
                control1,
                control2,
            } => {
                let end = end_point(point);
                let (first, second) = (control_point(control1), control_point(control2));
                let length = (first - current).length() +
                    (second - first).length() +
                    (end - second).length();
                let steps = (length / 3.).ceil().clamp(4., 64.) as usize;
                for step in 1..=steps {
                    let t = step as f32 / steps as f32;
                    let s = 1. - t;
                    push_point(
                        &mut outlines,
                        (current.to_vector() * (s * s * s) +
                            first.to_vector() * (3. * s * s * t) +
                            second.to_vector() * (3. * s * t * t) +
                            end.to_vector() * (t * t * t))
                        .to_point(),
                    );
                }
                current = end;
            },
            GenericShapeCommand::Arc {
                point,
                radii,
                arc_sweep,
                arc_size,
                rotate,
            } => {
                let end = end_point(point);
                flatten_arc(
                    current,
                    end,
                    radii.rx,
                    radii.ry.as_ref().copied().unwrap_or(radii.rx),
                    rotate.to_radians(),
                    matches!(arc_size, ArcSize::Large),
                    matches!(arc_sweep, ArcSweep::Cw),
                    |point| push_point(&mut outlines, point),
                );
                current = end;
            },
            GenericShapeCommand::Close => {
                current = start;
                // Lo que siga empieza un contorno nuevo en el mismo sitio.
                outlines.push(Vec::new());
            },
            _ => {},
        }
    }
    outlines.retain(|outline| outline.len() > 2);
    outlines
}

fn push_point(outlines: &mut [Vec<LayoutPoint>], point: LayoutPoint) {
    if let Some(outline) = outlines.last_mut() {
        outline.push(point);
    }
}

/// <https://www.w3.org/TR/SVG/implnote.html#ArcConversionEndpointToCenter>
#[expect(clippy::too_many_arguments)]
fn flatten_arc(
    start: LayoutPoint,
    end: LayoutPoint,
    radius_x: f32,
    radius_y: f32,
    rotation: f32,
    large: bool,
    clockwise: bool,
    mut push: impl FnMut(LayoutPoint),
) {
    let (mut radius_x, mut radius_y) = (radius_x.abs(), radius_y.abs());
    if radius_x == 0. || radius_y == 0. || start == end {
        push(end);
        return;
    }
    let (sin, cos) = rotation.sin_cos();
    let half = (start - end) / 2.;
    let x = cos * half.x + sin * half.y;
    let y = -sin * half.x + cos * half.y;
    let excess = (x / radius_x).powi(2) + (y / radius_y).powi(2);
    if excess > 1. {
        radius_x *= excess.sqrt();
        radius_y *= excess.sqrt();
    }
    let denominator = (radius_x * y).powi(2) + (radius_y * x).powi(2);
    let factor = (((radius_x * radius_y).powi(2) - denominator) / denominator)
        .max(0.)
        .sqrt() *
        if large == clockwise { -1. } else { 1. };
    let center_x = factor * radius_x * y / radius_y;
    let center_y = -factor * radius_y * x / radius_x;
    let middle = (start.to_vector() + end.to_vector()) / 2.;
    let first = ((y - center_y) / radius_y).atan2((x - center_x) / radius_x);
    let last = ((-y - center_y) / radius_y).atan2((-x - center_x) / radius_x);
    let mut sweep = last - first;
    if clockwise && sweep < 0. {
        sweep += std::f32::consts::TAU;
    } else if !clockwise && sweep > 0. {
        sweep -= std::f32::consts::TAU;
    }
    let steps = (sweep.abs() * radius_x.max(radius_y) / 3.)
        .ceil()
        .clamp(4., 96.) as usize;
    for step in 1..steps {
        let (angle_sin, angle_cos) =
            (first + sweep * step as f32 / steps as f32).sin_cos();
        let x = center_x + radius_x * angle_cos;
        let y = center_y + radius_y * angle_sin;
        push(LayoutPoint::new(
            cos * x - sin * y + middle.x,
            sin * x + cos * y + middle.y,
        ));
    }
    push(end);
}

// ---------------------------------------------------------------------------
// background-clip: text
// ---------------------------------------------------------------------------

/// La caja cuyo fondo rellena el texto que lleva dentro.
#[derive(Clone, MallocSizeOf)]
pub(crate) struct TextBackground {
    #[conditional_malloc_size_of]
    fragment: Arc<BoxFragment>,
    containing_block_origin: PhysicalPoint<Au>,
    spatial_id: ScrollTreeNodeId,
}

impl std::fmt::Debug for TextBackground {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TextBackground")
    }
}

impl TextBackground {
    /// El fondo que rellena el texto de `fragment`: el suyo si tiene `background-clip: text`
    /// o, si no, el que ya hubiera.
    pub(crate) fn for_contents_of(
        fragment: &BoxFragmentWithStyle<'_>,
        containing_block_origin: PhysicalPoint<Au>,
        spatial_id: ScrollTreeNodeId,
        inherited: &Option<Self>,
    ) -> Option<Self> {
        let background = fragment.style().get_background();
        if background
            .background_clip
            .0
            .iter()
            .any(|clip| *clip == BackgroundClip::Text)
        {
            return Some(Self {
                fragment: fragment.box_fragment.clone(),
                containing_block_origin,
                spatial_id,
            });
        }
        inherited.clone()
    }
}

/// Pinta las letras de `fragment` con el fondo de la caja que las contiene. Va debajo del
/// color del texto, que en estos casos suele ser transparente.
pub(super) fn paint_text_background(
    builder: &mut DisplayListBuilder<'_>,
    state: &TraversalState,
    common: &wr::CommonItemProperties,
    glyph_bounds: LayoutRect,
    largest_advance: f32,
    fragment: &TextFragment,
) {
    let Some(text_background) = state.text_background.clone() else {
        return;
    };
    let box_fragment = text_background.fragment.with_style();
    let style = box_fragment.style();
    let fragment_builder =
        BuilderForBoxFragment::new(&box_fragment, text_background.containing_block_origin);
    // La caja y el texto pueden estar en sistemas de coordenadas distintos.
    let scroll_tree = &builder.paint_info.scroll_tree;
    let offset = scroll_tree.reference_frame_offset(state.spatial_id) -
        scroll_tree.reference_frame_offset(text_background.spatial_id);

    let background = style.get_background();
    let scale = builder.device_pixel_ratio.get();
    let node = box_fragment.base.tag.map(|tag| tag.node);
    let image_resolver = builder.image_resolver.clone();
    let border_rect = fragment_builder.border_rect;
    let is_text = |index| *get_cyclic(&background.background_clip.0, index) == BackgroundClip::Text;
    let mut layers: Vec<Layer> = Vec::new();
    for (index, image) in background.background_image.0.iter().enumerate() {
        if !is_text(index) {
            continue;
        }
        let positioning_area =
            origin_area(&fragment_builder, *get_cyclic(&background.background_origin.0, index));
        layers.extend(
            resolve_layer(
                &image_resolver,
                node,
                style,
                image,
                scale,
                None,
                |natural_sizes| {
                    layout_tiling(
                        border_rect,
                        positioning_area,
                        get_cyclic(&background.background_size.0, index),
                        get_cyclic(&background.background_repeat.0, index),
                        get_cyclic(&background.background_position_x.0, index),
                        get_cyclic(&background.background_position_y.0, index),
                        natural_sizes,
                    )
                },
            )
            .map(|(source, tiling)| Layer {
                source,
                tiling,
                clip: border_rect,
                radii: BorderRadius::zero(),
            }),
        );
    }
    let mut backdrop = [0.; 4];
    if is_text(background.background_image.0.len() - 1) {
        let color = rgba(style.resolve_color(&background.background_color)).premultiplied();
        backdrop = [color.r, color.g, color.b, color.a];
    }

    let Some(area) = glyph_bounds.intersection(&border_rect.translate(-offset)) else {
        return;
    };
    let pixel = LayoutSize::new(1. / scale, 1. / scale);
    let color_at = |x: f32, y: f32| {
        let point = LayoutPoint::new(x, y) + offset;
        let mut color = backdrop;
        for layer in layers.iter().rev() {
            let source = layer.sample(point, pixel);
            let below = 1. - source[3];
            color = std::array::from_fn(|channel| source[channel] + color[channel] * below);
        }
        color
    };

    let mut paint = |rect: LayoutRect, color: [f32; 4]| {
        if color[3] <= 0.002 {
            return;
        }
        let Some(clip_rect) = rect.intersection(&common.clip_rect) else {
            return;
        };
        let margin = largest_advance * 2. + 4.;
        let glyphs: Vec<_> = builder
            .glyph_buffer
            .iter()
            .filter(|glyph| {
                glyph.point.x >= rect.min.x - margin && glyph.point.x <= rect.max.x + margin
            })
            .copied()
            .collect();
        if glyphs.is_empty() {
            return;
        }
        let alpha = color[3];
        builder.webrender_display_list_builder.push_text(
            &wr::CommonItemProperties {
                clip_rect,
                ..*common
            },
            glyph_bounds,
            &glyphs,
            fragment.font_key,
            wr::ColorF::new(color[0] / alpha, color[1] / alpha, color[2] / alpha, alpha),
            None,
        );
    };

    // ¿En qué dirección cambia el color? Se mira en una rejilla gruesa.
    const PROBES: usize = 9;
    let probe = |index: usize, start: f32, length: f32| {
        start + length * (index as f32 + 0.5) / PROBES as f32
    };
    let (mut varies_x, mut varies_y) = (false, false);
    for row in 0..PROBES {
        for column in 0..PROBES {
            let x = probe(column, area.min.x, area.width());
            let y = probe(row, area.min.y, area.height());
            let color = color_at(x, y);
            varies_x |= column > 0 &&
                differ(color, color_at(probe(column - 1, area.min.x, area.width()), y), 0.004);
            varies_y |=
                row > 0 && differ(color, color_at(x, probe(row - 1, area.min.y, area.height())), 0.004);
        }
    }
    let edges = |start: f32, end: f32, varies: bool, step: f32, most: usize| {
        if !varies {
            return vec![start, end];
        }
        let step = (step * scale).max((end - start) * scale / most as f32).ceil() / scale;
        let mut edges = vec![start];
        let mut edge = (start * scale).floor() / scale + step;
        while edge < end {
            edges.push(edge);
            edge += step;
        }
        edges.push(end);
        edges
    };
    let diagonal = varies_x && varies_y;
    let columns = edges(
        area.min.x,
        area.max.x,
        varies_x,
        if diagonal { 4. } else { 1. },
        if diagonal { 64 } else { 256 },
    );
    let rows = edges(
        area.min.y,
        area.max.y,
        varies_y,
        if diagonal { 6. } else { 1. },
        if diagonal { 12 } else { 128 },
    );
    for row in rows.windows(2) {
        let y = (row[0] + row[1]) / 2.;
        // Las franjas vecinas de color casi igual se pintan juntas.
        let mut start = columns[0];
        let mut current: Option<[f32; 4]> = None;
        for column in columns.windows(2) {
            let color = color_at((column[0] + column[1]) / 2., y);
            match current {
                Some(previous) if differ(previous, color, 0.012) => {
                    paint(
                        LayoutRect::new(
                            LayoutPoint::new(start, row[0]),
                            LayoutPoint::new(column[0], row[1]),
                        ),
                        previous,
                    );
                    start = column[0];
                    current = Some(color);
                },
                Some(_) => {},
                None => current = Some(color),
            }
        }
        if let Some(color) = current {
            paint(
                LayoutRect::new(
                    LayoutPoint::new(start, row[0]),
                    LayoutPoint::new(area.max.x, row[1]),
                ),
                color,
            );
        }
    }
}

fn differ(one: [f32; 4], other: [f32; 4], tolerance: f32) -> bool {
    one.iter()
        .zip(other)
        .any(|(one, other)| (one - other).abs() > tolerance)
}
