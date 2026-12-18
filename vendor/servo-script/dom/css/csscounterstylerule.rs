/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: las reglas `@counter-style`, y cualquier otra que aún no tenga su propia
//! clase, para que una página pueda recorrer sus hojas de estilo sin que falle.

use std::cell::RefCell;

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::reflect_dom_object;
use style::shared_lock::ToCssWithGuard;
use style::stylesheets::{CssRule as StyleCssRule, CssRuleType};
use style_traits::CssStringWriter;

use super::cssrule::{CSSRule, SpecificCSSRule};
use super::cssstylesheet::CSSStyleSheet;
use crate::dom::bindings::codegen::Bindings::CSSCounterStyleRuleBinding::CSSCounterStyleRuleMethods;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::cssgroupingrule::CSSGroupingRule;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct CSSCounterStyleRule {
    css_rule: CSSRule,
    #[ignore_malloc_size_of = "Stylo"]
    #[no_trace]
    rule: RefCell<StyleCssRule>,
}

impl CSSCounterStyleRule {
    pub(crate) fn new(
        cx: &mut JSContext,
        window: &Window,
        parent_rule: Option<&CSSGroupingRule>,
        parent_stylesheet: &CSSStyleSheet,
        rule: StyleCssRule,
    ) -> DomRoot<CSSCounterStyleRule> {
        reflect_dom_object(
            cx,
            Box::new(CSSCounterStyleRule {
                css_rule: CSSRule::new_inherited(parent_rule, parent_stylesheet),
                rule: RefCell::new(rule),
            }),
            window,
        )
    }

    pub(crate) fn update_rule(&self, rule: StyleCssRule) {
        *self.rule.borrow_mut() = rule;
    }
}

impl SpecificCSSRule for CSSCounterStyleRule {
    fn ty(&self) -> CssRuleType {
        self.rule.borrow().rule_type()
    }

    fn get_css(&self) -> DOMString {
        let guard = self.css_rule.shared_lock().read();
        let mut text = CssStringWriter::new();
        let _ = self.rule.borrow().to_css(&guard, &mut text);
        text.into()
    }
}

impl CSSCounterStyleRuleMethods<crate::DomTypeHolder> for CSSCounterStyleRule {
    /// <https://drafts.csswg.org/css-counter-styles-3/#dom-csscounterstylerule-name>
    fn Name(&self) -> DOMString {
        let guard = self.css_rule.shared_lock().read();
        match &*self.rule.borrow() {
            StyleCssRule::CounterStyle(rule) => {
                rule.read_with(&guard).name().0.to_string().into()
            },
            _ => DOMString::new(),
        }
    }
}
