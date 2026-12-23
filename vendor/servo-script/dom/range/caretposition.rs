/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: la posición del texto que hay en un punto de la página.
//! <https://drafts.csswg.org/cssom-view/#caretposition>

use app_units::Au;
use dom_struct::dom_struct;
use euclid::Point2D;
use js::context::JSContext;
use layout_api::HitTestFlags;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use servo_base::text::{AssumeUnder4GB, RangeAny, Utf16CodeUnits};

use crate::dom::bindings::codegen::Bindings::CaretPositionBinding::{
    CaretPositionFromPointOptions, CaretPositionMethods,
};
use crate::dom::bindings::codegen::Bindings::HTMLInputElementBinding::HTMLInputElementMethods;
use crate::dom::bindings::codegen::Bindings::HTMLTextAreaElementBinding::HTMLTextAreaElementMethods;
use crate::dom::bindings::codegen::Bindings::NodeBinding::NodeMethods;
use crate::dom::bindings::codegen::Bindings::ShadowRootBinding::ShadowRootMethods;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::{Dom, DomRoot, MutNullableDom};
use crate::dom::characterdata::CharacterData;
use crate::dom::document::Document;
use crate::dom::domrect::DOMRect;
use crate::dom::element::Element;
use crate::dom::html::form_controls::htmlinputelement::HTMLInputElement;
use crate::dom::html::form_controls::htmltextareaelement::HTMLTextAreaElement;
use crate::dom::node::{Node, NodeTraits};
use crate::dom::text::Text;

#[dom_struct]
pub(crate) struct CaretPosition {
    reflector_: Reflector,
    offset_node: Dom<Node>,
    offset: u32,
    /// El texto en el que está la posición. En un control de formulario no es `offset_node`, sino
    /// el texto que pinta por dentro.
    text: MutNullableDom<Text>,
}

impl CaretPosition {
    fn new(
        cx: &mut JSContext,
        document: &Document,
        offset_node: &Node,
        offset: u32,
        text: Option<&Text>,
    ) -> DomRoot<Self> {
        reflect_dom_object(
            cx,
            Box::new(Self {
                reflector_: Reflector::new(),
                offset_node: Dom::from_ref(offset_node),
                offset,
                text: MutNullableDom::new(text),
            }),
            document.window(),
        )
    }

    /// <https://drafts.csswg.org/cssom-view/#dom-document-caretpositionfrompoint>
    pub(crate) fn from_point(
        cx: &mut JSContext,
        document: &Document,
        x: f64,
        y: f64,
        options: &CaretPositionFromPointOptions,
    ) -> Option<DomRoot<Self>> {
        // > If there is no viewport associated with the document, return null.
        // > If either argument is negative, x is greater than the viewport width excluding the size
        // > of a rendered scroll bar (if any), y is greater than the viewport height excluding the
        // > size of a rendered scroll bar (if any) return null.
        let window = document.window();
        let viewport = window.viewport_details().size;
        let point = Point2D::new(x as f32, y as f32);
        if !document.has_browsing_context() ||
            point.x < 0. ||
            point.y < 0. ||
            point.x > viewport.width ||
            point.y > viewport.height
        {
            return None;
        }

        let hit_test_result =
            window.hit_test_from_point_in_viewport(cx, HitTestFlags::IncludeDomPosition, point)?;

        // > If at the coordinates x,y in the viewport a text insertion point indicator would have
        // > been inserted in a text entry widget which is also a replaced element: offset node is
        // > the text entry widget and offset the amount of 16-bit units to the left of it.
        let host = |node: &Node| node.containing_shadow_root().map(|root| root.Host());
        let mut widget = hit_test_result.node.clone();
        while let Some(host) = host(&widget) {
            let is_text_control =
                host.is::<HTMLInputElement>() || host.is::<HTMLTextAreaElement>();
            widget = DomRoot::upcast(host);
            if is_text_control {
                break;
            }
        }
        let mut position = if widget.is::<HTMLInputElement>() || widget.is::<HTMLTextAreaElement>()
        {
            let point = point.map(Au::from_f32_px);
            let text = window
                .text_index_query_on_node_for_event(cx, &widget, point)
                .and_then(|(node, offset)| Some((DomRoot::downcast::<Text>(node)?, offset)));
            match text {
                Some((text, offset)) => {
                    let offset = offset
                        .to_utf16_code_units_in(
                            AssumeUnder4GB,
                            &text.upcast::<CharacterData>().data(),
                        )
                        .0;
                    (widget, offset, Some(text))
                },
                None => {
                    // Por debajo del texto, la posición es la del final.
                    let value = match widget.downcast::<HTMLInputElement>() {
                        Some(input) => input.Value(),
                        None => widget
                            .downcast::<HTMLTextAreaElement>()
                            .map(|text_area| text_area.Value())
                            .unwrap_or_default(),
                    };
                    let length = Utf16CodeUnits::length_of(AssumeUnder4GB, &value.str()).0;
                    (widget, length, None)
                },
            }
        } else if let Some(position) = hit_test_result.dom_position_for_selection {
            let text = DomRoot::downcast::<Text>(position.container.clone());
            (position.container, position.offset, text)
        } else if hit_test_result.node.children_count() == 0 &&
            let Some(parent) = hit_test_result.node.GetParentNode()
        {
            // Una imagen, por ejemplo: la posición es la de delante.
            (parent, hit_test_result.node.index(), None)
        } else {
            (hit_test_result.node, 0, None)
        };

        // > While startNode is a node, startNode's root is a shadow root, and startNode's root is
        // > not a shadow-including inclusive ancestor of any of options's shadowRoots: set
        // > startOffset to index of startNode's root's host, and startNode to its parent.
        while let Some(root) = position.0.containing_shadow_root() {
            let is_visible = options.shadowRoots.iter().any(|shadow_root| {
                root.upcast::<Node>()
                    .is_shadow_including_inclusive_ancestor_of(shadow_root.upcast())
            });
            if is_visible {
                break;
            }
            let host = DomRoot::upcast::<Node>(root.Host());
            let index = host.index();
            position = (host.GetParentNode()?, index, None);
        }

        let (offset_node, offset, text) = position;
        Some(Self::new(cx, document, &offset_node, offset, text.as_deref()))
    }
}

impl CaretPositionMethods<crate::DomTypeHolder> for CaretPosition {
    /// <https://drafts.csswg.org/cssom-view/#dom-caretposition-offsetnode>
    fn OffsetNode(&self) -> DomRoot<Node> {
        self.offset_node.as_rooted()
    }

    /// <https://drafts.csswg.org/cssom-view/#dom-caretposition-offset>
    fn Offset(&self) -> u32 {
        self.offset
    }

    /// <https://drafts.csswg.org/cssom-view/#dom-caretposition-getclientrect>
    fn GetClientRect(&self, cx: &mut JSContext) -> Option<DomRoot<DOMRect>> {
        let window = self.offset_node.owner_window();
        let rect = match self.text.get() {
            Some(text) => {
                let offset = Utf16CodeUnits(self.offset)
                    .to_utf32_code_units_in(&text.upcast::<CharacterData>().data());
                let range = RangeAny::new(Some(offset), Some(offset));
                window
                    .text_areas_query(cx, text.upcast(), range)
                    .into_iter()
                    .next()?
            },
            None => {
                let node = self
                    .offset_node
                    .children()
                    .nth(self.offset as usize)
                    .filter(|node| node.is::<Element>())
                    .unwrap_or_else(|| self.offset_node.as_rooted());
                let mut rect = node.border_boxes(cx).into_iter().next()?;
                rect.size.width = Au(0);
                rect
            },
        };
        Some(DOMRect::new(
            cx,
            window.upcast(),
            rect.origin.x.to_f64_px(),
            rect.origin.y.to_f64_px(),
            rect.size.width.to_f64_px(),
            rect.size.height.to_f64_px(),
        ))
    }
}
