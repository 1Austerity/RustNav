/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use euclid::default::{Point2D, Rect, Size2D, Transform2D, Vector2D};
use malloc_size_of::MallocSizeOfOps;
use paint_api::CrossProcessPaintApi;
use pixels::Snapshot;
use profile_traits::mem::Report;
use servo_base::Epoch;
use servo_canvas_traits::canvas::*;
use webrender_api::ImageKey;

use crate::backend::GenericDrawTarget;
use crate::filters;

// Asserts on WR texture cache update for zero sized image with raw data.
// https://github.com/servo/webrender/blob/main/webrender/src/texture_cache.rs#L1475
const MIN_WR_IMAGE_SIZE: Size2D<u64> = Size2D::new(1, 1);

/// Cambio local de Oxido: a partir de aquí una sombra ya no se distingue de otra más difusa, pero
/// cada vez ocupa más.
pub(crate) const MAX_SHADOW_BLUR: f64 = 300.;

#[derive(Clone, Copy)]
pub(crate) enum Filter {
    Bilinear,
    Nearest,
}

pub(crate) struct CanvasData<DrawTarget: GenericDrawTarget> {
    draw_target: DrawTarget,
    paint_api: CrossProcessPaintApi,
    image_key: Option<ImageKey>,
}

impl<DrawTarget: GenericDrawTarget> CanvasData<DrawTarget> {
    pub(crate) fn new(
        size: Size2D<u64>,
        paint_api: CrossProcessPaintApi,
    ) -> CanvasData<DrawTarget> {
        CanvasData {
            draw_target: DrawTarget::new(size.max(MIN_WR_IMAGE_SIZE).cast()),
            paint_api,
            image_key: None,
        }
    }

    pub(crate) fn set_image_key(&mut self, image_key: ImageKey) {
        let (descriptor, data) = self.draw_target.image_descriptor_and_serializable_data();
        self.paint_api.add_image(image_key, descriptor, data, false);

        if let Some(old_image_key) = self.image_key.replace(image_key) {
            self.paint_api.delete_image(old_image_key);
        }
    }

    /// Returns memory-usage reports for a canvas.
    ///
    /// Called once for each canvas during memory reporting.
    pub(crate) fn collect_memory_report(
        &self,
        canvas_id: CanvasId,
        ops: &mut MallocSizeOfOps,
    ) -> Vec<Report> {
        let dimensions = self.draw_target.get_size();
        let canvas_info_string = format!(
            "canvas(id={}, {}x{})",
            canvas_id.0, dimensions.width, dimensions.height
        );
        self.draw_target
            .canvas_store_sizes(ops)
            .unwrap_or_default()
            .into_iter()
            .map(|canvas_store_type| Report {
                path: profile_traits::path!["canvas", canvas_info_string, canvas_store_type.name],
                kind: canvas_store_type.kind,
                size: canvas_store_type.size,
            })
            .collect()
    }

    #[expect(clippy::too_many_arguments)]
    pub(crate) fn draw_image(
        &mut self,
        snapshot: Snapshot,
        dest_rect: Rect<f64>,
        source_rect: Rect<f64>,
        smoothing_enabled: bool,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        // Cambio local de Oxido: se copia solo el trozo que se usa, sin mover su posición exacta.
        let limits = Rect::from_size(snapshot.size().to_f64());
        let (snapshot, source_rect) = match source_rect.round_out().intersection(&limits) {
            Some(region) if region != limits && !region.is_empty() => (
                snapshot.get_rect(region.to_u32()),
                source_rect.translate(-region.origin.to_vector()),
            ),
            _ => (snapshot, source_rect),
        };
        if snapshot.size().is_empty() || source_rect.is_empty() {
            return;
        }

        // Where smoothing is disabled, nearest-neighbor interpolation must be used:
        // <https://html.spec.whatwg.org/multipage/#dom-context-2d-imagesmoothingenabled>
        let filter = if smoothing_enabled {
            Filter::Bilinear
        } else {
            Filter::Nearest
        };

        if shadow_options.has_effects() &&
            self.draw_effects(
                dest_rect,
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    let surface = draw_target.create_source_surface_from_data(snapshot.clone()).unwrap();
                    draw_target.draw_surface(
                        surface,
                        dest_rect,
                        source_rect,
                        filter,
                        composition_options,
                        transform,
                    );
                },
            )
        {
            return;
        }

        let surface = self
            .draw_target
            .create_source_surface_from_data(snapshot)
            .unwrap();
        self.draw_target.draw_surface(
            surface,
            dest_rect,
            source_rect,
            filter,
            composition_options,
            transform,
        );
    }

    pub(crate) fn fill_text(
        &mut self,
        text_bounds: Rect<f64>,
        text_runs: Vec<TextRun>,
        style: FillOrStrokeStyle,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        if style.is_zero_size_gradient() {
            return; // Paint nothing if gradient size is zero.
        }

        if shadow_options.has_effects() &&
            self.draw_effects(
                text_bounds.inflate(text_bounds.size.height, text_bounds.size.height),
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    draw_target.fill_text(&text_runs, style.clone(), composition_options, transform);
                },
            )
        {
            return;
        }

        self.draw_target.fill_text(&text_runs, style, composition_options, transform);
    }

    pub(crate) fn stroke_text(
        &mut self,
        text_bounds: Rect<f64>,
        text_runs: Vec<TextRun>,
        style: FillOrStrokeStyle,
        line_options: LineOptions,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        if style.is_zero_size_gradient() {
            return; // Paint nothing if gradient size is zero.
        }

        if shadow_options.has_effects() &&
            self.draw_effects(
                line_options.outset(text_bounds.inflate(text_bounds.size.height, text_bounds.size.height)),
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    draw_target.stroke_text(&text_runs, style.clone(), line_options.clone(), composition_options, transform);
                },
            )
        {
            return;
        }

        self.draw_target.stroke_text(
            &text_runs,
            style,
            line_options,
            composition_options,
            transform,
        );
    }

    pub(crate) fn fill_rect(
        &mut self,
        rect: &Rect<f32>,
        style: FillOrStrokeStyle,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        if style.is_zero_size_gradient() {
            return; // Paint nothing if gradient size is zero.
        }

        if shadow_options.has_effects() &&
            self.draw_effects(
                rect.cast(),
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    draw_target.fill_rect(rect, style.clone(), composition_options, transform);
                },
            )
        {
            return;
        }

        self.draw_target.fill_rect(rect, style, composition_options, transform);
    }

    pub(crate) fn clear_rect(&mut self, rect: &Rect<f32>, transform: Transform2D<f64>) {
        self.draw_target.clear_rect(rect, transform);
    }

    pub(crate) fn stroke_rect(
        &mut self,
        rect: &Rect<f32>,
        style: FillOrStrokeStyle,
        line_options: LineOptions,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        if style.is_zero_size_gradient() {
            return; // Paint nothing if gradient size is zero.
        }

        if shadow_options.has_effects() &&
            self.draw_effects(
                line_options.outset(rect.cast()),
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    draw_target.stroke_rect(rect, style.clone(), line_options.clone(), composition_options, transform);
                },
            )
        {
            return;
        }

        self.draw_target.stroke_rect(
            rect,
            style,
            line_options,
            composition_options,
            transform,
        );
    }

    pub(crate) fn fill_path(
        &mut self,
        path: &Path,
        fill_rule: FillRule,
        style: FillOrStrokeStyle,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        if style.is_zero_size_gradient() {
            return; // Paint nothing if gradient size is zero.
        }

        if shadow_options.has_effects() &&
            self.draw_effects(
                path.bounding_box(),
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    draw_target.fill(path, fill_rule.clone(), style.clone(), composition_options, transform);
                },
            )
        {
            return;
        }

        self.draw_target.fill(path, fill_rule, style, composition_options, transform)
    }

    pub(crate) fn stroke_path(
        &mut self,
        path: &Path,
        style: FillOrStrokeStyle,
        line_options: LineOptions,
        shadow_options: ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
    ) {
        if style.is_zero_size_gradient() {
            return; // Paint nothing if gradient size is zero.
        }

        if shadow_options.has_effects() &&
            self.draw_effects(
                line_options.outset(path.bounding_box()),
                &shadow_options,
                composition_options,
                transform,
                |draw_target, composition_options, transform| {
                    draw_target.stroke(path, style.clone(), line_options.clone(), composition_options, transform);
                },
            )
        {
            return;
        }

        self.draw_target.stroke(path, style, line_options, composition_options, transform);
    }

    pub(crate) fn clip_path(
        &mut self,
        path: &Path,
        fill_rule: FillRule,
        transform: Transform2D<f64>,
    ) {
        self.draw_target.push_clip(path, fill_rule, transform);
    }

    /// <https://html.spec.whatwg.org/multipage/#reset-the-rendering-context-to-its-default-state>
    pub(crate) fn recreate(&mut self, size: Option<Size2D<u64>>) {
        let size = size
            .unwrap_or_else(|| self.draw_target.get_size().to_u64())
            .max(MIN_WR_IMAGE_SIZE);

        // Step 1. Clear canvas's bitmap to transparent black.
        self.draw_target = self
            .draw_target
            .create_similar_draw_target(&Size2D::new(size.width, size.height).cast());

        self.update_image_rendering(None);
    }

    /// Update image in WebRender
    pub(crate) fn update_image_rendering(&mut self, canvas_epoch: Option<Epoch>) {
        let Some(image_key) = self.image_key else {
            return;
        };

        let (descriptor, data) = {
            let _span =
                profile_traits::trace_span!("image_descriptor_and_serializable_data").entered();
            self.draw_target.image_descriptor_and_serializable_data()
        };

        self.paint_api
            .update_image(image_key, descriptor, data, canvas_epoch);
    }

    /// <https://html.spec.whatwg.org/multipage/#dom-context-2d-putimagedata>
    pub(crate) fn put_image_data(&mut self, snapshot: Snapshot, rect: Rect<u32>) {
        assert_eq!(rect.size, snapshot.size());
        let source_surface = self
            .draw_target
            .create_source_surface_from_data(snapshot)
            .unwrap();
        self.draw_target.copy_surface(
            source_surface,
            Rect::from_size(rect.size.to_i32()),
            rect.origin.to_i32(),
        );
    }

    /// Cambio local de Oxido: pinta la sombra de una forma y, si hay filtros, también la forma ya
    /// filtrada. Devuelve `false` cuando la forma está todavía sin pintar. `bounds` es lo que ocupa,
    /// en sus propias coordenadas.
    ///
    /// <https://html.spec.whatwg.org/multipage/#drawing-model>
    fn draw_effects<F>(
        &mut self,
        bounds: Rect<f64>,
        shadow_options: &ShadowOptions,
        composition_options: CompositionOptions,
        transform: Transform2D<f64>,
        draw_shape: F,
    ) -> bool
    where
        F: Fn(&mut DrawTarget, CompositionOptions, Transform2D<f64>),
    {
        let filters = &shadow_options.filters;
        let bounds = transform.outer_transformed_rect(&bounds).inflate(1., 1.);
        let canvas = Rect::from_size(self.draw_target.get_size().to_f64());

        if shadow_options.need_to_draw_shadow() {
            // El desenfoque tiene una desviación de la mitad de `blur` y deja de notarse a las tres.
            let margin = (shadow_options.blur.min(MAX_SHADOW_BLUR) * 1.5).ceil() + 1.;
            let offset = Vector2D::new(shadow_options.offset_x, shadow_options.offset_y);
            // Solo importa lo que proyecta sombra dentro del lienzo.
            let visible = canvas.translate(-offset).inflate(margin, margin);
            if let Some((shape, origin)) = self.filtered_shape(
                bounds,
                visible,
                margin as i32,
                filters,
                composition_options.alpha,
                transform,
                &draw_shape,
            ) {
                self.draw_target.draw_shadow(
                    shape,
                    origin.to_f64() + offset,
                    shadow_options,
                    composition_options,
                );
            }
        }

        if filters.is_empty() {
            return false;
        }
        let Some((shape, origin)) =
            self.filtered_shape(bounds, canvas, 1, filters, 1., transform, &draw_shape)
        else {
            return false;
        };
        let size = DrawTarget::surface_size(&shape).to_f64();
        self.draw_target.draw_surface(
            shape,
            Rect::new(origin.to_f64(), size),
            Rect::from_size(size),
            Filter::Nearest,
            composition_options,
            Transform2D::identity(),
        );
        true
    }

    /// Cambio local de Oxido: una forma pintada aparte y filtrada, con `margin` píxeles vacíos
    /// alrededor, y en qué punto del lienzo está su esquina. Solo importa lo que cae en `visible`.
    fn filtered_shape<F>(
        &self,
        bounds: Rect<f64>,
        visible: Rect<f64>,
        margin: i32,
        filters: &[CanvasFilter],
        alpha: f64,
        transform: Transform2D<f64>,
        draw_shape: &F,
    ) -> Option<(DrawTarget::SourceSurface, Point2D<i32>)>
    where
        F: Fn(&mut DrawTarget, CompositionOptions, Transform2D<f64>),
    {
        let reach = f64::from(filters::reach(filters));
        // Sin filtros, el margen se deja ya aquí.
        let padding = if filters.is_empty() { f64::from(margin) } else { 0. };
        let region = bounds
            .intersection(&visible.inflate(reach, reach))?
            .inflate(padding, padding)
            .round_out();
        if region.is_empty() || !region.size.width.is_finite() || !region.size.height.is_finite() {
            return None;
        }
        let region = region.to_i32();
        if !filters::is_affordable(&region) {
            return None;
        }
        let mut shape = self.draw_target.create_scratch_draw_target(&region.size);
        draw_shape(
            &mut shape,
            CompositionOptions {
                alpha,
                composition_operation: CompositionOrBlending::Composition(
                    CompositionStyle::SourceOver,
                ),
            },
            transform.then_translate(-region.origin.to_f64().to_vector()),
        );
        let shape = shape.surface();
        if filters.is_empty() {
            return Some((shape, region.origin));
        }
        self.draw_target.apply_filters(
            shape,
            region.origin,
            filters,
            visible.round_out().to_i32(),
            margin,
        )
    }

    /// It reads image data from the canvas
    /// canvas_size: The size of the canvas we're reading from
    /// read_rect: The area of the canvas we want to read from
    #[servo_tracing::instrument(skip_all)]
    pub(crate) fn read_pixels(&mut self, read_rect: Option<Rect<u32>>) -> Snapshot {
        let canvas_size = self.draw_target.get_size().cast();

        if let Some(read_rect) = read_rect {
            let canvas_rect = Rect::from_size(canvas_size);
            if canvas_rect
                .intersection(&read_rect)
                .is_none_or(|rect| rect.is_empty())
            {
                Snapshot::empty()
            } else {
                self.draw_target.snapshot_rect(read_rect)
            }
        } else {
            self.draw_target.snapshot()
        }
    }

    pub(crate) fn pop_clips(&mut self, clips: usize) {
        for _ in 0..clips {
            self.draw_target.pop_clip();
        }
    }
}

impl<D: GenericDrawTarget> Drop for CanvasData<D> {
    fn drop(&mut self) {
        if let Some(image_key) = self.image_key {
            self.paint_api.delete_image(image_key);
        }
    }
}
