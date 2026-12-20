//! Cambia un sonido Ogg (Vorbis u Opus) de envoltorio, a WebM, sin tocar el sonido.
//!
//! Windows sabe descodificar Vorbis y Opus, pero solo deja abrir archivos Ogg a las
//! aplicaciones de su tienda. Muchos juegos traen así sus sonidos.

/// Muestras por segundo con las que cuenta el tiempo Opus, sea cual sea el sonido.
const OPUS: u32 = 48_000;
/// Duración de cada grupo de paquetes, en milésimas. Solo se puede saltar a su principio.
const GRUPO: u64 = 1_000;

pub struct Webm {
    pub datos: Vec<u8>,
    /// Muestras que sobran al principio y las que hay después, a `frecuencia`.
    pub sobran: u64,
    pub muestras: Option<u64>,
    pub frecuencia: u32,
}

struct Paquetes<'a> {
    paquetes: Vec<Vec<u8>>,
    /// Posición, en muestras, al final de la última página.
    fin: Option<u64>,
    resto: &'a [u8],
}

/// Los paquetes del primer sonido que haya en el archivo.
fn separar(datos: &[u8]) -> Option<Paquetes<'_>> {
    let mut flujo = None;
    let mut salida = Paquetes {
        paquetes: Vec::new(),
        fin: None,
        resto: datos,
    };
    let mut a_medias: Vec<u8> = Vec::new();
    while let Some(pagina) = salida.resto.get(..27) {
        if &pagina[..4] != b"OggS" {
            // Basura entre páginas: sigue en la siguiente.
            let Some(salto) = salida.resto[1..].windows(4).position(|v| v == b"OggS") else {
                break;
            };
            salida.resto = &salida.resto[1 + salto..];
            continue;
        }
        let (opciones, cuantos) = (pagina[5], pagina[26] as usize);
        let posicion = u64::from_le_bytes(pagina[6..14].try_into().ok()?);
        let serie = u32::from_le_bytes(pagina[14..18].try_into().ok()?);
        let Some(tabla) = salida.resto.get(27..27 + cuantos) else {
            break;
        };
        let largo: usize = tabla.iter().map(|t| *t as usize).sum();
        let mut cuerpo = &salida.resto[27 + cuantos..];
        let entera = cuerpo.len() >= largo;
        cuerpo = &cuerpo[..largo.min(cuerpo.len())];
        salida.resto = salida.resto.get(27 + cuantos + largo..).unwrap_or(&[]);

        if opciones & 2 != 0 {
            let es_sonido = cuerpo.starts_with(b"\x01vorbis") || cuerpo.starts_with(b"OpusHead");
            if flujo.is_none() && es_sonido {
                flujo = Some(serie);
            } else if salida.paquetes.len() > 3 {
                // Otro sonido detrás del primero.
                break;
            }
        }
        if flujo != Some(serie) {
            continue;
        }
        if opciones & 1 == 0 {
            a_medias.clear();
        }
        for trozo in tabla {
            let trozo = *trozo as usize;
            let Some((este, siguen)) = cuerpo.split_at_checked(trozo) else {
                break;
            };
            a_medias.extend_from_slice(este);
            cuerpo = siguen;
            if trozo < 255 {
                salida.paquetes.push(std::mem::take(&mut a_medias));
            }
        }
        if entera && posicion != u64::MAX {
            salida.fin = Some(posicion);
        }
    }
    Some(salida)
}

/// Lee bits desde el final de un bloque hacia el principio.
struct AlReves<'a> {
    datos: &'a [u8],
    leidos: usize,
}

impl AlReves<'_> {
    fn quedan(&self) -> usize {
        self.datos.len() * 8 - self.leidos
    }

    fn leer(&mut self, cuantos: usize) -> u32 {
        (0..cuantos).fold(0, |valor, _| {
            let Some(byte) = self.datos.len().checked_sub(1 + self.leidos / 8) else {
                return valor << 1;
            };
            let bit = self.datos[byte] >> (7 - self.leidos % 8) & 1;
            self.leidos += 1;
            valor << 1 | u32::from(bit)
        })
    }
}

/// Si cada modo de Vorbis usa bloques largos. Están al final de la tercera cabecera, que
/// es larguísima: se busca desde atrás, como hacen otros programas.
fn modos(cabecera: &[u8]) -> Option<Vec<bool>> {
    let mut bits = AlReves {
        datos: cabecera,
        leidos: 0,
    };
    while bits.leer(1) == 0 {
        if bits.quedan() < 97 {
            return None;
        }
    }
    let inicio = bits.leidos;
    let (mut cuantos, mut encontrados) = (0, None);
    while bits.quedan() >= 97 {
        if bits.leer(8) > 63 || bits.leer(16) != 0 || bits.leer(16) != 0 {
            break;
        }
        bits.leer(1);
        cuantos += 1;
        if cuantos > 64 {
            break;
        }
        let aqui = bits.leidos;
        if bits.leer(6) + 1 == cuantos {
            encontrados = Some(cuantos);
        }
        bits.leidos = aqui;
    }
    let cuantos = encontrados? as usize;
    bits.leidos = inicio;
    let mut largos = vec![false; cuantos];
    for largo in largos.iter_mut().rev() {
        bits.leer(40);
        *largo = bits.leer(1) == 1;
    }
    Some(largos)
}

fn muestras_opus(paquete: &[u8]) -> u64 {
    let Some(&cabecera) = paquete.first() else {
        return 0;
    };
    let tramo = match cabecera >> 3 {
        modo @ 0..=11 => [480, 960, 1920, 2880][modo as usize % 4],
        modo @ 12..=15 => [480, 960][modo as usize % 2],
        modo => [120, 240, 480, 960][modo as usize % 4],
    };
    let tramos = match cabecera & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u64::from(paquete.get(1).copied().unwrap_or(0) & 63),
    };
    tramo * tramos
}

fn elemento(salida: &mut Vec<u8>, id: &[u8], contenido: &[u8]) {
    salida.extend_from_slice(id);
    salida.extend_from_slice(&(contenido.len() as u64 | 1 << 56).to_be_bytes());
    salida.extend_from_slice(contenido);
}

fn numero(salida: &mut Vec<u8>, id: &[u8], valor: u64) {
    elemento(salida, id, &valor.to_be_bytes());
}

pub fn a_webm(datos: &[u8]) -> Option<Webm> {
    let Paquetes { paquetes, fin, .. } = separar(datos)?;
    let primero = paquetes.first()?;
    let opus = primero.starts_with(b"OpusHead");
    let (canales, frecuencia, sobran, privado, cabeceras);
    let mut tamanos: Box<dyn FnMut(&[u8]) -> u64>;
    if opus {
        canales = *primero.get(9)?;
        frecuencia = OPUS;
        sobran = u64::from(u16::from_le_bytes([*primero.get(10)?, *primero.get(11)?]));
        privado = primero.clone();
        cabeceras = 2;
        tamanos = Box::new(muestras_opus);
    } else {
        canales = *primero.get(11)?;
        frecuencia = u32::from_le_bytes(primero.get(12..16)?.try_into().ok()?);
        sobran = 0;
        let bloques = *primero.get(28)?;
        let (corto, largo) = (1u64 << (bloques & 15), 1u64 << (bloques >> 4));
        let (notas, ajustes) = (paquetes.get(1)?, paquetes.get(2)?);
        if !ajustes.starts_with(b"\x05vorbis") {
            return None;
        }
        let modos = modos(ajustes)?;
        // Las tres cabeceras juntas, con la medida de las dos primeras delante.
        let mut juntas = vec![2];
        for cabecera in [primero, notas] {
            juntas.extend(std::iter::repeat_n(255, cabecera.len() / 255));
            juntas.push((cabecera.len() % 255) as u8);
        }
        for cabecera in [primero, notas, ajustes] {
            juntas.extend_from_slice(cabecera);
        }
        privado = juntas;
        cabeceras = 3;
        let mascara = modos.len().next_power_of_two() - 1;
        let mut anterior = None;
        tamanos = Box::new(move |paquete: &[u8]| {
            let modo = paquete.first().map_or(0, |b| (*b as usize >> 1) & mascara);
            let actual = match modos.get(modo) {
                Some(true) => largo,
                _ => corto,
            };
            // Cada bloque se funde con el anterior: el primero todavía no suena.
            anterior.replace(actual).map_or(0, |a: u64| (a + actual) / 4)
        });
    }
    if canales == 0 || frecuencia == 0 {
        return None;
    }

    // Los paquetes, en grupos: (milésima en que empieza, contenido).
    let mut grupos: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut posicion = 0u64;
    for paquete in paquetes.iter().skip(cabeceras) {
        // Un paquete de Vorbis que no es de sonido no debe llegar al descodificador.
        if paquete.is_empty() || (!opus && paquete[0] & 1 != 0) {
            continue;
        }
        let ms = posicion * 1_000 / u64::from(frecuencia);
        if grupos.last().is_none_or(|(inicio, _)| ms >= inicio + GRUPO) {
            let mut grupo = Vec::new();
            numero(&mut grupo, &[0xE7], ms);
            grupos.push((ms, grupo));
        }
        let (inicio, grupo) = grupos.last_mut()?;
        let mut bloque = vec![0x81];
        bloque.extend_from_slice(&((ms - *inicio) as i16).to_be_bytes());
        bloque.push(0x80);
        bloque.extend_from_slice(paquete);
        elemento(grupo, &[0xA3], &bloque);
        posicion += tamanos(paquete);
    }
    if grupos.is_empty() {
        return None;
    }
    // La última página dice dónde acaba de verdad: el último bloque suele traer relleno.
    let muestras = fin
        .filter(|fin| *fin <= posicion && *fin + 8 * 8_192 >= posicion)
        .unwrap_or(posicion)
        .saturating_sub(sobran);

    let mut sonido = Vec::new();
    elemento(&mut sonido, &[0xB5], &f64::from(frecuencia).to_be_bytes());
    numero(&mut sonido, &[0x9F], u64::from(canales));
    let mut pista = Vec::new();
    numero(&mut pista, &[0xD7], 1);
    numero(&mut pista, &[0x73, 0xC5], 1);
    numero(&mut pista, &[0x83], 2);
    elemento(&mut pista, &[0x86], if opus { b"A_OPUS" } else { b"A_VORBIS" });
    if opus {
        numero(&mut pista, &[0x56, 0xAA], sobran * 1_000_000_000 / u64::from(OPUS));
        numero(&mut pista, &[0x56, 0xBB], 80_000_000);
    }
    elemento(&mut pista, &[0x63, 0xA2], &privado);
    elemento(&mut pista, &[0xE1], &sonido);
    let mut pistas = Vec::new();
    elemento(&mut pistas, &[0xAE], &pista);

    let mut ficha = Vec::new();
    numero(&mut ficha, &[0x2A, 0xD7, 0xB1], 1_000_000);
    let duracion = muestras as f64 * 1_000. / f64::from(frecuencia);
    elemento(&mut ficha, &[0x44, 0x89], &duracion.to_be_bytes());
    elemento(&mut ficha, &[0x4D, 0x80], b"RustNav");
    elemento(&mut ficha, &[0x57, 0x41], b"RustNav");

    let mut cuerpo = Vec::new();
    elemento(&mut cuerpo, &[0x15, 0x49, 0xA9, 0x66], &ficha);
    elemento(&mut cuerpo, &[0x16, 0x54, 0xAE, 0x6B], &pistas);
    // El índice va delante. Mide siempre lo mismo, así que se puede calcular dos veces:
    // la primera para saber cuánto desplaza lo que viene detrás.
    let indice = |desde: usize| {
        let (mut puntos, mut donde) = (Vec::new(), desde);
        for (ms, grupo) in &grupos {
            let mut sitio = Vec::new();
            numero(&mut sitio, &[0xF7], 1);
            numero(&mut sitio, &[0xF1], donde as u64);
            let mut punto = Vec::new();
            numero(&mut punto, &[0xB3], *ms);
            elemento(&mut punto, &[0xB7], &sitio);
            elemento(&mut puntos, &[0xBB], &punto);
            donde += 12 + grupo.len();
        }
        let mut salida = Vec::new();
        elemento(&mut salida, &[0x1C, 0x53, 0xBB, 0x6B], &puntos);
        salida
    };
    let desde = cuerpo.len() + indice(0).len();
    cuerpo.extend(indice(desde));
    for (_, grupo) in &grupos {
        elemento(&mut cuerpo, &[0x1F, 0x43, 0xB6, 0x75], grupo);
    }

    let mut portada = Vec::new();
    numero(&mut portada, &[0x42, 0x86], 1);
    numero(&mut portada, &[0x42, 0xF7], 1);
    numero(&mut portada, &[0x42, 0xF2], 4);
    numero(&mut portada, &[0x42, 0xF3], 8);
    elemento(&mut portada, &[0x42, 0x82], b"webm");
    numero(&mut portada, &[0x42, 0x87], 4);
    numero(&mut portada, &[0x42, 0x85], 2);
    let mut datos = Vec::with_capacity(cuerpo.len() + 128);
    elemento(&mut datos, &[0x1A, 0x45, 0xDF, 0xA3], &portada);
    elemento(&mut datos, &[0x18, 0x53, 0x80, 0x67], &cuerpo);
    Some(Webm {
        datos,
        sobran,
        muestras: fin.map(|_| muestras),
        frecuencia,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una página con un paquete por trozo.
    fn pagina(opciones: u8, posicion: u64, paquetes: &[&[u8]]) -> Vec<u8> {
        let mut salida = b"OggS\0".to_vec();
        salida.push(opciones);
        salida.extend(posicion.to_le_bytes());
        salida.extend([7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut tabla = Vec::new();
        for paquete in paquetes {
            tabla.extend(std::iter::repeat_n(255u8, paquete.len() / 255));
            tabla.push((paquete.len() % 255) as u8);
        }
        salida.push(tabla.len() as u8);
        salida.extend(&tabla);
        paquetes.iter().for_each(|p| salida.extend(*p));
        salida
    }

    fn opus() -> Vec<u8> {
        let mut cabecera = b"OpusHead\x01\x02".to_vec();
        cabecera.extend(312u16.to_le_bytes());
        cabecera.extend(48_000u32.to_le_bytes());
        cabecera.extend([0, 0, 0]);
        let mut datos = pagina(2, 0, &[&cabecera]);
        datos.extend(pagina(0, 0, &[b"OpusTags"]));
        // Tres paquetes de 20 milésimas, uno de ellos de más de 255 bytes.
        let largo = [vec![0xFC], vec![1; 600]].concat();
        datos.extend(pagina(4, 2_880, &[&[0xFC, 1, 2], &largo, &[0xFC, 3]]));
        datos
    }

    #[test]
    fn cambia_de_envoltorio() {
        let webm = a_webm(&opus()).unwrap();
        assert!(webm.datos.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));
        assert_eq!((webm.sobran, webm.muestras), (312, Some(2_880 - 312)));
        assert!(webm.datos.windows(6).any(|v| v == b"A_OPUS"));
    }

    #[test]
    fn aguanta_archivos_rotos() {
        let datos = opus();
        for corte in 0..datos.len() {
            let _ = a_webm(&datos[..corte]);
        }
        for i in 0..datos.len() {
            let mut roto = datos.clone();
            roto[i] ^= 0xFF;
            let _ = a_webm(&roto);
        }
        for n in [0, 1, 13, 400] {
            let _ = modos(&vec![0xFF; n]);
            let _ = modos(&vec![0; n]);
        }
    }
}
