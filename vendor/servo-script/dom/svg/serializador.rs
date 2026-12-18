/* Cambio local de Oxido (RustNav).
 *
 * Convierte un `<svg>` de la página en un documento SVG independiente que el
 * intérprete de SVG entienda.
 *
 * El serializador XML genérico repetía `xmlns` cuando la página ya lo escribía
 * (documento inválido: el icono no salía) y no tenía en cuenta la hoja de
 * estilos (iconos negros). Aquí los colores y trazos se toman del estilo ya
 * calculado por el motor. */

use std::collections::HashSet;
use std::fmt::Write;

use html5ever::{LocalName, local_name, ns};
use js::context::NoGC;
use style::color::ColorSpace;
use style::properties::{ComputedValues, LonghandId, PropertyDeclarationId};
use style::values::generics::svg::SVGPaintKind;
use style::values::computed::{SVGPaint, TransformBox};
use stylo_atoms::Atom;

use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::characterdata::CharacterData;
use crate::dom::element::Element;
use crate::dom::iterators::ShadowIncluding;
use crate::dom::node::{Node, NodeTraits};
use crate::dom::text::Text;

/// Tope de anidamiento, para no agotar la pila con documentos hostiles.
const PROFUNDIDAD_MAXIMA: usize = 200;
/// Tope de elementos traídos de otros `<svg>` mediante `<use>`.
const REFERENCIAS_MAXIMAS: usize = 256;

/// Propiedades heredadas que siempre salen del estilo calculado: el motor ya
/// incorpora en él los atributos equivalentes.
const HEREDADAS: [(&str, LonghandId); 21] = [
    ("color", LonghandId::Color),
    ("fill", LonghandId::Fill),
    ("fill-opacity", LonghandId::FillOpacity),
    ("fill-rule", LonghandId::FillRule),
    ("stroke", LonghandId::Stroke),
    ("stroke-width", LonghandId::StrokeWidth),
    ("stroke-linecap", LonghandId::StrokeLinecap),
    ("stroke-linejoin", LonghandId::StrokeLinejoin),
    ("stroke-dasharray", LonghandId::StrokeDasharray),
    ("stroke-dashoffset", LonghandId::StrokeDashoffset),
    ("stroke-miterlimit", LonghandId::StrokeMiterlimit),
    ("stroke-opacity", LonghandId::StrokeOpacity),
    ("visibility", LonghandId::Visibility),
    ("clip-rule", LonghandId::ClipRule),
    ("text-anchor", LonghandId::TextAnchor),
    ("font-family", LonghandId::FontFamily),
    ("font-size", LonghandId::FontSize),
    ("font-weight", LonghandId::FontWeight),
    ("font-style", LonghandId::FontStyle),
    ("letter-spacing", LonghandId::LetterSpacing),
    ("word-spacing", LonghandId::WordSpacing),
];

type Valores = [String; HEREDADAS.len()];

fn color_css(color: style::color::AbsoluteColor) -> String {
    let color = color.to_color_space(ColorSpace::Srgb);
    let [r, g, b, alfa] = *color.raw_components();
    let canal = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    if alfa >= 1. {
        format!("rgb({},{},{})", canal(r), canal(g), canal(b))
    } else {
        format!(
            "rgba({},{},{},{})",
            canal(r),
            canal(g),
            canal(b),
            alfa.clamp(0., 1.)
        )
    }
}

/// `url("https://sitio/pagina#degradado")` → `url(#degradado)`.
fn url_local(texto: &str) -> Option<String> {
    let dentro = texto.trim().strip_prefix("url(")?;
    let dentro = dentro[..dentro.find(')')?].trim_matches(['"', '\'', ' ']);
    Some(format!("url(#{})", &dentro[dentro.find('#')? + 1..]))
}

fn texto_de(estilo: &ComputedValues, propiedad: LonghandId) -> String {
    estilo.computed_value_to_string(PropertyDeclarationId::Longhand(propiedad))
}

fn pintura(estilo: &ComputedValues, propiedad: LonghandId, valor: &SVGPaint) -> String {
    match &valor.kind {
        SVGPaintKind::Color(color) => color_css(estilo.resolve_color(color)),
        SVGPaintKind::PaintServer(_) => {
            url_local(&texto_de(estilo, propiedad)).unwrap_or_else(|| "none".to_owned())
        },
        _ => "none".to_owned(),
    }
}

fn calcular(estilo: &ComputedValues) -> Valores {
    let svg = estilo.get_inherited_svg();
    HEREDADAS.map(|(_, propiedad)| match propiedad {
        LonghandId::Color => color_css(estilo.get_inherited_text().color),
        LonghandId::Fill => pintura(estilo, propiedad, &svg.fill),
        LonghandId::Stroke => pintura(estilo, propiedad, &svg.stroke),
        LonghandId::LetterSpacing | LonghandId::WordSpacing => {
            let valor = texto_de(estilo, propiedad);
            if valor == "normal" { "0".to_owned() } else { valor }
        },
        _ => texto_de(estilo, propiedad),
    })
}

fn escapar(destino: &mut String, texto: &str) {
    for letra in texto.chars() {
        match letra {
            '&' => destino.push_str("&amp;"),
            '<' => destino.push_str("&lt;"),
            '>' => destino.push_str("&gt;"),
            '"' => destino.push_str("&quot;"),
            '\t' | '\n' | '\r' => destino.push(letra),
            letra if (letra as u32) < 0x20 || matches!(letra, '\u{FFFE}' | '\u{FFFF}') => {},
            _ => destino.push(letra),
        }
    }
}

fn nombre_valido(nombre: &str) -> bool {
    nombre
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_') &&
        nombre
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Elementos que no se dibujan por sí mismos: su `display` no cuenta.
fn es_definicion(nombre: &str) -> bool {
    matches!(
        nombre,
        "defs" |
            "symbol" |
            "linearGradient" |
            "radialGradient" |
            "pattern" |
            "clipPath" |
            "mask" |
            "marker" |
            "filter" |
            "style" |
            "stop"
    ) || nombre.starts_with("fe")
}

struct Serializador<'a> {
    no_gc: &'a NoGC,
    /// Centro del `viewBox`, para `transform-origin: center`.
    caja: (f32, f32, f32, f32),
    /// Lo que ocupa el dibujo en la página, si ya se sabe.
    medida: Option<(f32, f32)>,
    recortes: usize,
    salida: String,
    escritos: HashSet<String>,
    pedidos: Vec<String>,
}

impl Serializador<'_> {
    fn atributo(&mut self, nombre: &str, valor: &str) {
        self.salida.push(' ');
        self.salida.push_str(nombre);
        self.salida.push_str("=\"");
        escapar(&mut self.salida, valor);
        self.salida.push('"');

        // Apunta a qué otros elementos se hace referencia.
        let mut resto = valor;
        while let Some(i) = resto.find("url(") {
            resto = &resto[i + 4..];
            let id = resto.trim_start_matches(['"', '\'', ' ']);
            if let Some(id) = id.strip_prefix('#') {
                let fin = id.find([')', '"', '\'', ' ']).unwrap_or(id.len());
                self.pedidos.push(id[..fin].to_owned());
            }
        }
    }

    /// Lo que ocupa el propio elemento (`transform-box: fill-box`).
    fn caja_propia(elemento: &Element) -> Option<(f32, f32, f32, f32)> {
        let numero = |nombre: &str| {
            elemento
                .get_string_attribute(&LocalName::from(nombre))
                .str()
                .trim()
                .trim_end_matches("px")
                .parse::<f32>()
                .ok()
        };
        let o = |nombre: &str| numero(nombre).unwrap_or(0.);
        let nombre: &str = elemento.local_name();
        match nombre {
            "rect" | "image" | "use" => Some((o("x"), o("y"), numero("width")?, numero("height")?)),
            "circle" => {
                let r = numero("r")?;
                Some((o("cx") - r, o("cy") - r, r * 2., r * 2.))
            },
            "ellipse" => {
                let (rx, ry) = (numero("rx")?, numero("ry")?);
                Some((o("cx") - rx, o("cy") - ry, rx * 2., ry * 2.))
            },
            "line" => {
                let (x1, y1, x2, y2) = (o("x1"), o("y1"), o("x2"), o("y2"));
                Some((x1.min(x2), y1.min(y2), (x1 - x2).abs(), (y1 - y2).abs()))
            },
            "path" => {
                let trazo = elemento.get_string_attribute(&local_name!("d"));
                let trazo = kurbo::BezPath::from_svg(&trazo.str()).ok()?;
                let caja = kurbo::Shape::bounding_box(&trazo);
                Some((
                    caja.x0 as f32,
                    caja.y0 as f32,
                    caja.width() as f32,
                    caja.height() as f32,
                ))
            },
            _ => None,
        }
    }

    fn transformacion(&self, elemento: &Element, estilo: &ComputedValues) -> Option<String> {
        let caja = estilo.get_box();
        if caja.transform.0.is_empty() {
            return None;
        }
        let (m, _) = caja.transform.to_transform_3d_matrix(None).ok()?;
        let origen = &caja.transform_origin;
        let propia = match estilo.get_box().transform_box {
            TransformBox::ViewBox => None,
            _ => Self::caja_propia(elemento),
        };
        let (x, y, ancho, alto) = propia.unwrap_or(self.caja);
        let punto = |valor: &style::values::computed::LengthPercentage, inicio: f32, total: f32| {
            let base = style::values::computed::Length::new(total);
            let desplazamiento = valor.resolve(base).px();
            if propia.is_some() || valor.has_percentage() {
                inicio + desplazamiento
            } else {
                desplazamiento
            }
        };
        let (ox, oy) = (
            punto(&origen.horizontal, x, ancho),
            punto(&origen.vertical, y, alto),
        );
        let e = m.m41 + ox - (m.m11 * ox + m.m21 * oy);
        let f = m.m42 + oy - (m.m12 * ox + m.m22 * oy);
        let numeros = [m.m11, m.m12, m.m21, m.m22, e, f];
        if numeros.iter().any(|n| !n.is_finite()) {
            return None;
        }
        Some(format!(
            "matrix({} {} {} {} {} {})",
            numeros[0], numeros[1], numeros[2], numeros[3], numeros[4], numeros[5]
        ))
    }

    /// Escribe el recorte y devuelve su identificador.
    fn recorte_con_trazado(&mut self, valor: &str) -> Option<String> {
        let dentro = valor.trim().strip_prefix("path(")?;
        let regla = if dentro.trim_start().starts_with("evenodd") {
            "evenodd"
        } else {
            "nonzero"
        };
        let inicio = dentro.find('"')? + 1;
        let trazado = &dentro[inicio..inicio + dentro[inicio..].find('"')?];
        self.recortes += 1;
        let id = format!("rustnav-recorte-{}", self.recortes);
        let _ = write!(self.salida, "<clipPath id=\"{id}\"><path clip-rule=\"{regla}\" d=\"");
        escapar(&mut self.salida, trazado);
        self.salida.push_str("\"/></clipPath>");
        Some(id)
    }

    /// `padre` son los valores heredados ya escritos. `None` en la raíz.
    fn elemento(&mut self, elemento: &Element, padre: Option<&Valores>, nivel: usize) {
        let es_raiz = nivel == 0;
        let nombre: &str = elemento.local_name();
        if elemento.namespace() != &ns!(svg) ||
            !nombre_valido(nombre) ||
            nivel > PROFUNDIDAD_MAXIMA ||
            matches!(
                nombre,
                "script" | "foreignObject" | "title" | "desc" | "metadata"
            )
        {
            return;
        }

        let estilo = elemento.style_without_reflow();
        let estilo = estilo.as_deref();
        let valores = estilo.map(calcular);

        // `clip-path: path("…")` en CSS se escribe como un recorte normal del dibujo.
        let recorte = estilo
            .filter(|_| !es_raiz && !es_definicion(nombre))
            .and_then(|estilo| self.recorte_con_trazado(&texto_de(estilo, LonghandId::ClipPath)));

        self.salida.push('<');
        self.salida.push_str(nombre);
        if es_raiz {
            self.salida.push_str(
                " xmlns=\"http://www.w3.org/2000/svg\" \
                 xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
            );
        }

        // Lo que se toma del estilo no se copia del atributo.
        let mut puestos: HashSet<String> = HashSet::new();
        if let (Some(estilo), Some(valores)) = (estilo, &valores) {
            for (i, (propiedad, _)) in HEREDADAS.iter().enumerate() {
                let cambia = match padre {
                    Some(padre) => padre[i] != valores[i],
                    None => true,
                };
                if cambia {
                    self.atributo(propiedad, &valores[i]);
                }
                puestos.insert((*propiedad).to_owned());
            }
            puestos.insert("opacity".to_owned());
            puestos.insert("display".to_owned());
            puestos.insert("style".to_owned());
            if es_raiz {
                // Estos los aplica la caja de la página que contiene el dibujo.
                for propiedad in ["transform", "filter", "mask", "clip-path", "x", "y"] {
                    puestos.insert(propiedad.to_owned());
                }
                // Sin `viewBox`, una unidad del dibujo es un píxel de la página.
                if !elemento.has_attribute(&local_name!("viewBox")) &&
                    let Some((ancho, alto)) = self.medida
                {
                    self.atributo("width", &ancho.to_string());
                    self.atributo("height", &alto.to_string());
                    puestos.insert("width".to_owned());
                    puestos.insert("height".to_owned());
                } else if !elemento.has_attribute(&local_name!("viewBox")) {
                    for (propiedad, id) in [
                        ("width", LonghandId::Width),
                        ("height", LonghandId::Height),
                    ] {
                        let medida = texto_de(estilo, id);
                        if medida.ends_with("px") && medida != "0px" {
                            self.atributo(propiedad, &medida);
                            puestos.insert(propiedad.to_owned());
                        }
                    }
                }
            } else {
                let opacidad = estilo.get_effects().opacity;
                if opacidad < 1. {
                    self.atributo("opacity", &opacidad.to_string());
                }
                if estilo.get_box().display.is_none() && !es_definicion(nombre) {
                    self.atributo("display", "none");
                }
                if let Some(recorte) = &recorte {
                    self.salida.push_str(&format!(" clip-path=\"url(#{recorte})\""));
                    puestos.insert("clip-path".to_owned());
                }
                // Lo que se ha puesto con CSS en vez de con atributos.
                for (propiedad, id) in [
                    ("clip-path", LonghandId::ClipPath),
                    ("mask", LonghandId::MaskImage),
                ] {
                    if let Some(referencia) = texto_de(estilo, id)
                        .starts_with("url(")
                        .then(|| url_local(&texto_de(estilo, id)))
                        .flatten()
                    {
                        self.atributo(propiedad, &referencia);
                        puestos.insert(propiedad.to_owned());
                    }
                }
                let filtro = texto_de(estilo, LonghandId::Filter);
                if filtro != "none" && !filtro.contains("url(") {
                    self.atributo("filter", &filtro);
                    puestos.insert("filter".to_owned());
                }
                let mezcla = texto_de(estilo, LonghandId::MixBlendMode);
                if mezcla != "normal" {
                    self.atributo("style", &format!("mix-blend-mode:{mezcla}"));
                }
                if nombre == "mask" && texto_de(estilo, LonghandId::MaskType) == "alpha" {
                    self.atributo("mask-type", "alpha");
                    puestos.insert("mask-type".to_owned());
                }
                if matches!(nombre, "text" | "tspan") {
                    let linea = texto_de(estilo, LonghandId::DominantBaseline);
                    if linea != "auto" {
                        self.atributo("dominant-baseline", &linea);
                        puestos.insert("dominant-baseline".to_owned());
                    }
                }
                if let Some(matriz) = self.transformacion(elemento, estilo) {
                    self.atributo("transform", &matriz);
                    puestos.insert("transform".to_owned());
                }
            }
            if nombre == "stop" {
                let color = color_css(estilo.resolve_color(&estilo.get_svg().stop_color));
                self.atributo("stop-color", &color);
                self.atributo("stop-opacity", &texto_de(estilo, LonghandId::StopOpacity));
                puestos.insert("stop-color".to_owned());
                puestos.insert("stop-opacity".to_owned());
            }
        }

        let atributos: Vec<(String, String)> = elemento
            .attrs()
            .borrow()
            .iter()
            .map(|atributo| {
                (
                    atributo.name().to_string(),
                    String::from(&**atributo.value()),
                )
            })
            .collect();
        for (atributo, valor) in atributos {
            let atributo = match atributo.as_str() {
                "xlink:href" => "href",
                "xml:space" => {
                    if puestos.insert("xml:space".to_owned()) {
                        self.atributo("xml:space", &valor);
                    }
                    continue;
                },
                otro => otro,
            };
            if !nombre_valido(atributo) ||
                atributo == "xmlns" ||
                atributo.starts_with("on") ||
                atributo.starts_with("data-") ||
                atributo.starts_with("aria-") ||
                !puestos.insert(atributo.to_owned())
            {
                continue;
            }
            if atributo == "href" {
                let destino = valor.trim();
                if let Some(id) = destino.strip_prefix('#') {
                    self.pedidos.push(id.to_owned());
                }
                self.atributo("xlink:href", destino);
                continue;
            }
            if atributo == "id" {
                self.escritos.insert(valor.clone());
            }
            self.atributo(atributo, &valor);
        }
        self.salida.push('>');

        let heredado = valores.as_ref().or(padre);
        for hijo in elemento.upcast::<Node>().children_unrooted(self.no_gc) {
            if let Some(hijo) = hijo.downcast::<Element>() {
                // Sin valores del padre (solo pasa si la raíz no tiene estilo)
                // se conservan los atributos tal cual.
                self.elemento(hijo, heredado, nivel + 1);
            } else if hijo.is::<Text>() &&
                let Some(texto) = hijo.downcast::<CharacterData>()
            {
                escapar(&mut self.salida, &texto.data());
            }
        }
        if es_raiz {
            self.referencias(elemento);
        }
        let _ = write!(self.salida, "</{nombre}>");
    }

    /// Añade los símbolos y degradados que están en otro `<svg>` de la página.
    fn referencias(&mut self, raiz: &Element) {
        let nodo = raiz.upcast::<Node>();
        let mut traidos = 0;
        while let Some(id) = self.pedidos.pop() {
            if id.is_empty() || traidos >= REFERENCIAS_MAXIMAS || self.escritos.contains(&id) {
                continue;
            }
            self.escritos.insert(id.clone());
            traidos += 1;
            let Some(referido) = self.buscar(nodo, &id) else {
                continue;
            };
            // Lo que heredaba en su sitio original no debe viajar con él.
            let padre = referido
                .upcast::<Node>()
                .inclusive_ancestors_unrooted(self.no_gc, ShadowIncluding::No)
                .nth(1)
                .and_then(|padre| {
                    padre
                        .downcast::<Element>()
                        .and_then(|padre| padre.style_without_reflow())
                });
            let padre = padre
                .as_deref()
                .map(calcular)
                .unwrap_or_else(|| HEREDADAS.map(|_| String::new()));
            self.salida.push_str("<defs>");
            self.elemento(&referido, Some(&padre), 1);
            self.salida.push_str("</defs>");
        }
    }

    fn buscar(&self, nodo: &Node, id: &str) -> Option<DomRoot<Element>> {
        let id = Atom::from(id);
        let encontrado = nodo.containing_shadow_root().and_then(|sombra| {
            sombra
                .upcast::<Node>()
                .traverse_preorder(ShadowIncluding::No)
                .filter_map(DomRoot::downcast::<Element>)
                .find(|elemento| elemento.get_id().as_ref() == Some(&id))
        });
        encontrado
            .or_else(|| nodo.owner_document().get_element_by_id(self.no_gc, &id))
            .filter(|elemento| elemento.namespace() == &ns!(svg))
    }
}

/// `caja` es el `viewBox` (x, y, ancho, alto), si lo hay.
pub(crate) fn serializar(
    no_gc: &NoGC,
    raiz: &Element,
    caja: Option<(f32, f32, f32, f32)>,
    medida: Option<(f32, f32)>,
) -> String {
    let mut serializador = Serializador {
        no_gc,
        caja: caja.unwrap_or_default(),
        medida,
        recortes: 0,
        salida: String::with_capacity(1024),
        escritos: HashSet::new(),
        pedidos: Vec::new(),
    };
    serializador.elemento(raiz, None, 0);
    serializador.salida
}
