/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::RefCell;

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::reflect_dom_object;
use servo_arc::Arc;
use style::shared_lock::{Locked, SharedRwLockReadGuard, ToCssWithGuard};
use style::stylesheets::import_rule::ImportLayer;
use style::stylesheets::{CssRuleType, ImportRule};
use style_traits::ToCss;

use super::cssrule::{CSSRule, SpecificCSSRule};
use super::cssstylesheet::CSSStyleSheet;
use crate::dom::bindings::codegen::Bindings::CSSImportRuleBinding::CSSImportRuleMethods;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{DomRoot, MutNullableDom};
use crate::dom::bindings::str::DOMString;
use crate::dom::cssgroupingrule::CSSGroupingRule;
use crate::dom::medialist::MediaList;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct CSSImportRule {
    css_rule: CSSRule,
    #[ignore_malloc_size_of = "Stylo"]
    #[no_trace]
    import_rule: RefCell<Arc<Locked<ImportRule>>>,
    /// Cambio local de Oxido: lo que devuelve `styleSheet`.
    style_sheet: MutNullableDom<CSSStyleSheet>,
    /// Cambio local de Oxido: lo que devuelve `media` mientras la hoja no ha llegado.
    media_list: MutNullableDom<MediaList>,
}

impl CSSImportRule {
    fn new_inherited(
        parent_rule: Option<&CSSGroupingRule>,
        parent_stylesheet: &CSSStyleSheet,
        import_rule: Arc<Locked<ImportRule>>,
    ) -> Self {
        CSSImportRule {
            css_rule: CSSRule::new_inherited(parent_rule, parent_stylesheet),
            import_rule: RefCell::new(import_rule),
            style_sheet: Default::default(),
            media_list: Default::default(),
        }
    }

    pub(crate) fn new(
        cx: &mut JSContext,
        window: &Window,
        parent_rule: Option<&CSSGroupingRule>,
        parent_stylesheet: &CSSStyleSheet,
        import_rule: Arc<Locked<ImportRule>>,
    ) -> DomRoot<Self> {
        reflect_dom_object(
            cx,
            Box::new(Self::new_inherited(
                parent_rule,
                parent_stylesheet,
                import_rule,
            )),
            window,
        )
    }

    pub(crate) fn update_rule(
        &self,
        import_rule: Arc<Locked<ImportRule>>,
        guard: &SharedRwLockReadGuard,
    ) {
        // Cambio local de Oxido.
        let rule = import_rule.read_with(guard);
        if let Some(sheet) = self.style_sheet.get() &&
            let Some(new_sheet) = rule.stylesheet.as_sheet()
        {
            sheet.update_style_stylesheet(new_sheet, guard);
        }
        if let Some(media_list) = self.media_list.get() {
            media_list.update_media_list(rule.media.clone());
        }
        *self.import_rule.borrow_mut() = import_rule.clone();
    }

    /// Cambio local de Oxido.
    pub(crate) fn as_css_rule(&self) -> &CSSRule {
        &self.css_rule
    }
}

impl SpecificCSSRule for CSSImportRule {
    fn ty(&self) -> CssRuleType {
        CssRuleType::Import
    }

    fn get_css(&self) -> DOMString {
        let guard = self.css_rule.shared_lock().read();
        self.import_rule
            .borrow()
            .read_with(&guard)
            .to_css_string(&guard)
            .into()
    }
}

impl CSSImportRuleMethods<crate::DomTypeHolder> for CSSImportRule {
    /// <https://drafts.csswg.org/cssom/#dom-cssimportrule-href>
    fn Href(&self) -> DOMString {
        let guard = self.css_rule.shared_lock().read();
        let import_rule = self.import_rule.borrow();
        import_rule.read_with(&guard).url.as_specified_str().into()
    }

    /// <https://drafts.csswg.org/cssom/#dom-cssimportrule-media>
    fn Media(&self, cx: &mut JSContext) -> DomRoot<MediaList> {
        self.media_list.or_init(|| {
            let guard = self.css_rule.shared_lock().read();
            let media = self.import_rule.borrow().read_with(&guard).media.clone();
            MediaList::new(
                cx,
                self.global().as_window(),
                self.css_rule.parent_stylesheet(),
                media,
            )
        })
    }

    /// <https://drafts.csswg.org/cssom/#dom-cssimportrule-stylesheet>
    fn GetStyleSheet(&self, cx: &mut JSContext) -> Option<DomRoot<CSSStyleSheet>> {
        if let Some(sheet) = self.style_sheet.get() {
            return Some(sheet);
        }
        let (stylesheet, href, origin_clean) = {
            let guard = self.css_rule.shared_lock().read();
            let import_rule = self.import_rule.borrow();
            let import_rule = import_rule.read_with(&guard);
            (
                import_rule.stylesheet.as_sheet()?.clone(),
                import_rule.url.url().map(|url| url.as_str().into()),
                import_rule.origin_clean,
            )
        };
        let sheet = CSSStyleSheet::new_imported(
            cx,
            self.global().as_window(),
            self,
            href,
            stylesheet,
            origin_clean,
        );
        self.style_sheet.set(Some(&sheet));
        Some(sheet)
    }

    /// <https://drafts.csswg.org/cssom/#dom-cssimportrule-supportstext>
    fn GetSupportsText(&self) -> Option<DOMString> {
        let guard = self.css_rule.shared_lock().read();
        let import_rule = self.import_rule.borrow();
        let supports = import_rule.read_with(&guard).supports.as_ref()?;
        Some(supports.condition.to_css_string().into())
    }

    /// <https://drafts.csswg.org/cssom-1/#dom-cssimportrule-layername>
    fn GetLayerName(&self) -> Option<DOMString> {
        let guard = self.css_rule.shared_lock().read();
        match &self.import_rule.borrow().read_with(&guard).layer {
            ImportLayer::None => None,
            ImportLayer::Anonymous => Some(DOMString::new()),
            ImportLayer::Named(name) => Some(name.to_css_string().into()),
        }
    }
}
