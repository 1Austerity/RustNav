/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::Cell;
use std::rc::Rc;

use atomic_refcell::AtomicRefCell;
use base64::Engine as _;
use cssparser::Parser;
use dom_struct::dom_struct;
use html5ever::{LocalName, Prefix, local_name, ns};
use js::context::{JSContext, NoGC};
use js::rust::HandleObject;
use layout_api::{BoxAreaType, SVGElementData};
use servo_url::ServoUrl;
use style::attr::{AttrValue, parse_double};
use style::parser::ParserContext;
use style::str::char_is_whitespace;
use style::stylesheets::Origin;
use style::values::specified::LengthPercentage;
use style_traits::ParsingMode;
use uuid::Uuid;

use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{DomRoot, LayoutDom};
use crate::dom::bindings::str::DOMString;
use crate::dom::console::Console;
use crate::dom::document::Document;
use crate::dom::element::attributes::storage::AttrRef;
use crate::dom::element::{AttributeMutation, Element};
use crate::dom::iterators::ShadowIncluding;
use crate::dom::node::virtualmethods::VirtualMethods;
use crate::dom::node::{
    ChildrenMutation, Node, NodeDamage, NodeTraits, UnbindContext,
};
use crate::dom::svg::svggraphicselement::SVGGraphicsElement;

#[dom_struct]
pub(crate) struct SVGSVGElement {
    svggraphicselement: SVGGraphicsElement,
    #[no_trace]
    uuid: Uuid,
    viewbox_ratio: Cell<Option<f32>>,
    /// Cambio local de Oxido: ya está anotado para volver a prepararse.
    pendiente: Cell<bool>,
    /// Cambio local de Oxido: lo que ocupa en la página, para los que no tienen `viewBox`.
    medida: Cell<Option<(f32, f32)>>,
    /// Cambio local de Oxido: tiene texto, así que depende de las fuentes de la página.
    con_texto: Cell<bool>,
    /// Cambio local de Oxido: cuenta las veces que han cambiado las fuentes.
    version: Cell<u32>,
    // The XML source of subtree rooted at this SVG element, serialized into
    // a base64 encoded `data:` url. This is cached to avoid recomputation
    // on each layout and must be invalidated when the subtree changes.
    #[no_trace]
    cached_serialized_data_url: AtomicRefCell<Option<Result<ServoUrl, ()>>>,
}

impl SVGSVGElement {
    fn new_inherited(
        local_name: LocalName,
        prefix: Option<Prefix>,
        document: &Document,
    ) -> SVGSVGElement {
        SVGSVGElement {
            svggraphicselement: SVGGraphicsElement::new_inherited(local_name, prefix, document),
            uuid: Uuid::new_v4(),
            viewbox_ratio: Default::default(),
            pendiente: Default::default(),
            medida: Default::default(),
            con_texto: Default::default(),
            version: Default::default(),
            cached_serialized_data_url: Default::default(),
        }
    }

    #[cfg_attr(crown, allow(crown::unrooted_must_root))]
    pub(crate) fn new(
        cx: &mut js::context::JSContext,
        local_name: LocalName,
        prefix: Option<Prefix>,
        document: &Document,
        proto: Option<HandleObject>,
    ) -> DomRoot<SVGSVGElement> {
        Node::reflect_weak_referenceable_node_with_proto(
            cx,
            Rc::new(SVGSVGElement::new_inherited(local_name, prefix, document)),
            document,
            proto,
        )
    }

    /// Cambio local de Oxido: usa `serializador.rs` (ver allí por qué) y devuelve si el
    /// dibujo ha cambiado. El identificador al final de la dirección evita que dos
    /// `<svg>` iguales compartan imagen: al cambiar uno, el otro desaparecía.
    pub(crate) fn serialize_and_cache_subtree(&self, cx: &mut JSContext) -> bool {
        self.pendiente.set(false);
        let elemento = self.upcast::<Element>();
        let vista = elemento.get_string_attribute(&local_name!("viewBox"));
        let numeros: Vec<f32> = vista
            .str()
            .split(|c| char_is_whitespace(c) || c == ',')
            .filter_map(|parte| parte.parse().ok())
            .collect();
        let caja = match numeros[..] {
            [x, y, ancho, alto] => Some((x, y, ancho, alto)),
            _ => None,
        };
        let xml =
            super::serializador::serializar(cx.no_gc(), elemento, caja, self.medida.get());
        self.con_texto.set(xml.contains("<text"));
        let codificado = base64::engine::general_purpose::STANDARD.encode(xml);
        let direccion = format!(
            "data:image/svg+xml;base64,{codificado}#svg-{}-{}",
            self.uuid.as_simple(),
            self.version.get()
        );
        let nueva = ServoUrl::parse(&direccion).map_err(|error| {
            error!("Unable to parse serialized SVG data url: {error}");
        });
        let anterior = self.cached_serialized_data_url.borrow().clone();
        if anterior.as_ref() == Some(&nueva) {
            return false;
        }
        if let Some(Ok(url)) = &anterior {
            self.olvidar_imagen(url);
        }
        *self.cached_serialized_data_url.borrow_mut() = Some(nueva);
        true
    }

    /// Apunta lo que ocupa en la página tras maquetar.
    pub(crate) fn anotar_medida(&self) {
        let elemento = self.upcast::<Element>();
        if elemento.has_attribute(&local_name!("viewBox")) {
            return;
        }
        let caja = self.owner_window().box_area_query_without_reflow(
            self.upcast::<Node>(),
            BoxAreaType::Content,
            true,
        );
        if let Some(caja) = caja &&
            !caja.is_empty()
        {
            self.medida
                .set(Some((caja.width().to_f32_px(), caja.height().to_f32_px())));
        }
    }

    /// Ha llegado una fuente: los dibujos con texto hay que rehacerlos.
    pub(crate) fn fuentes_cambiadas(no_gc: &NoGC, documento: &Document) {
        for nodo in documento
            .upcast::<Node>()
            .traverse_preorder(ShadowIncluding::Yes)
        {
            if let Some(svg) = nodo.downcast::<SVGSVGElement>() &&
                svg.con_texto.get()
            {
                svg.version.set(svg.version.get().wrapping_add(1));
                svg.contenido_cambiado(no_gc);
            }
        }
    }

    fn olvidar_imagen(&self, url: &ServoUrl) {
        let ventana = self.owner_window();
        ventana.layout_mut().remove_cached_image(url);
        ventana
            .image_cache()
            .evict_completed_image(url, ventana.origin().immutable(), &None);
    }

    /// Algo de dentro ha cambiado: se vuelve a preparar antes de la próxima maquetación.
    /// Mientras tanto se sigue viendo el dibujo anterior.
    pub(crate) fn contenido_cambiado(&self, no_gc: &NoGC) {
        if self.cached_serialized_data_url.borrow().is_none() || self.pendiente.replace(true) {
            return;
        }
        self.owner_window().anotar_svg_pendiente(self.upcast());
        self.upcast::<Node>().dirty(no_gc, NodeDamage::Other);
    }

    /// El `<svg>` más externo que contiene a `nodo`.
    pub(crate) fn exterior(no_gc: &NoGC, nodo: &Node) -> Option<DomRoot<SVGSVGElement>> {
        let mut encontrado = None;
        for antecesor in nodo.inclusive_ancestors_unrooted(no_gc, ShadowIncluding::No) {
            let Some(elemento) = antecesor.downcast::<Element>() else {
                break;
            };
            if elemento.namespace() != &ns!(svg) {
                break;
            }
            if let Some(svg) = antecesor.downcast::<SVGSVGElement>() {
                encontrado = Some(DomRoot::from_ref(svg));
            }
        }
        encontrado
    }

    /// <https://www.w3.org/TR/SVG11/coords.html#ViewBoxAttribute>
    pub fn ratio_from_view_box(&self, view_box: Option<&DOMString>) -> Option<f32> {
        let view_box = view_box?;

        let view_box_str = view_box.str();
        let mut iter = view_box_str
            .split(|c| char_is_whitespace(c) || c == ',')
            .filter(|part| !part.is_empty());
        let _min_x = iter.next().and_then(|string| parse_double(string).ok())?;
        let _min_y = iter.next().and_then(|string| parse_double(string).ok())?;

        let width = iter.next().and_then(|string| parse_double(string).ok())?;
        if width == 0f64 {
            return None;
        }
        let height = iter.next().and_then(|string| parse_double(string).ok())?;
        if height == 0f64 {
            return None;
        }
        if width < 0f64 || height < 0f64 {
            Console::error_to_console(
                &self.global(),
                "ViewBox does not have valid dimension".into(),
            );
            return None;
        }

        if iter.next().is_none() {
            Some(width as f32 / height as f32)
        } else {
            None
        }
    }
}

/// Ancho entre alto de un `viewBox` válido.
fn proporcion_de_vista(texto: &str) -> Option<f32> {
    let mut numeros = texto
        .split(|c| char_is_whitespace(c) || c == ',')
        .filter(|parte| !parte.is_empty())
        .map(|parte| parse_double(parte).ok());
    let (_, _) = (numeros.next()??, numeros.next()??);
    let (ancho, alto) = (numeros.next()??, numeros.next()??);
    (numeros.next().is_none() && ancho > 0. && alto > 0.).then_some((ancho / alto) as f32)
}

impl<'dom> LayoutDom<'dom, SVGSVGElement> {
    pub(crate) fn data(self) -> SVGElementData<'dom> {
        let svg_id = self.unsafe_get().uuid;
        let element = self.upcast::<Element>();
        let width = element.get_attr_for_layout(&ns!(), &local_name!("width"));
        let height = element.get_attr_for_layout(&ns!(), &local_name!("height"));
        // Cambio local de Oxido: al copiar el elemento (plantillas, `cloneNode`) se copia el
        // atributo pero no la proporción ya calculada, y el dibujo salía a 300×150.
        let view_box_ratio = self.unsafe_get().viewbox_ratio.get().or_else(|| {
            element
                .get_attr_val_for_layout(&ns!(), &local_name!("viewBox"))
                .and_then(proporcion_de_vista)
        });
        SVGElementData {
            source: self
                .unsafe_get()
                .cached_serialized_data_url
                .borrow()
                .clone(),
            width,
            height,
            view_box_ratio,
            svg_id,
        }
    }
}

impl VirtualMethods for SVGSVGElement {
    fn super_type(&self) -> Option<&dyn VirtualMethods> {
        Some(self.upcast::<SVGGraphicsElement>() as &dyn VirtualMethods)
    }

    fn attribute_mutated(
        &self,
        cx: &mut js::context::JSContext,
        attr: AttrRef<'_>,
        mutation: AttributeMutation,
    ) {
        self.super_type()
            .unwrap()
            .attribute_mutated(cx, attr, mutation);

        self.upcast::<Node>().dirty(cx.no_gc(), NodeDamage::Other);
    }

    fn attribute_affects_presentational_hints(&self, attr: AttrRef<'_>) -> bool {
        match attr.local_name() {
            &local_name!("width") | &local_name!("height") => true,
            _ => self
                .super_type()
                .unwrap()
                .attribute_affects_presentational_hints(attr),
        }
    }

    fn parse_plain_attribute(&self, name: &LocalName, value: DOMString) -> AttrValue {
        match *name {
            local_name!("width") | local_name!("height") => {
                let value = &value.str();
                let parser = &mut Parser::new(value);
                let doc = self.owner_document();
                let url = doc.url().into_url().into();
                let context = ParserContext::new(
                    Origin::Author,
                    &url,
                    None,
                    ParsingMode::ALLOW_UNITLESS_LENGTH,
                    doc.quirks_mode(),
                    /* namespaces = */ Default::default(),
                    None,
                    None,
                    /* attr_taint = */ Default::default(),
                );
                let val = LengthPercentage::parse_quirky(
                    &context,
                    parser,
                    style::values::specified::AllowQuirks::Always,
                );
                AttrValue::LengthPercentage(value.to_string(), val.ok())
            },

            local_name!("viewBox") => {
                let viewbox_ratio = self.ratio_from_view_box(Some(&value));
                self.viewbox_ratio.set(viewbox_ratio);
                self.super_type()
                    .unwrap()
                    .parse_plain_attribute(name, value)
            },
            _ => self
                .super_type()
                .unwrap()
                .parse_plain_attribute(name, value),
        }
    }

    fn children_changed(&self, cx: &mut JSContext, mutation: &ChildrenMutation) {
        if let Some(super_type) = self.super_type() {
            super_type.children_changed(cx, mutation);
        }
    }

    fn unbind_from_tree(&self, cx: &mut js::context::JSContext, context: &UnbindContext<'_>) {
        if let Some(s) = self.super_type() {
            s.unbind_from_tree(cx, context);
        }

        self.owner_window()
            .image_cache()
            .evict_rasterized_image(&self.uuid);
        if let Some(Ok(url)) = self.cached_serialized_data_url.borrow_mut().take() {
            self.olvidar_imagen(&url);
        }
    }
}
