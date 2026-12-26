// Logotipo generado por código. Lo comparten la ventana (main.rs) y el icono
// del ejecutable (build.rs), por eso no usa nada externo.

/// Colores del engranaje, de la esfera y de la mitad sur de la aguja; sin esfera, se ve el fondo.
type Colores = ([f32; 3], Option<[f32; 3]>, [f32; 3]);

const NORMAL: Colores = (
    [18.0, 78.0, 102.0],
    Some([232.0, 244.0, 248.0]),
    [18.0, 78.0, 102.0],
);
/// Para el casco de la ventana, que es oscuro.
const CLARO: Colores = ([222.0, 236.0, 241.0], None, [222.0, 236.0, 241.0]);

/// Píxeles RGBA del logotipo: un engranaje (Rust) con una aguja de brújula (Nav).
pub fn pixeles(lado: u32) -> Vec<u8> {
    dibujar(lado, &NORMAL)
}

/// El logotipo para fondos oscuros.
#[allow(dead_code)] // build.rs comparte este archivo y solo usa el normal.
pub fn pixeles_claros(lado: u32) -> Vec<u8> {
    dibujar(lado, &CLARO)
}

fn dibujar(lado: u32, colores: &Colores) -> Vec<u8> {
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
                    if let Some(color) = muestra(punto(x, sx), punto(y, sy), lado, colores) {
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
fn muestra(x: f32, y: f32, lado: u32, colores: &Colores) -> Option<[f32; 3]> {
    const NORTE: [f32; 3] = [240.0, 106.0, 72.0];
    let (engranaje, esfera, sur) = *colores;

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
        return Some(engranaje);
    }
    // Aguja: un rombo alargado girado hacia el noreste.
    let (seno, coseno) = std::f32::consts::FRAC_PI_4.sin_cos();
    let largo = x * coseno - y * seno;
    let ancho = x * seno + y * coseno;
    let grosor = if lado <= 24 { 0.30 } else { 0.22 };
    if largo.abs() / 0.58 + ancho.abs() / grosor <= 1.0 {
        return Some(if largo > 0.0 { NORTE } else { sur });
    }
    esfera
}
