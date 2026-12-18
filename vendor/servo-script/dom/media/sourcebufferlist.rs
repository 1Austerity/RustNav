/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/media-source/#sourcebufferlist>.

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::reflect_dom_object;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::SourceBufferListBinding::SourceBufferListMethods;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::eventtarget::EventTarget;
use crate::dom::sourcebuffer::SourceBuffer;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct SourceBufferList {
    eventtarget: EventTarget,
    lista: DomRefCell<Vec<Dom<SourceBuffer>>>,
}

impl SourceBufferList {
    fn new_inherited() -> SourceBufferList {
        SourceBufferList {
            eventtarget: EventTarget::new_inherited(),
            lista: DomRefCell::new(Vec::new()),
        }
    }

    pub(crate) fn new(cx: &mut JSContext, window: &Window) -> DomRoot<SourceBufferList> {
        reflect_dom_object(cx, Box::new(SourceBufferList::new_inherited()), window)
    }

    fn avisar(&self, suceso: &str) {
        self.global()
            .task_manager()
            .media_element_task_source()
            .queue_simple_event(self.upcast(), Atom::from(suceso));
    }

    pub(crate) fn anadir(&self, fragmentos: &SourceBuffer) {
        self.lista.borrow_mut().push(Dom::from_ref(fragmentos));
        self.avisar("addsourcebuffer");
    }

    /// `false` si no estaba.
    pub(crate) fn quitar(&self, fragmentos: &SourceBuffer) -> bool {
        let posicion = self.lista.borrow().iter().position(|f| &**f == fragmentos);
        let Some(posicion) = posicion else {
            return false;
        };
        self.lista.borrow_mut().remove(posicion);
        self.avisar("removesourcebuffer");
        true
    }

    pub(crate) fn todos(&self) -> Vec<DomRoot<SourceBuffer>> {
        self.lista
            .borrow()
            .iter()
            .map(|fragmentos| DomRoot::from_ref(&**fragmentos))
            .collect()
    }
}

impl SourceBufferListMethods<crate::DomTypeHolder> for SourceBufferList {
    /// <https://w3c.github.io/media-source/#dom-sourcebufferlist-length>
    fn Length(&self) -> u32 {
        self.lista.borrow().len() as u32
    }

    /// <https://w3c.github.io/media-source/#dfn-sourcebufferlist-getter>
    fn IndexedGetter(&self, indice: u32) -> Option<DomRoot<SourceBuffer>> {
        self.lista
            .borrow()
            .get(indice as usize)
            .map(|fragmentos| DomRoot::from_ref(&**fragmentos))
    }

    event_handler!(addsourcebuffer, GetOnaddsourcebuffer, SetOnaddsourcebuffer);
    event_handler!(removesourcebuffer, GetOnremovesourcebuffer, SetOnremovesourcebuffer);
}
