/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: los filtros de `filter` en el lienzo 2D.
//!
//! <https://html.spec.whatwg.org/multipage/#filters>

use euclid::default::{Point2D, Rect, Size2D, Vector2D};
use servo_canvas_traits::canvas::CanvasFilter;

use crate::canvas_data::MAX_SHADOW_BLUR;
use crate::vello_cpu_backend::desenfocar;

/// Los trabajos intermedios más grandes que esto se dejan sin hacer, para que una página no pueda
/// gastar toda la memoria pidiendo filtros enormes.
const MAX_AREA: i64 = 32 << 20;

/// Un trozo de dibujo, en píxeles RGBA premultiplicados, y qué parte del lienzo ocupa.
pub(crate) struct Layer {
    pub(crate) pixels: Vec<[u8; 4]>,
    pub(crate) area: Rect<i32>,
}

pub(crate) fn is_affordable(area: &Rect<i32>) -> bool {
    let Size2D { width, height, .. } = area.size;
    width <= i32::from(i16::MAX) &&
        height <= i32::from(i16::MAX) &&
        i64::from(width) * i64::from(height) <= MAX_AREA
}

fn deviation(deviation: f64) -> f64 {
    deviation.min(MAX_SHADOW_BLUR / 2.)
}

/// El desenfoque deja de notarse a las tres desviaciones.
fn blur_reach(blur: f64) -> i32 {
    if blur > 0. {
        (deviation(blur) * 3.).ceil() as i32 + 1
    } else {
        0
    }
}

/// A qué distancia de un píxel puede cambiar el resultado de los filtros.
pub(crate) fn reach(filters: &[CanvasFilter]) -> i32 {
    filters
        .iter()
        .map(|filter| match filter {
            CanvasFilter::Blur(blur) => blur_reach(*blur),
            CanvasFilter::ColorMatrix(_) => 0,
            CanvasFilter::DropShadow { offset, blur, .. } => {
                let offset = round(*offset);
                blur_reach(*blur).saturating_add(offset.x.abs().max(offset.y.abs()))
            },
        })
        .fold(0, i32::saturating_add)
}

fn round(offset: Vector2D<f64>) -> Vector2D<i32> {
    // Más lejos no hay lienzo.
    let round = |value: f64| value.round().clamp(-1e6, 1e6) as i32;
    Vector2D::new(round(offset.x), round(offset.y))
}

impl Layer {
    /// El mismo dibujo recortado o ampliado con transparencia hasta ocupar `area`.
    pub(crate) fn resized(self, area: Rect<i32>) -> Option<Layer> {
        if area == self.area {
            return Some(self);
        }
        if !is_affordable(&area) {
            return None;
        }
        let mut layer = Layer {
            pixels: vec![[0; 4]; (area.size.width * area.size.height) as usize],
            area,
        };
        layer.for_each_shared_row(&self, |to, from| to.copy_from_slice(from));
        Some(layer)
    }

    fn for_each_shared_row(&mut self, other: &Layer, mut f: impl FnMut(&mut [[u8; 4]], &[[u8; 4]])) {
        let Some(shared) = self.area.intersection(&other.area) else {
            return;
        };
        let index = |area: &Rect<i32>, at: Point2D<i32>| {
            let at = at - area.origin;
            (at.y * area.size.width + at.x) as usize
        };
        let width = shared.size.width as usize;
        for y in shared.min_y()..shared.max_y() {
            let start = Point2D::new(shared.min_x(), y);
            let (to, from) = (index(&self.area, start), index(&other.area, start));
            f(&mut self.pixels[to..to + width], &other.pixels[from..from + width]);
        }
    }

    fn blurred(self, blur: f64, needed: &Rect<i32>) -> Option<Layer> {
        let reach = blur_reach(blur);
        let area = self
            .area
            .inflate(reach, reach)
            .intersection(&needed.inflate(reach, reach))?;
        let mut layer = self.resized(area)?;
        let (width, height) = (area.size.width as usize, area.size.height as usize);
        for channel in 0..4 {
            let mut values: Vec<u8> = layer.pixels.iter().map(|pixel| pixel[channel]).collect();
            desenfocar(&mut values, width, height, deviation(blur));
            for (pixel, value) in layer.pixels.iter_mut().zip(values) {
                pixel[channel] = value;
            }
        }
        // Cada canal se redondea por su lado.
        for [red, green, blue, alpha] in &mut layer.pixels {
            for channel in [red, green, blue] {
                *channel = (*channel).min(*alpha);
            }
        }
        Some(layer)
    }

    fn recolored(mut self, matrix: &[f32; 20]) -> Layer {
        // Los dibujos suelen repetir color en píxeles seguidos.
        let mut last = ([0; 4], [0; 4]);
        for pixel in &mut self.pixels {
            if pixel[3] == 0 {
                continue;
            }
            if *pixel != last.0 {
                last = (*pixel, recolor(*pixel, matrix));
            }
            *pixel = last.1;
        }
        self
    }
}

fn recolor([red, green, blue, alpha]: [u8; 4], matrix: &[f32; 20]) -> [u8; 4] {
    let opacity = f32::from(alpha);
    let color = [
        f32::from(red) / opacity,
        f32::from(green) / opacity,
        f32::from(blue) / opacity,
        opacity / 255.,
        1.,
    ];
    let channel = |row: usize| -> f32 {
        matrix[row * 5..row * 5 + 5]
            .iter()
            .zip(color)
            .map(|(factor, value)| factor * value)
            .sum::<f32>()
            .clamp(0., 1.)
    };
    let alpha = channel(3);
    let premultiplied = |row| (channel(row) * alpha * 255.).round() as u8;
    [
        premultiplied(0),
        premultiplied(1),
        premultiplied(2),
        (alpha * 255.).round() as u8,
    ]
}

/// Aplica los filtros en orden. Solo hace falta que el resultado sea exacto dentro de `needed`.
/// Devuelve `None` si no queda nada o si costaría demasiado.
pub(crate) fn apply(
    mut layer: Layer,
    filters: &[CanvasFilter],
    needed: Rect<i32>,
) -> Option<Layer> {
    for (index, filter) in filters.iter().enumerate() {
        let remaining = reach(&filters[index + 1..]);
        let needed = needed.inflate(remaining, remaining);
        layer = match filter {
            CanvasFilter::Blur(blur) => layer.blurred(*blur, &needed)?,
            CanvasFilter::ColorMatrix(matrix) => layer.recolored(matrix),
            CanvasFilter::DropShadow {
                offset,
                blur,
                color,
            } => {
                let shades: Vec<[u8; 4]> = (0..=255u8)
                    .map(|shape| {
                        let alpha = f32::from(shape) / 255. * color[3];
                        let channel = |value: f32| (value * alpha * 255.).round() as u8;
                        [
                            channel(color[0]),
                            channel(color[1]),
                            channel(color[2]),
                            (alpha * 255.).round() as u8,
                        ]
                    })
                    .collect();
                let shadow = Layer {
                    pixels: layer
                        .pixels
                        .iter()
                        .map(|pixel| shades[pixel[3] as usize])
                        .collect(),
                    area: layer.area.translate(round(*offset)),
                };
                // La sombra puede caer entera fuera de lo que se ve.
                match shadow.blurred(*blur, &needed) {
                    Some(shadow) => {
                        let area = layer.area.union(&shadow.area).intersection(&needed)?;
                        let mut result = shadow.resized(area)?;
                        result.for_each_shared_row(&layer, |to, from| {
                            for (below, above) in to.iter_mut().zip(from) {
                                let rest = 255 - u32::from(above[3]);
                                for (below, above) in below.iter_mut().zip(above) {
                                    let seen = (u32::from(*below) * rest + 127) / 255;
                                    *below = (seen + u32::from(*above)).min(255) as u8;
                                }
                            }
                        });
                        result
                    },
                    None => layer,
                }
            },
        };
        let area = layer.area.intersection(&needed)?;
        layer = layer.resized(area)?;
    }
    Some(layer)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    fn square(size: i32) -> Layer {
        Layer {
            pixels: vec![RED; (size * size) as usize],
            area: Rect::new(Point2D::new(10, 10), Size2D::new(size, size)),
        }
    }

    fn at(layer: &Layer, x: i32, y: i32) -> [u8; 4] {
        let area = layer.area;
        if !area.contains(Point2D::new(x, y)) {
            return [0; 4];
        }
        layer.pixels[((y - area.min_y()) * area.size.width + x - area.min_x()) as usize]
    }

    fn canvas() -> Rect<i32> {
        Rect::new(Point2D::zero(), Size2D::new(60, 60))
    }

    #[test]
    fn recolors_the_unpremultiplied_color() {
        let invert = [
            -1., 0., 0., 0., 1., 0., -1., 0., 0., 1., 0., 0., -1., 0., 1., 0., 0., 0., 1., 0.,
        ];
        assert_eq!(recolor(RED, &invert), [0, 255, 255, 255]);
        assert_eq!(recolor([128, 0, 0, 128], &invert), [0, 128, 128, 128]);
    }

    #[test]
    fn drop_shadow_stays_behind() {
        let shadow = CanvasFilter::DropShadow {
            offset: Vector2D::new(5., 0.),
            blur: 0.,
            color: [0., 0., 1., 1.],
        };
        let result = apply(square(10), &[shadow], canvas()).unwrap();
        assert_eq!(at(&result, 12, 12), RED);
        assert_eq!(at(&result, 17, 12), RED);
        assert_eq!(at(&result, 22, 12), [0, 0, 255, 255]);
        assert_eq!(at(&result, 27, 12), [0; 4]);
    }

    #[test]
    fn blur_spreads_and_keeps_colors_premultiplied() {
        let result = apply(square(10), &[CanvasFilter::Blur(3.)], canvas()).unwrap();
        assert!(at(&result, 8, 15)[3] > 0);
        assert!(at(&result, 10, 15)[3] < 255);
        assert!(result.pixels.iter().all(|pixel| pixel[0] <= pixel[3]));
    }

    #[test]
    fn refuses_to_use_too_much_memory() {
        let shadow = CanvasFilter::DropShadow {
            offset: Vector2D::new(1e9, 0.),
            blur: 1e9,
            color: [0., 0., 0., 1.],
        };
        assert!(reach(&[shadow.clone(), shadow.clone()]) > 0);
        let result = apply(square(10), &[shadow], canvas()).unwrap();
        assert_eq!(at(&result, 12, 12), RED);
        let area = Rect::new(Point2D::zero(), Size2D::new(30000, 30000));
        assert!(square(10).resized(area).is_none());
    }
}
