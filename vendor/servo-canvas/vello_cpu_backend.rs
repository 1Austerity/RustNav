/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use euclid::default::{Point2D, Rect, Size2D, Transform2D};
use fonts::FontIdentifier;
use kurbo::Shape;
use malloc_size_of::MallocSizeOf;
use paint_api::SerializableImageData;
use pixels::{Snapshot, SnapshotAlphaMode, SnapshotPixelFormat};
use profile_traits::mem::ReportKind;
use servo_base::generic_channel::GenericSharedMemory;
use servo_canvas_traits::canvas::{
    CompositionOptions, CompositionOrBlending, CompositionStyle, FillOrStrokeStyle, FillRule,
    CanvasFilter, LineOptions, Path, ShadowOptions, TextRun,
};
use servo_config::pref;
use vello_cpu::{RenderSettings, kurbo, peniko};
use webrender_api::{ImageDescriptor, ImageDescriptorFlags};

use crate::backend::{CanvasStoreSizesPerType, Convert, GenericDrawTarget};
use crate::canvas_data::{Filter, MAX_SHADOW_BLUR};
use crate::filters::{self, Layer};
use crate::peniko_conversions::rellenar;

thread_local! {
    /// The shared font cache used by all canvases that render on a thread.
    static SHARED_FONT_CACHE: RefCell<HashMap<FontIdentifier, peniko::FontData>> = RefCell::default();
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum State {
    /// Scene is drawing. It will be consumed when rendered.
    Drawing,
    /// Scene is already rendered
    /// Before next draw we need to put current rendering
    /// in the background by calling [`VelloCPUDrawTarget::ensure_drawing`].
    Rendered,
}

pub(crate) struct VelloCPUDrawTarget {
    /// Because this is stateful context
    /// caller cannot assume anything about transform, paint, stroke,
    /// so it should provide it's own used by each command
    /// but it can assume paint_transform to be identity
    /// and fill rule to be `peniko::Fill::NonZero`
    ///
    /// This is because paint_transform is rarely set,
    /// so it's cheaper to always reset it after use.
    ctx: vello_cpu::RenderContext,
    resources: vello_cpu::Resources,
    pixmap: vello_cpu::Pixmap,
    clips: Vec<(Path, kurbo::Affine)>,
    state: State,
}

impl VelloCPUDrawTarget {
    fn with_threads(size: Size2D<u32>, num_threads: u16) -> Self {
        let size = size.cast();
        let settings = RenderSettings {
            num_threads,
            ..Default::default()
        };
        let ctx = vello_cpu::RenderContext::new_with(size.width, size.height, settings);
        Self {
            ctx,
            resources: vello_cpu::Resources::new(),
            pixmap: vello_cpu::Pixmap::new(size.width, size.height),
            clips: Vec::new(),
            state: State::Rendered,
        }
    }

    /// Cambio local de Oxido: un patrón tiene su propia transformación, que hay que deshacer después.
    fn poner_pintura(&mut self, style: FillOrStrokeStyle, alpha: f64) {
        if let FillOrStrokeStyle::Surface(surface) = &style {
            self.ctx
                .set_paint_transform(surface.transform.cast::<f64>().into());
        }
        self.ctx.set_paint(paint(style, alpha));
    }

    fn with_composition(
        &mut self,
        composition_operation: CompositionOrBlending,
        f: impl FnOnce(&mut Self),
    ) {
        // Fast-path for default and most common composition operation
        if composition_operation == CompositionOrBlending::Composition(CompositionStyle::SourceOver)
        {
            f(self);
            return;
        }
        self.ctx.push_blend_layer(composition_operation.convert());
        f(self);
        self.ctx.pop_layer();
    }

    /// Cambio local de Oxido: prepara la pintura y la transformación para una forma. Lo que pinte `f`
    /// se queda dentro de un patrón que no se repite en alguna dirección.
    fn with_paint(
        &mut self,
        style: FillOrStrokeStyle,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
        f: impl FnOnce(&mut Self),
    ) {
        let bounds = self.pattern_bounds(&style, transform);
        self.with_composition(composition_options.composition_operation, |self_| {
            if let Some(bounds) = &bounds {
                self_.ctx.set_transform(kurbo::Affine::IDENTITY);
                self_.ctx.push_clip_layer(bounds);
            }
            self_.ctx.set_transform(transform.cast().into());
            self_.poner_pintura(style, composition_options.alpha);
            f(self_);
            self_.ctx.reset_paint_transform();
            if bounds.is_some() {
                self_.ctx.pop_layer();
            }
        });
    }

    /// Lo que ocupa en el lienzo un patrón que no se repite en alguna dirección.
    fn pattern_bounds(
        &self,
        style: &FillOrStrokeStyle,
        transform: Transform2D<f64>,
    ) -> Option<kurbo::BezPath> {
        let FillOrStrokeStyle::Surface(surface) = style else {
            return None;
        };
        let (width, height) = (style.x_bound(), style.y_bound());
        if width.is_none() && height.is_none() {
            return None;
        }
        let placement = surface.transform.cast::<f64>().then(&transform);
        // En la dirección en que sí se repite, hasta cubrir el lienzo.
        let canvas = placement
            .inverse()?
            .outer_transformed_rect(&Rect::from_size(self.size().to_f64()))
            .inflate(1., 1.);
        let (x0, x1) = width.map_or((canvas.min_x(), canvas.max_x()), |width| (0., width.into()));
        let (y0, y1) = height.map_or((canvas.min_y(), canvas.max_y()), |height| (0., height.into()));
        let mut bounds = kurbo::Rect::new(x0, y0, x1, y1).to_path(0.1);
        bounds.apply_affine(placement.into());
        Some(bounds)
    }

    fn ignore_clips(&mut self, f: impl FnOnce(&mut Self)) {
        // pop all clip layers
        for _ in &self.clips {
            self.ctx.pop_layer();
        }
        f(self);
        // push all clip layers back
        for (path, affine) in &self.clips {
            self.ctx.set_transform(*affine);
            self.ctx.push_clip_layer(&path.0);
        }
    }

    fn ensure_drawing(&mut self) {
        match self.state {
            State::Drawing => {},
            State::Rendered => {
                self.ignore_clips(|self_| {
                    self_.ctx.set_transform(kurbo::Affine::IDENTITY);
                    self_.ctx.set_paint(vello_cpu::Image {
                        image: vello_cpu::ImageSource::Pixmap(Arc::new(self_.pixmap.clone())),
                        sampler: peniko::ImageSampler {
                            x_extend: peniko::Extend::Pad,
                            y_extend: peniko::Extend::Pad,
                            quality: peniko::ImageQuality::Low,
                            alpha: 1.0,
                        },
                    });
                    self_.ctx.fill_rect(&kurbo::Rect::from_origin_size(
                        (0., 0.),
                        self_.size().cast(),
                    ));
                });
                self.state = State::Drawing;
            },
        }
    }

    fn pixmap(&mut self) -> &[u8] {
        if self.state == State::Drawing {
            self.ignore_clips(|self_| {
                self_.ctx.flush();
                self_.ctx.render(&mut self_.pixmap, &mut self_.resources);
                self_.ctx.reset();
                self_.state = State::Rendered;
            });
        }

        self.pixmap.data_as_u8_slice()
    }

    fn size(&self) -> Size2D<u32> {
        Size2D::new(self.ctx.width(), self.ctx.height()).cast()
    }

    fn is_viewport_cleared(&mut self, rect: &Rect<f32>, transform: Transform2D<f64>) -> bool {
        let transformed_rect = transform.outer_transformed_rect(&rect.cast());
        if transformed_rect.is_empty() {
            return false;
        }
        let viewport: Rect<f64> = Rect::from_size(self.get_size().cast());
        let Some(clip) = self.clips.iter().try_fold(viewport, |acc, (path, affine)| {
            let mut bez = path.0.clone();
            bez.apply_affine(*affine);
            acc.intersection(&bez.bounding_box().into())
        }) else {
            // clip makes no visible side effects
            return false;
        };
        transformed_rect.cast().contains_rect(&viewport) && // whole viewport is cleared
            clip.contains_rect(&viewport) // viewport is not clipped
    }
}

fn worker_thread_count(size: &Size2D<u16>) -> u16 {
    // TODO: Somewhat arbitrary chosen, should be based on a benchmark,
    // measuring where we start to benefit from multithreading
    const SMALL_CANVAS_SIZE: u32 = 512 * 512;
    // For small sizes single-threaded is better.
    if u32::from(size.width) * u32::from(size.height) < SMALL_CANVAS_SIZE {
        0
    } else {
        // The fallback `3` is the default value from `prefs.rs`
        pref!(thread_pool_canvas_workers).try_into().unwrap_or(3)
    }
}

impl GenericDrawTarget for VelloCPUDrawTarget {
    type SourceSurface = Arc<vello_cpu::Pixmap>;

    fn new(size: Size2D<u32>) -> Self {
        Self::with_threads(size, worker_thread_count(&size.cast()))
    }

    fn canvas_store_sizes(
        &self,
        ops: &mut malloc_size_of::MallocSizeOfOps,
    ) -> Option<Vec<CanvasStoreSizesPerType>> {
        Some(vec![CanvasStoreSizesPerType {
            name: "backing-buffer",
            size: self.pixmap.size_of(ops),
            kind: ReportKind::ExplicitJemallocHeapSize,
        }])
    }

    fn clear_rect(&mut self, rect: &Rect<f32>, transform: Transform2D<f64>) {
        // vello_cpu RenderingContext only ever grows,
        // so we need to use every opportunity to shrink it
        if self.is_viewport_cleared(rect, transform) {
            self.ctx.reset();
            self.clips.clear(); // no clips are affecting rendering
            self.state = State::Drawing;
            return;
        }
        self.ensure_drawing();
        let rect: kurbo::Rect = rect.cast().into();
        let mut clip_path = rect.to_path(0.1);
        clip_path.apply_affine(transform.cast().into());
        let blend_mode = peniko::Compose::Clear;
        self.ctx.push_layer(
            Some(&clip_path.to_path(0.1)),
            Some(blend_mode.into()),
            None,
            None,
            None,
        );
        self.ctx.pop_layer();
    }

    fn copy_surface(
        &mut self,
        surface: Self::SourceSurface,
        source: Rect<i32>,
        destination: Point2D<i32>,
    ) {
        let canvas = Rect::from_size(self.size().to_i32());
        let Some(dest) = Rect::new(destination, source.size).intersection(&canvas) else {
            return;
        };
        let source_origin = source.origin + (dest.origin - destination);
        self.pixmap(); // sync pixmap
        pixels::copy_rgba8_image(
            Size2D::new(surface.width(), surface.height()).cast(),
            Rect::new(source_origin, dest.size).to_u32(),
            surface.data_as_u8_slice(),
            self.size(),
            dest.to_u32(),
            self.pixmap.data_as_u8_slice_mut(),
        );
    }

    fn create_similar_draw_target(&self, size: &Size2D<i32>) -> Self {
        Self::new(size.cast())
    }

    fn draw_surface(
        &mut self,
        mut surface: Self::SourceSurface,
        dest: Rect<f64>,
        source: Rect<f64>,
        filter: Filter,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        if composition_options.alpha != 1.0 {
            Arc::get_mut(&mut surface)
                .expect("surface should be owned")
                .multiply_alpha((composition_options.alpha * 255.0).round() as u8);
        }
        // Cambio local de Oxido: antes solo se suavizaba al ampliar. Al reducir se tomaba un píxel de
        // cada tantos, con bordes dentados y dibujos que tiemblan al moverse.
        let transform: kurbo::Affine = transform.cast().into();
        let mut placement = kurbo::Affine::translate((dest.origin.x, dest.origin.y))
            .pre_scale_non_uniform(
                dest.size.width / source.size.width,
                dest.size.height / source.size.height,
            )
            .pre_translate((-source.origin.x, -source.origin.y).into());
        let quality = match filter {
            Filter::Nearest => peniko::ImageQuality::Low,
            Filter::Bilinear if es_exacta(transform * placement) => peniko::ImageQuality::Low,
            Filter::Bilinear => {
                let [a, b, c, d, ..] = (transform * placement).as_coeffs();
                let veces = |escala: f64, lado: u16| {
                    ((1. / escala.max(1e-6) + 0.01).floor() as usize).clamp(1, lado.max(1) as usize)
                };
                let x = veces(a.hypot(b), surface.width());
                let y = veces(c.hypot(d), surface.height());
                if x > 1 || y > 1 {
                    surface = Arc::new(reducir(&surface, x, y));
                    placement = placement.pre_scale_non_uniform(x as f64, y as f64);
                }
                peniko::ImageQuality::Medium
            },
        };
        self.with_composition(composition_options.composition_operation, move |self_| {
            self_.ctx.set_transform(transform);
            self_.ctx.set_paint(vello_cpu::Image {
                image: vello_cpu::ImageSource::Pixmap(surface),
                sampler: peniko::ImageSampler {
                    x_extend: peniko::Extend::Pad,
                    y_extend: peniko::Extend::Pad,
                    quality,
                    alpha: 1.0,
                },
            });
            self_.ctx.set_paint_transform(placement);
            self_.ctx.fill_rect(&dest.into());
            self_.ctx.reset_paint_transform();
        })
    }

    fn create_scratch_draw_target(&self, size: &Size2D<i32>) -> Self {
        // Sin hilos propios: se crea y se tira en cada sombra.
        Self::with_threads(size.cast(), 0)
    }

    fn apply_filters(
        &self,
        surface: Self::SourceSurface,
        origin: Point2D<i32>,
        filters: &[CanvasFilter],
        needed: Rect<i32>,
        margin: i32,
    ) -> Option<(Self::SourceSurface, Point2D<i32>)> {
        let size = Size2D::new(surface.width(), surface.height()).to_i32();
        let layer = Layer {
            pixels: bytemuck::cast_slice(surface.data_as_u8_slice()).to_vec(),
            area: Rect::new(origin, size),
        };
        let layer = filters::apply(layer, filters, needed)?;
        let area = layer.area.inflate(margin, margin);
        let layer = layer.resized(area)?;
        let pixmap = vello_cpu::Pixmap::from_parts(
            bytemuck::cast_vec(layer.pixels),
            area.size.width as u16,
            area.size.height as u16,
        );
        Some((Arc::new(pixmap), area.origin))
    }

    fn draw_shadow(
        &mut self,
        surface: Self::SourceSurface,
        dest: Point2D<f64>,
        shadow_options: &ShadowOptions,
        composition_options: CompositionOptions,
    ) {
        self.ensure_drawing();
        let (width, height) = (surface.width(), surface.height());
        let mut alfa: Vec<u8> = surface.data().iter().map(|pixel| pixel.a).collect();
        let desviacion = shadow_options.blur.min(MAX_SHADOW_BLUR) / 2.;
        desenfocar(&mut alfa, width as usize, height as usize, desviacion);

        let color: peniko::Color = shadow_options.color.clone().convert();
        let tonos: Vec<peniko::color::PremulRgba8> = (0..=255u8)
            .map(|alfa| {
                color
                    .multiply_alpha(f32::from(alfa) / 255.)
                    .premultiply()
                    .to_rgba8()
            })
            .collect();
        let sombra = vello_cpu::Pixmap::from_parts(
            alfa.into_iter().map(|a| tonos[a as usize]).collect(),
            width,
            height,
        );

        let placement = kurbo::Affine::translate((dest.x, dest.y));
        self.with_composition(composition_options.composition_operation, |self_| {
            self_.ctx.set_transform(placement);
            self_.ctx.set_paint(vello_cpu::Image {
                image: vello_cpu::ImageSource::Pixmap(Arc::new(sombra)),
                sampler: peniko::ImageSampler {
                    x_extend: peniko::Extend::Pad,
                    y_extend: peniko::Extend::Pad,
                    quality: if es_exacta(placement) {
                        peniko::ImageQuality::Low
                    } else {
                        peniko::ImageQuality::Medium
                    },
                    alpha: 1.0,
                },
            });
            self_.ctx.fill_rect(&kurbo::Rect::from_origin_size(
                (0., 0.),
                (f64::from(width), f64::from(height)),
            ));
        })
    }

    fn fill(
        &mut self,
        path: &Path,
        fill_rule: FillRule,
        style: FillOrStrokeStyle,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        self.with_paint(style, composition_options, transform, |self_| {
            self_.ctx.set_fill_rule(fill_rule.convert());
            self_.ctx.fill_path(&path.0);
        });
        self.ctx.set_fill_rule(peniko::Fill::NonZero);
    }

    fn fill_text(
        &mut self,
        text_runs: &[TextRun],
        style: FillOrStrokeStyle,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        self.with_paint(style, composition_options, transform, |self_| {
            for text_run in text_runs.iter() {
                SHARED_FONT_CACHE.with(|font_cache| {
                    let identifier = &text_run.font.identifier;
                    if !font_cache.borrow().contains_key(identifier) {
                        let Some(font_data_and_index) = text_run.font.font_data_and_index() else {
                            return;
                        };
                        let font = font_data_and_index.convert();
                        font_cache.borrow_mut().insert(identifier.clone(), font);
                    }

                    let font_cache = font_cache.borrow();
                    let Some(font) = font_cache.get(identifier) else {
                        return;
                    };
                    self_
                        .ctx
                        .glyph_run(&mut self_.resources, font)
                        .font_size(text_run.pt_size)
                        .normalized_coords(&text_run.font.variation_coords)
                        .fill_glyphs(text_run.glyphs_and_positions.iter().map(
                            |glyph_and_position| vello_cpu::Glyph {
                                id: glyph_and_position.id,
                                x: glyph_and_position.point.x,
                                y: glyph_and_position.point.y,
                            },
                        ));
                });
            }
        })
    }

    fn fill_rect(
        &mut self,
        rect: &Rect<f32>,
        style: FillOrStrokeStyle,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        self.with_paint(style, composition_options, transform, |self_| {
            self_.ctx.fill_rect(&rect.cast().into());
        })
    }

    fn get_size(&self) -> Size2D<i32> {
        self.size().cast()
    }

    fn pop_clip(&mut self) {
        if self.clips.pop().is_some() {
            self.ctx.pop_layer();
        }
    }

    fn push_clip(&mut self, path: &Path, fill_rule: FillRule, transform: Transform2D<f64>) {
        let affine = transform.cast().into();
        self.ctx.set_transform(affine);
        self.ctx.set_fill_rule(fill_rule.convert());
        self.ctx.push_clip_layer(&path.0);
        self.clips.push((path.clone(), affine));
        self.ctx.set_fill_rule(peniko::Fill::NonZero);
    }

    fn stroke(
        &mut self,
        path: &Path,
        style: FillOrStrokeStyle,
        line_options: LineOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        self.with_paint(style, composition_options, transform, |self_| {
            self_.ctx.set_stroke(line_options.convert());
            self_.ctx.stroke_path(&path.without_empty_segments().0);
        })
    }

    fn stroke_text(
        &mut self,
        text_runs: &[TextRun],
        style: FillOrStrokeStyle,
        line_options: LineOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        self.ctx.set_stroke(line_options.convert());
        self.with_paint(style, composition_options, transform, |self_| {
            for text_run in text_runs.iter() {
                SHARED_FONT_CACHE.with(|font_cache| {
                    let identifier = &text_run.font.identifier;
                    if !font_cache.borrow().contains_key(identifier) {
                        let Some(font_data_and_index) = text_run.font.font_data_and_index() else {
                            return;
                        };
                        let font = font_data_and_index.convert();
                        font_cache.borrow_mut().insert(identifier.clone(), font);
                    }

                    let font_cache = font_cache.borrow();
                    let Some(font) = font_cache.get(identifier) else {
                        return;
                    };
                    self_
                        .ctx
                        .glyph_run(&mut self_.resources, font)
                        .font_size(text_run.pt_size)
                        .normalized_coords(&text_run.font.variation_coords)
                        .stroke_glyphs(text_run.glyphs_and_positions.iter().map(
                            |glyph_and_position| vello_cpu::Glyph {
                                id: glyph_and_position.id,
                                x: glyph_and_position.point.x,
                                y: glyph_and_position.point.y,
                            },
                        ));
                });
            }
        })
    }

    fn stroke_rect(
        &mut self,
        rect: &Rect<f32>,
        style: FillOrStrokeStyle,
        line_options: LineOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        self.ensure_drawing();
        self.with_paint(style, composition_options, transform, |self_| {
            self_.ctx.set_stroke(line_options.convert());
            self_.ctx.stroke_rect(&rect.cast().into());
        })
    }

    fn image_descriptor_and_serializable_data(
        &mut self,
    ) -> (ImageDescriptor, SerializableImageData) {
        let image_desc = ImageDescriptor {
            format: webrender_api::ImageFormat::RGBA8,
            size: self.size().cast().cast_unit(),
            stride: None,
            offset: 0,
            flags: ImageDescriptorFlags::empty(),
        };
        let data = SerializableImageData::Raw(GenericSharedMemory::from_bytes(self.pixmap()));
        (image_desc, data)
    }

    fn snapshot(&mut self) -> pixels::Snapshot {
        Snapshot::from_vec(
            self.size().cast(),
            SnapshotPixelFormat::RGBA,
            SnapshotAlphaMode::Transparent {
                premultiplied: true,
            },
            self.pixmap().to_vec(),
        )
    }

    fn snapshot_rect(&mut self, rect: Rect<u32>) -> pixels::Snapshot {
        let size = self.size();
        Snapshot::from_vec(
            rect.size,
            SnapshotPixelFormat::RGBA,
            SnapshotAlphaMode::Transparent {
                premultiplied: true,
            },
            pixels::rgba8_get_rect(self.pixmap(), size, rect).into_owned(),
        )
    }

    fn surface(&mut self) -> Self::SourceSurface {
        self.pixmap(); // sync pixmap
        Arc::new(vello_cpu::Pixmap::from_parts(
            self.pixmap.clone().take(),
            self.pixmap.width(),
            self.pixmap.height(),
        ))
    }

    fn surface_size(surface: &Self::SourceSurface) -> Size2D<u32> {
        Size2D::new(surface.width(), surface.height()).cast()
    }

    fn create_source_surface_from_data(&self, data: Snapshot) -> Option<Self::SourceSurface> {
        Some(snapshot_as_pixmap(data))
    }
}

/// Cambio local de Oxido, hasta `trasponer`. Los píxeles de la imagen caen justo sobre los del lienzo.
fn es_exacta(transform: kurbo::Affine) -> bool {
    let [a, b, c, d, e, f] = transform.as_coeffs();
    let cerca = |valor: f64, de: f64| (valor - de).abs() < 1e-3;
    cerca(a, 1.) &&
        cerca(b, 0.) &&
        cerca(c, 0.) &&
        cerca(d, 1.) &&
        cerca(e, e.round()) &&
        cerca(f, f.round())
}

/// Junta cada bloque de `x` por `y` píxeles en su media.
fn reducir(imagen: &vello_cpu::Pixmap, x: usize, y: usize) -> vello_cpu::Pixmap {
    let ancho = imagen.width() as usize;
    let alto = imagen.height() as usize;
    let (ancho_final, alto_final) = (ancho.div_ceil(x), alto.div_ceil(y));
    let mut salida = Vec::with_capacity(ancho_final * alto_final * 4);
    let mut sumas = vec![[0u32; 4]; ancho_final];
    for filas in imagen.data_as_u8_slice().chunks(ancho * 4 * y) {
        sumas.fill([0; 4]);
        for fila in filas.chunks_exact(ancho * 4) {
            for (suma, bloque) in sumas.iter_mut().zip(fila.chunks(x * 4)) {
                for pixel in bloque.chunks_exact(4) {
                    for (total, canal) in suma.iter_mut().zip(pixel) {
                        *total += u32::from(*canal);
                    }
                }
            }
        }
        let cuantas_filas = filas.len() / (ancho * 4);
        for (columna, suma) in sumas.iter().enumerate() {
            let cuantos = ((ancho - columna * x).min(x) * cuantas_filas) as u32;
            salida.extend(suma.map(|total| ((total + cuantos / 2) / cuantos) as u8));
        }
    }
    vello_cpu::Pixmap::from_parts(
        bytemuck::cast_vec(salida),
        ancho_final as u16,
        alto_final as u16,
    )
}

/// Desenfoque gaussiano, hecho con tres medias seguidas en cada dirección:
/// <https://drafts.fxtf.org/filter-effects/#feGaussianBlurElement>
pub(crate) fn desenfocar(alfa: &mut Vec<u8>, ancho: usize, alto: usize, desviacion: f64) {
    let caja = (desviacion * 3. * (2. * std::f64::consts::PI).sqrt() / 4. + 0.5) as usize;
    if caja < 2 {
        return;
    }
    let medio = caja / 2;
    let pasadas = if caja % 2 == 1 {
        [(medio, medio); 3]
    } else {
        [(medio, medio - 1), (medio - 1, medio), (medio, medio)]
    };
    let mut lados = (ancho, alto);
    for _ in 0..2 {
        let mut copia = vec![0; lados.0];
        for fila in alfa.chunks_exact_mut(lados.0) {
            // Las filas vacías son muchas y se quedan igual.
            if fila.iter().all(|valor| *valor == 0) {
                continue;
            }
            for (antes, despues) in pasadas {
                copia.copy_from_slice(fila);
                promediar(&copia, fila, antes, despues);
            }
        }
        *alfa = trasponer(alfa, lados.0, lados.1);
        lados = (lados.1, lados.0);
    }
}

/// Cada valor pasa a ser la media de los `antes` anteriores, él y los `despues` siguientes.
fn promediar(entrada: &[u8], salida: &mut [u8], antes: usize, despues: usize) {
    let cuantos = (antes + despues + 1) as u32;
    let mut suma: u32 = entrada.iter().take(despues).map(|v| u32::from(*v)).sum();
    for (i, valor) in salida.iter_mut().enumerate() {
        suma += entrada.get(i + despues).map_or(0, |v| u32::from(*v));
        *valor = ((suma + cuantos / 2) / cuantos) as u8;
        if let Some(sale) = i.checked_sub(antes) {
            suma -= u32::from(entrada[sale]);
        }
    }
}

fn trasponer(valores: &[u8], ancho: usize, alto: usize) -> Vec<u8> {
    let mut salida = vec![0; valores.len()];
    for (y, fila) in valores.chunks_exact(ancho).enumerate() {
        for (x, valor) in fila.iter().enumerate() {
            salida[x * alto + y] = *valor;
        }
    }
    salida
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reducir_hace_la_media_hasta_el_borde() {
        let gris = |v| peniko::color::PremulRgba8::from_u8_array([v, v, v, 255]);
        let imagen =
            vello_cpu::Pixmap::from_parts([0, 100, 50, 100, 200, 70].map(gris).to_vec(), 3, 2);
        let chica = reducir(&imagen, 2, 2);
        assert_eq!((chica.width(), chica.height()), (2, 1));
        assert_eq!(chica.data_as_u8_slice(), [100, 100, 100, 255, 60, 60, 60, 255]);
    }

    #[test]
    fn el_desenfoque_reparte_y_es_simetrico() {
        for desviacion in [1., 2., 5., 6.5] {
            let mut alfa = vec![0; 101 * 101];
            for y in 40..61 {
                alfa[y * 101 + 40..y * 101 + 61].fill(255);
            }
            let total = |v: &[u8]| v.iter().map(|a| f64::from(*a)).sum::<f64>();
            let antes = total(&alfa);
            desenfocar(&mut alfa, 101, 101, desviacion);
            assert!((total(&alfa) / antes - 1.).abs() < 0.02);
            for i in 0..50 {
                assert!(alfa[50 * 101 + i].abs_diff(alfa[50 * 101 + 100 - i]) <= 1);
                assert!(alfa[i * 101 + 50].abs_diff(alfa[50 * 101 + i]) <= 1);
            }
        }
    }

    #[test]
    fn solo_es_exacta_sin_escala_y_en_un_pixel_entero() {
        assert!(es_exacta(kurbo::Affine::translate((3., -2.))));
        assert!(!es_exacta(kurbo::Affine::translate((3.5, 0.))));
        assert!(!es_exacta(kurbo::Affine::scale(0.5)));
    }
}

fn snapshot_as_pixmap(mut snapshot: Snapshot) -> Arc<vello_cpu::Pixmap> {
    let size = snapshot.size().cast();
    snapshot.transform(
        SnapshotAlphaMode::Transparent {
            premultiplied: true,
        },
        SnapshotPixelFormat::RGBA,
    );

    Arc::new(vello_cpu::Pixmap::from_parts(
        bytemuck::cast_vec(snapshot.into()),
        size.width,
        size.height,
    ))
}

impl Convert<vello_cpu::PaintType> for FillOrStrokeStyle {
    fn convert(self) -> vello_cpu::PaintType {
        use servo_canvas_traits::canvas::FillOrStrokeStyle::*;
        match self {
            Color(absolute_color) => vello_cpu::PaintType::Solid(absolute_color.convert()),
            LinearGradient(style) => {
                let start = kurbo::Point::new(style.x0, style.y0);
                let end = kurbo::Point::new(style.x1, style.y1);
                let mut gradient = peniko::Gradient::new_linear(start, end);
                rellenar(&mut gradient, style.stops);
                vello_cpu::PaintType::Gradient(gradient)
            },
            RadialGradient(style) => {
                let center1 = kurbo::Point::new(style.x0, style.y0);
                let center2 = kurbo::Point::new(style.x1, style.y1);
                let mut gradient = peniko::Gradient::new_two_point_radial(
                    center1,
                    style.r0 as f32,
                    center2,
                    style.r1 as f32,
                );
                rellenar(&mut gradient, style.stops);
                vello_cpu::PaintType::Gradient(gradient)
            },
            ConicGradient(style) => vello_cpu::PaintType::Gradient(style.convert()),
            Surface(surface_style) => {
                let pixmap = snapshot_as_pixmap(surface_style.surface_data.to_owned());
                vello_cpu::PaintType::Image(vello_cpu::Image {
                    image: vello_cpu::ImageSource::Pixmap(pixmap),
                    sampler: peniko::ImageSampler {
                        x_extend: if surface_style.repeat_x {
                            peniko::Extend::Repeat
                        } else {
                            peniko::Extend::Pad
                        },
                        y_extend: if surface_style.repeat_y {
                            peniko::Extend::Repeat
                        } else {
                            peniko::Extend::Pad
                        },
                        quality: peniko::ImageQuality::Low,
                        alpha: 1.0,
                    },
                })
            },
        }
    }
}

fn paint(style: FillOrStrokeStyle, alpha: f64) -> vello_cpu::PaintType {
    assert!((0.0..=1.0).contains(&alpha));
    let paint = style.convert();
    if alpha == 1.0 {
        paint
    } else {
        match paint {
            vello_cpu::PaintType::Solid(alpha_color) => {
                vello_cpu::PaintType::Solid(alpha_color.multiply_alpha(alpha as f32))
            },
            vello_cpu::PaintType::Gradient(gradient) => {
                vello_cpu::PaintType::Gradient(gradient.multiply_alpha(alpha as f32))
            },
            vello_cpu::PaintType::Image(mut image) => {
                match &mut image.image {
                    vello_cpu::ImageSource::Pixmap(pixmap) => Arc::get_mut(pixmap)
                        .expect("pixmap should not be shared with anyone at this point")
                        .multiply_alpha((alpha * 255.0) as u8),
                    vello_cpu::ImageSource::OpaqueId { .. } => unimplemented!(),
                };
                vello_cpu::PaintType::Image(image)
            },
        }
    }
}
