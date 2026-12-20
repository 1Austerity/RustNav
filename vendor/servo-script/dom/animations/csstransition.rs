/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://drafts.csswg.org/css-transitions-2/#the-CSSTransition-interface>.

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::cell::DomRefCell;
use script_bindings::domstring::TracedDOMString;
use script_bindings::reflector::reflect_dom_object;
use script_bindings::root::DomRoot;
use script_bindings::str::DOMString;

use crate::dom::animation::Animation;
use crate::dom::bindings::codegen::Bindings::CSSTransitionBinding::CSSTransitionMethods;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct CSSTransition {
    animation: Animation,
    name: DomRefCell<TracedDOMString>,
}

impl CSSTransition {
    pub(crate) fn new(cx: &mut JSContext, window: &Window, name: DOMString) -> DomRoot<Self> {
        reflect_dom_object(
            cx,
            Box::new(Self {
                animation: Animation::new_inherited(),
                name: DomRefCell::new(name.traced()),
            }),
            window,
        )
    }
}

impl CSSTransitionMethods<crate::DomTypeHolder> for CSSTransition {
    /// <https://drafts.csswg.org/css-transitions-2/#the-CSSTransition-interface>
    fn TransitionProperty(&self) -> DOMString {
        self.name.borrow().clone().root()
    }
}
