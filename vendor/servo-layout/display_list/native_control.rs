/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: dibujo de los controles de formulario que la página no ha rediseñado.
//!
//! Como en los demás navegadores, un control conserva su aspecto propio mientras `appearance` no
//! sea `none` y la página no le ponga ni borde ni fondo. En cuanto lo hace, se dibuja como
//! cualquier otra caja, con los bordes y rellenos por defecto que las páginas dan por supuestos.

use style::computed_values::appearance::T as Appearance;
use style::properties::ComputedValues;
use style::computed_value_flags::ComputedValueFlags;
use webrender_api as wr;
use webrender_api::units::{LayoutPoint, LayoutRect, LayoutSideOffsets, LayoutSize};

use super::{BuilderForBoxFragment, DisplayListBuilder, TraversalState, rgba};

const ACCENT: wr::ColorF = wr::ColorF {
    r: 0.,
    g: 117. / 255.,
    b: 1.,
    a: 1.,
};

const fn grey(alpha: f32) -> wr::ColorF {
    let level = 118. / 255.;
    wr::ColorF {
        r: level,
        g: level,
        b: level,
        a: alpha,
    }
}

/// El aspecto propio con el que hay que dibujar una caja, si lo conserva.
fn native_appearance(style: &ComputedValues) -> Option<Appearance> {
    let box_style = style.get_box();
    if *box_style.get_appearance() == Appearance::None {
        return None;
    }
    let native = *box_style.get__moz_default_appearance();
    match native {
        Appearance::Checkbox |
        Appearance::MozCheckboxDisabled |
        Appearance::MozCheckboxChecked |
        Appearance::MozCheckboxCheckedDisabled |
        Appearance::MozCheckboxIndeterminate |
        Appearance::Radio |
        Appearance::MozRadioDisabled |
        Appearance::MozRadioChecked |
        Appearance::MozRadioCheckedDisabled => Some(native),
        Appearance::Button |
        Appearance::Textfield |
        Appearance::Textarea |
        Appearance::Menulist |
        Appearance::Listbox
            if !style
                .flags
                .contains(ComputedValueFlags::HAS_AUTHOR_OR_USER_SPECIFIED_BORDER_BACKGROUND) =>
        {
            Some(native)
        },
        _ => None,
    }
}

/// Si es una casilla o un botón redondo que conserva su aspecto.
pub(crate) fn is_native_checkbox_or_radio(style: &ComputedValues) -> bool {
    // El deslizador se apoya en su borde inferior, igual que las casillas.
    if *style.get_box().get__moz_default_appearance() == Appearance::Range {
        return true;
    }
    !matches!(
        native_appearance(style),
        None | Some(
            Appearance::Button |
                Appearance::Textfield |
                Appearance::Textarea |
                Appearance::Menulist |
                Appearance::Listbox
        )
    )
}

impl BuilderForBoxFragment<'_> {
    /// Dibuja el fondo y el borde de un control con su aspecto propio. Devuelve `false` si la
    /// caja no es un control o la página lo ha rediseñado.
    pub(super) fn build_native_control(
        &self,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
    ) -> bool {
        let style = self.fragment.style();
        let Some(appearance) = native_appearance(style) else {
            return false;
        };
        let rect = self.border_rect;
        if rect.is_empty() {
            return true;
        }

        let disabled = matches!(
            appearance,
            Appearance::MozCheckboxDisabled |
                Appearance::MozCheckboxCheckedDisabled |
                Appearance::MozRadioDisabled |
                Appearance::MozRadioCheckedDisabled
        );
        let border = grey(if disabled { 0.3 } else { 1. });
        let accent = if disabled { border } else { ACCENT };
        // Los cuadros y botones redondos son siempre cuadrados y van centrados.
        let side = rect.width().min(rect.height());
        let square = LayoutRect::from_origin_and_size(
            LayoutPoint::new(
                rect.min.x + (rect.width() - side) / 2.,
                rect.min.y + (rect.height() - side) / 2.,
            ),
            LayoutSize::splat(side),
        );

        match appearance {
            Appearance::Checkbox | Appearance::MozCheckboxDisabled => {
                self.push_rounded_rect(builder, state, square, 2., wr::ColorF::WHITE);
                self.push_outline(builder, state, square, 2., 1., border);
            },
            Appearance::MozCheckboxChecked | Appearance::MozCheckboxCheckedDisabled => {
                self.push_rounded_rect(builder, state, square, 2., accent);
                self.push_tick(builder, state, square);
            },
            Appearance::MozCheckboxIndeterminate => {
                self.push_rounded_rect(builder, state, square, 2., accent);
                let bar = LayoutRect::from_origin_and_size(
                    LayoutPoint::new(square.min.x + side * 0.23, square.min.y + side * 0.42),
                    LayoutSize::new(side * 0.54, side * 0.16),
                );
                self.push_rounded_rect(builder, state, bar, 0., wr::ColorF::WHITE);
            },
            Appearance::Radio | Appearance::MozRadioDisabled => {
                self.push_rounded_rect(builder, state, square, side / 2., wr::ColorF::WHITE);
                self.push_outline(builder, state, square, side / 2., 1., border);
            },
            Appearance::MozRadioChecked | Appearance::MozRadioCheckedDisabled => {
                self.push_rounded_rect(builder, state, square, side / 2., wr::ColorF::WHITE);
                self.push_outline(builder, state, square, side / 2., 1., accent);
                let dot = square.inflate(-side * 0.23, -side * 0.23);
                self.push_rounded_rect(builder, state, dot, dot.width() / 2., accent);
            },
            _ => {
                let radius = if appearance == Appearance::Button {
                    3.
                } else {
                    2.
                };
                let background = style.resolve_color(&style.get_background().background_color);
                self.push_rounded_rect(builder, state, rect, radius, rgba(background));
                // El color del borde de un control sin rediseñar solo cambia al desactivarlo, y
                // entonces es translúcido.
                let border_color = style.resolve_color(&style.get_border().border_top_color);
                self.push_outline(builder, state, rect, radius, 1., grey(border_color.alpha));
            },
        }
        builder.mark_is_paintable();
        true
    }

    fn push_rounded_rect(
        &self,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
        rect: LayoutRect,
        radius: f32,
        color: wr::ColorF,
    ) {
        let mut common = builder.common_properties(state, rect, self.fragment.style());
        let radii = wr::BorderRadius::uniform(radius);
        if let Some(clip) = builder.maybe_create_clip(state, radii, rect, false) {
            common.clip_chain_id = clip;
        }
        builder.wr().push_rect(&common, rect, color);
    }

    fn push_outline(
        &self,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
        rect: LayoutRect,
        radius: f32,
        width: f32,
        color: wr::ColorF,
    ) {
        let side = wr::BorderSide {
            color,
            style: wr::BorderStyle::Solid,
        };
        let details = wr::BorderDetails::Normal(wr::NormalBorder {
            top: side,
            right: side,
            bottom: side,
            left: side,
            radius: wr::BorderRadius::uniform(radius),
            do_aa: true,
        });
        let common = builder.common_properties(state, rect, self.fragment.style());
        builder.wr().push_border(
            &common,
            rect,
            LayoutSideOffsets::new_all_same(width),
            details,
        );
    }

    /// La marca de verificación. WebRender no dibuja trazos en diagonal, así que se reparte en
    /// tiras de un píxel de alto con la parte de cada píxel que cubre el trazo.
    fn push_tick(
        &self,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
        rect: LayoutRect,
    ) {
        const LEVELS: f32 = 8.;
        let pixel = 1. / builder.device_pixel_ratio.get();
        let count = ((rect.width() / pixel).round() as usize).min(256);
        let unit = 13. / count.max(1) as f32;
        let distance = |x: f32, y: f32, from: (f32, f32), to: (f32, f32)| {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let along = ((x - from.0) * dx + (y - from.1) * dy) / (dx * dx + dy * dy);
            let along = along.clamp(0., 1.);
            (x - from.0 - along * dx).hypot(y - from.1 - along * dy)
        };
        for row in 0..count {
            let y = (row as f32 + 0.5) * unit;
            let level_at = |column: usize| {
                let x = (column as f32 + 0.5) * unit;
                let short = distance(x, y, (2.9, 6.7), (5.3, 9.1));
                let long = distance(x, y, (5.3, 9.1), (10.1, 4.2));
                (((0.9 - short.min(long)) / unit + 0.5).clamp(0., 1.) * LEVELS).round()
            };
            let mut start = 0;
            while start < count {
                let level = level_at(start);
                let mut end = start + 1;
                while end < count && level_at(end) == level {
                    end += 1;
                }
                if level > 0. {
                    let strip = LayoutRect::from_origin_and_size(
                        LayoutPoint::new(
                            rect.min.x + start as f32 * pixel,
                            rect.min.y + row as f32 * pixel,
                        ),
                        LayoutSize::new((end - start) as f32 * pixel, pixel),
                    );
                    let color = wr::ColorF::WHITE.scale_alpha(level / LEVELS);
                    self.push_rounded_rect(builder, state, strip, 0., color);
                }
                start = end;
            }
        }
    }
}
