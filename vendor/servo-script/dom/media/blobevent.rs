/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://w3c.github.io/mediacapture-record/#blobevent-section>.

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::HandleObject;
use script_bindings::reflector::reflect_dom_object_with_proto;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::BlobEventBinding::{BlobEventInit, BlobEventMethods};
use crate::dom::bindings::codegen::Bindings::EventBinding::EventMethods;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::blob::Blob;
use crate::dom::event::Event;
use crate::dom::globalscope::GlobalScope;
use crate::dom::window::Window;

#[dom_struct]
pub(crate) struct BlobEvent {
    event: Event,
    data: Dom<Blob>,
    timecode: f64,
}

impl BlobEvent {
    fn new_with_proto(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
        data: &Blob,
        timecode: f64,
    ) -> DomRoot<BlobEvent> {
        let event = BlobEvent {
            event: Event::new_inherited(),
            data: Dom::from_ref(data),
            timecode,
        };
        reflect_dom_object_with_proto(cx, Box::new(event), global, proto)
    }

    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        type_: Atom,
        data: &Blob,
        timecode: f64,
    ) -> DomRoot<BlobEvent> {
        let event = Self::new_with_proto(cx, global, None, data, timecode);
        event.upcast::<Event>().init_event(type_, false, false);
        event
    }
}

impl BlobEventMethods<crate::DomTypeHolder> for BlobEvent {
    /// <https://w3c.github.io/mediacapture-record/#dom-blobevent-blobevent>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        type_: DOMString,
        init: &BlobEventInit,
    ) -> DomRoot<BlobEvent> {
        let timecode = init.timecode.map_or(f64::NAN, |timecode| *timecode);
        let event = Self::new_with_proto(cx, window.upcast(), proto, &init.data, timecode);
        let base = event.upcast::<Event>();
        base.init_event(Atom::from(type_), init.parent.bubbles, init.parent.cancelable);
        base.set_composed(init.parent.composed);
        event
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-blobevent-data>
    fn Data(&self) -> DomRoot<Blob> {
        DomRoot::from_ref(&self.data)
    }

    /// <https://w3c.github.io/mediacapture-record/#dom-blobevent-timecode>
    fn Timecode(&self) -> f64 {
        self.timecode
    }

    /// <https://dom.spec.whatwg.org/#dom-event-istrusted>
    fn IsTrusted(&self) -> bool {
        self.event.IsTrusted()
    }
}
