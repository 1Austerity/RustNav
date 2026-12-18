//! Incrusta el icono en el ejecutable de Windows.

#[path = "src/logo.rs"]
mod logo;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/logo.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let salida = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("rustnav.ico");
    std::fs::write(&salida, ico(&[16, 32, 48, 256])).expect("no se pudo escribir el icono");
    let mut recurso = winresource::WindowsResource::new();
    recurso.set_icon(salida.to_str().expect("ruta no UTF-8"));
    recurso.set("ProductName", "RustNav");
    recurso.set("FileDescription", "RustNav");
    if let Err(error) = recurso.compile() {
        println!("cargo:warning=No se pudo incrustar el icono: {error}");
    }
}

fn ico(lados: &[u32]) -> Vec<u8> {
    let imagenes: Vec<Vec<u8>> = lados.iter().map(|&l| dib(l)).collect();
    let mut salida = vec![0, 0, 1, 0];
    salida.extend((lados.len() as u16).to_le_bytes());
    let mut desplazamiento = 6 + 16 * lados.len() as u32;
    for (&lado, imagen) in lados.iter().zip(&imagenes) {
        // En el formato ICO, 0 significa 256.
        let medida = if lado >= 256 { 0 } else { lado as u8 };
        salida.extend([medida, medida, 0, 0, 1, 0, 32, 0]);
        salida.extend((imagen.len() as u32).to_le_bytes());
        salida.extend(desplazamiento.to_le_bytes());
        desplazamiento += imagen.len() as u32;
    }
    for imagen in imagenes {
        salida.extend(imagen);
    }
    salida
}

/// Mapa de bits de 32 bits, de abajo arriba, con la máscara vacía.
fn dib(lado: u32) -> Vec<u8> {
    let rgba = logo::pixeles(lado);
    let mut salida = Vec::new();
    salida.extend(40u32.to_le_bytes());
    salida.extend((lado as i32).to_le_bytes());
    salida.extend((lado as i32 * 2).to_le_bytes());
    salida.extend(1u16.to_le_bytes());
    salida.extend(32u16.to_le_bytes());
    salida.extend([0u8; 24]);
    for fila in rgba.chunks(lado as usize * 4).rev() {
        for p in fila.chunks(4) {
            salida.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    let fila_mascara = lado.div_ceil(32) * 4;
    salida.extend(vec![0u8; (fila_mascara * lado) as usize]);
    salida
}
