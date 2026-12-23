//! Convierte lo que se escribe en la barra de direcciones en una URL o una búsqueda.

use url::Url;

use crate::almacen::Buscador;

pub fn interpretar(entrada: &str, buscador: Buscador) -> Option<Url> {
    let texto = entrada.trim();
    if texto.is_empty() {
        return None;
    }

    if es_ruta_windows(texto) {
        return Url::from_file_path(texto).ok();
    }

    let minusculas = texto.to_ascii_lowercase();
    let con_esquema = ["http://", "https://", "file://", "about:", "data:"]
        .iter()
        .any(|esquema| minusculas.starts_with(esquema));
    if con_esquema {
        return Url::parse(texto).ok().or_else(|| busqueda(texto, buscador));
    }

    if !texto.contains(char::is_whitespace) && parece_host(texto) {
        let esquema = if es_local(texto) { "http" } else { "https" };
        if let Ok(url) = Url::parse(&format!("{esquema}://{texto}")) {
            return Some(url);
        }
    }

    busqueda(texto, buscador)
}

/// Sitio de una dirección, sin «www.». Nada si no es una web.
pub fn sitio(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// Esquema, nombre y puerto de una web. Los permisos se guardan así, para que lo concedido a una
/// página cifrada no valga para la misma sin cifrar ni para otro puerto.
pub fn origen(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

/// Muestra las letras no inglesas tal cual («ó» en lugar de «%C3%B3»). Solo letras:
/// los símbolos y los caracteres invisibles servirían para disfrazar una dirección.
pub fn legible(url: &str) -> String {
    let bytes = url.as_bytes();
    let valor = |i: usize| {
        (bytes.get(i) == Some(&b'%'))
            .then(|| url.get(i + 1..i + 3))
            .flatten()
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    let mut salida = String::with_capacity(url.len());
    let mut resto = url;
    while let Some(primero) = resto.chars().next() {
        let i = url.len() - resto.len();
        let largo = match valor(i) {
            Some(0xC2..=0xDF) => 2,
            Some(0xE0..=0xEF) => 3,
            Some(0xF0..=0xF4) => 4,
            _ => 0,
        };
        let codificado: Option<Vec<u8>> = (0..largo).map(|n| valor(i + n * 3)).collect();
        let letra = codificado
            .and_then(|b| String::from_utf8(b).ok())
            .filter(|l| !l.is_empty() && l.chars().all(char::is_alphabetic));
        if let Some(letra) = letra {
            salida.push_str(&letra);
            resto = &resto[largo * 3..];
        } else {
            salida.push(primero);
            resto = &resto[primero.len_utf8()..];
        }
    }
    salida
}

fn busqueda(texto: &str, buscador: Buscador) -> Option<Url> {
    Url::parse_with_params(buscador.base(), [(buscador.parametro(), texto)]).ok()
}

fn es_ruta_windows(texto: &str) -> bool {
    let b = texto.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn anfitrion(texto: &str) -> &str {
    let fin = texto.find(['/', '?', '#']).unwrap_or(texto.len());
    let autoridad = &texto[..fin];
    if autoridad.starts_with('[') {
        return autoridad;
    }
    match autoridad.rsplit_once(':') {
        Some((host, puerto)) if puerto.parse::<u16>().is_ok() => host,
        _ => autoridad,
    }
}

fn es_local(texto: &str) -> bool {
    let host = anfitrion(texto);
    host == "localhost" || host == "127.0.0.1" || host.starts_with("[::1]")
}

fn parece_host(texto: &str) -> bool {
    let host = anfitrion(texto);
    if es_local(texto) {
        return true;
    }
    if host.contains('@') {
        return false;
    }
    let partes: Vec<&str> = host.split('.').collect();
    if partes.len() < 2 || partes.iter().any(|p| p.is_empty()) {
        return false;
    }
    if !host
        .chars()
        .all(|c| c.is_alphanumeric() || c == '.' || c == '-')
    {
        return false;
    }
    let ultima = partes.last().copied().unwrap_or_default();
    // Dirección IPv4 o un dominio de primer nivel con letras («3.14» es una búsqueda).
    let es_ipv4 = host.parse::<std::net::Ipv4Addr>().is_ok();
    es_ipv4 || (ultima.chars().count() >= 2 && ultima.chars().all(char::is_alphabetic))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn ir(texto: &str) -> String {
        interpretar(texto, Buscador::Google).unwrap().to_string()
    }

    #[test]
    fn reconoce_direcciones() {
        assert_eq!(ir("example.com"), "https://example.com/");
        assert_eq!(ir("es.wikipedia.org/wiki/Rust"), "https://es.wikipedia.org/wiki/Rust");
        assert_eq!(ir("http://example.com/a b"), "http://example.com/a%20b");
        assert_eq!(ir("localhost:3000"), "http://localhost:3000/");
        assert_eq!(ir("192.168.1.1"), "https://192.168.1.1/");
    }

    #[test]
    fn lo_demas_es_busqueda() {
        assert_eq!(ir("hola mundo"), "https://www.google.com/search?q=hola+mundo");
        assert_eq!(ir("3.14"), "https://www.google.com/search?q=3.14");
        assert_eq!(ir("rust"), "https://www.google.com/search?q=rust");
        assert!(interpretar("   ", Buscador::Google).is_none());
    }

    #[test]
    fn muestra_tildes_sin_ocultar_nada() {
        let url = "https://es.wikipedia.org/wiki/programaci%C3%B3n";
        assert_eq!(legible(url), "https://es.wikipedia.org/wiki/programación");
        assert_eq!(ir(&legible(url)), url);
        // Espacios, barras, texto invertido (U+202E) y secuencias rotas no se tocan.
        for igual in ["https://a.es/%20%2F%25", "https://a.es/%E2%80%AE", "https://a.es/%C3%", "https://a.es/%C3%zz%B3"] {
            assert_eq!(legible(igual), igual);
        }
    }

    #[test]
    fn reconoce_el_sitio() {
        assert_eq!(sitio("https://www.example.com/a?b").as_deref(), Some("example.com"));
        assert_eq!(sitio("https://mapas.example.com/").as_deref(), Some("mapas.example.com"));
        assert!(sitio("file:///C:/a.html").is_none());
        assert!(sitio("").is_none());
    }

    #[test]
    fn no_ejecuta_javascript() {
        assert!(ir("javascript:alert(1)").starts_with("https://www.google.com/search"));
    }

    #[cfg(windows)]
    #[test]
    fn abre_rutas_locales() {
        assert_eq!(ir(r"C:\datos\pagina.html"), "file:///C:/datos/pagina.html");
    }
}
