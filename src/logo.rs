// Logotipo generado por código. Lo comparten la ventana (main.rs) y el icono
// del ejecutable (build.rs), por eso no usa nada externo.

/// Píxeles RGBA del logotipo: un engranaje (Rust) con una aguja de brújula (Nav).
pub fn pixeles(lado: u32) -> Vec<u8> {
    // Cada píxel promedia varias muestras para que los bordes salgan limpios.
    const MUESTRAS: u32 = 4;
    let mut salida = Vec::with_capacity((lado * lado * 4) as usize);
    for y in 0..lado {
        for x in 0..lado {
            let mut suma = [0.0f32; 4];
            for sy in 0..MUESTRAS {
                for sx in 0..MUESTRAS {
                    let punto = |p: u32, s: u32| {
                        (p as f32 + (s as f32 + 0.5) / MUESTRAS as f32) / lado as f32 * 2.0 - 1.0
                    };
                    if let Some(color) = muestra(punto(x, sx), punto(y, sy), lado) {
                        for (total, canal) in suma.iter_mut().zip(color) {
                            *total += canal;
                        }
                        suma[3] += 1.0;
                    }
                }
            }
            let opacas = suma[3].max(1.0);
            for canal in &suma[..3] {
                salida.push((canal / opacas) as u8);
            }
            salida.push((suma[3] / (MUESTRAS * MUESTRAS) as f32 * 255.0) as u8);
        }
    }
    salida
}

/// Color en un punto de -1 a 1, o nada si es transparente.
fn muestra(x: f32, y: f32, lado: u32) -> Option<[f32; 3]> {
    const ENGRANAJE: [f32; 3] = [18.0, 78.0, 102.0];
    const ESFERA: [f32; 3] = [232.0, 244.0, 248.0];
    const NORTE: [f32; 3] = [240.0, 106.0, 72.0];
    const SUR: [f32; 3] = [18.0, 78.0, 102.0];

    let radio = (x * x + y * y).sqrt();
    let angulo = y.atan2(x);
    // En tamaños pequeños, menos dientes y más gruesos: si no, se ven borrosos.
    let dientes = if lado <= 24 { 8.0 } else { 12.0 };
    let onda = (angulo * dientes).cos();
    let diente = ((onda + 0.15) * 4.0).clamp(0.0, 1.0);
    if radio > 0.83 + 0.15 * diente {
        return None;
    }
    if radio > 0.66 {
        return Some(ENGRANAJE);
    }
    // Aguja: un rombo alargado girado hacia el noreste.
    let (seno, coseno) = std::f32::consts::FRAC_PI_4.sin_cos();
    let largo = x * coseno - y * seno;
    let ancho = x * seno + y * coseno;
    let grosor = if lado <= 24 { 0.30 } else { 0.22 };
    if largo.abs() / 0.58 + ancho.abs() / grosor <= 1.0 {
        return Some(if largo > 0.0 { NORTE } else { SUR });
    }
    Some(ESFERA)
}
