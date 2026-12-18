/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: el motor traía solo el esqueleto (`animate()` no animaba nada y
//! faltaban `play`, `pause`, `cancel`…). Los tiempos se llevan aquí, como pide la norma; el
//! efecto lo calcula `KeyframeEffect` y lo aplica `Element::update_script_animations`.
//!
//! Diferencia con la norma: una pausa es inmediata, no espera al siguiente fotograma.

use std::cell::Cell;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::rust::HandleObject;
use script_bindings::cell::DomRefCell;
use script_bindings::codegen::GenericBindings::DocumentBinding::DocumentMethods;
use script_bindings::codegen::GenericBindings::WindowBinding::WindowMethods;
use script_bindings::domstring::TracedDOMString;
use script_bindings::inheritance::Castable;
use script_bindings::reflector::reflect_dom_object_with_proto;
use script_bindings::root::DomRoot;
use stylo_atoms::Atom;

use crate::dom::animationeffect::AnimationEffect;
use crate::dom::animationplaybackevent::AnimationPlaybackEvent;
use crate::dom::bindings::codegen::Bindings::AnimationBinding::{
    AnimationMethods, AnimationPlayState, AnimationReplaceState,
};
use crate::dom::bindings::error::{Error, ErrorResult};
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::MutNullableDom;
use crate::dom::bindings::str::DOMString;
use crate::dom::document::Document;
use crate::dom::element::Element;
use crate::dom::event::Event;
use crate::dom::eventtarget::EventTarget;
use crate::dom::globalscope::GlobalScope;
use crate::dom::keyframeeffect::KeyframeEffect;
use crate::dom::node::NodeTraits;
use crate::dom::promise::{Promise, RootedPromise, TracedPromise};
use crate::dom::types::AnimationTimeline;
use crate::dom::window::Window;

/// <https://drafts.csswg.org/web-animations-1/#animation>
#[dom_struct]
pub(crate) struct Animation {
    event_target: EventTarget,

    /// <https://drafts.csswg.org/web-animations-1/#timeline>
    timeline: MutNullableDom<AnimationTimeline>,

    /// <https://drafts.csswg.org/web-animations-1/#animation-associated-effect>
    associated_effect: MutNullableDom<AnimationEffect>,

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-id>
    id: DomRefCell<TracedDOMString>,

    /// <https://drafts.csswg.org/web-animations-1/#animation-start-time>, en milisegundos.
    start_time: Cell<Option<f64>>,

    /// <https://drafts.csswg.org/web-animations-1/#animation-hold-time>, en milisegundos.
    hold_time: Cell<Option<f64>>,

    /// <https://drafts.csswg.org/web-animations-1/#animation-playback-rate>
    playback_rate: Cell<f64>,

    /// Se ha pedido reproducir y falta que el siguiente fotograma fije el comienzo.
    play_pending: Cell<bool>,

    /// Ya se ha avisado a la página de que ha terminado.
    finish_notified: Cell<bool>,

    /// <https://drafts.csswg.org/web-animations-1/#replace-state>
    replace_state: Cell<AnimationReplaceState>,

    /// Estas dos promesas solo se crean si la página las pide.
    ready: DomRefCell<Option<TracedPromise>>,
    finished: DomRefCell<Option<TracedPromise>>,
}

impl Animation {
    pub(crate) fn new_inherited() -> Self {
        Self {
            event_target: EventTarget::new_inherited(),
            timeline: Default::default(),
            associated_effect: Default::default(),
            id: DomRefCell::new(DOMString::new().traced()),
            start_time: Cell::new(None),
            hold_time: Cell::new(None),
            playback_rate: Cell::new(1.),
            play_pending: Cell::new(false),
            finish_notified: Cell::new(false),
            replace_state: Cell::new(AnimationReplaceState::Active),
            ready: Default::default(),
            finished: Default::default(),
        }
    }

    fn new_with_proto(
        cx: &mut JSContext,
        global: &GlobalScope,
        proto: Option<HandleObject>,
    ) -> DomRoot<Self> {
        reflect_dom_object_with_proto(cx, Box::new(Self::new_inherited()), global, proto)
    }

    pub(crate) fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<Self> {
        Self::new_with_proto(cx, global, None)
    }

    pub(crate) fn set_id(&self, id: DOMString) {
        *self.id.borrow_mut() = id.traced();
    }

    fn document(&self) -> DomRoot<Document> {
        match self.target() {
            Some(target) => target.owner_document(),
            None => self.global().as_window().Document(),
        }
    }

    pub(crate) fn keyframe_effect(&self) -> Option<DomRoot<KeyframeEffect>> {
        DomRoot::downcast::<KeyframeEffect>(self.associated_effect.get()?)
    }

    /// El elemento que anima, si lo hay.
    pub(crate) fn target(&self) -> Option<DomRoot<Element>> {
        self.keyframe_effect()?.target()
    }

    fn timeline_time(&self) -> Option<f64> {
        Some(self.timeline.get()?.current_time_in_seconds() * 1000.)
    }

    /// <https://drafts.csswg.org/web-animations-1/#associated-effect-end>
    fn effect_end(&self) -> f64 {
        self.associated_effect
            .get()
            .map_or(0., |effect| effect.end_time())
    }

    /// <https://drafts.csswg.org/web-animations-1/#animation-current-time>
    pub(crate) fn current_time(&self) -> Option<f64> {
        self.hold_time.get().or_else(|| {
            Some((self.timeline_time()? - self.start_time.get()?) * self.playback_rate.get())
        })
    }

    pub(crate) fn playback_rate(&self) -> f64 {
        self.playback_rate.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#play-states>
    pub(crate) fn play_state(&self) -> AnimationPlayState {
        let Some(current) = self.current_time() else {
            return match self.play_pending.get() {
                true => AnimationPlayState::Running,
                false => AnimationPlayState::Idle,
            };
        };
        if self.start_time.get().is_none() && !self.play_pending.get() {
            return AnimationPlayState::Paused;
        }
        let rate = self.playback_rate.get();
        if (rate > 0. && current >= self.effect_end()) || (rate < 0. && current <= 0.) {
            return AnimationPlayState::Finished;
        }
        AnimationPlayState::Running
    }

    /// Hay que volver a mirarla en cada fotograma.
    pub(crate) fn needs_ticks(&self) -> bool {
        self.play_pending.get() || self.play_state() == AnimationPlayState::Running
    }

    /// Nunca termina y lo que anima no está en la página: no hace falta seguirla mientras
    /// tanto. Al volver el elemento se retoma donde tocaría.
    pub(crate) fn can_sleep(&self) -> bool {
        self.effect_end().is_infinite() &&
            self.target()
                .is_some_and(|target| !target.upcast::<crate::dom::Node>().is_connected())
    }

    /// Si la animación puede cambiar el aspecto del elemento ahora o más adelante.
    /// <https://drafts.csswg.org/web-animations-1/#relevant-animations>
    pub(crate) fn is_relevant(&self) -> bool {
        self.replace_state.get() != AnimationReplaceState::Removed &&
            match self.play_state() {
                AnimationPlayState::Idle => false,
                AnimationPlayState::Running => true,
                AnimationPlayState::Paused | AnimationPlayState::Finished => {
                    self.associated_effect.get().is_some_and(|effect| {
                        effect
                            .progress(self.current_time(), self.playback_rate.get())
                            .is_some()
                    }) || (self.play_state() == AnimationPlayState::Paused &&
                        self.current_time().is_some_and(|time| time < self.effect_end()))
                },
            }
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.play_state() == AnimationPlayState::Finished
    }

    pub(crate) fn mark_as_removed(&self) {
        self.replace_state.set(AnimationReplaceState::Removed);
    }

    /// <https://drafts.csswg.org/web-animations-1/#update-an-animations-finished-state>
    fn update_finished_state(&self, cx: &mut JSContext, did_seek: bool) {
        let Some(timeline_time) = self.timeline_time() else {
            return;
        };
        if self.start_time.get().is_some() && !self.play_pending.get() {
            let rate = self.playback_rate.get();
            let end = self.effect_end();
            let current = if did_seek {
                self.current_time()
            } else {
                self.start_time
                    .get()
                    .map(|start| (timeline_time - start) * rate)
            };
            if let Some(current) = current {
                if rate > 0. && current >= end {
                    self.hold_time.set(Some(if did_seek { current } else { end }));
                } else if rate < 0. && current <= 0. {
                    self.hold_time.set(Some(if did_seek { current } else { 0. }));
                } else if rate != 0. {
                    if did_seek && let Some(hold) = self.hold_time.get() {
                        self.start_time.set(Some(timeline_time - hold / rate));
                    }
                    self.hold_time.set(None);
                }
            }
        }

        if !self.is_finished() {
            if self.finish_notified.replace(false) {
                let resolved = self
                    .finished
                    .borrow()
                    .as_ref()
                    .is_some_and(|promise| promise.is_fulfilled());
                if resolved {
                    *self.finished.safe_borrow_mut(cx.no_gc()) = None;
                }
            }
        }
    }

    /// La página tiene que enterarse de que ha terminado.
    pub(crate) fn has_unnotified_finish(&self) -> bool {
        !self.finish_notified.get() && !self.play_pending.get() && self.is_finished()
    }

    /// <https://drafts.csswg.org/web-animations-1/#finish-notification-steps>
    pub(crate) fn notify_finish(&self, cx: &mut JSContext) {
        if !self.has_unnotified_finish() {
            return;
        }
        self.finish_notified.set(true);
        let promise = self
            .finished
            .borrow()
            .as_ref()
            .map(|promise| promise.root(cx));
        if let Some(promise) = promise {
            promise.resolve_native(cx, self);
        }
        self.fire(cx, "finish", self.current_time());
    }

    fn fire(&self, cx: &mut JSContext, name: &str, current_time: Option<f64>) {
        AnimationPlaybackEvent::new(
            cx,
            self.global().as_window(),
            Atom::from(name),
            current_time.and_then(Finite::new),
            self.timeline_time().and_then(Finite::new),
        )
        .upcast::<Event>()
        .fire(cx, self.upcast());
    }

    /// Un fotograma más: <https://drafts.csswg.org/web-animations-1/#ready>.
    pub(crate) fn tick(&self, cx: &mut JSContext) {
        if self.play_pending.get() &&
            let Some(now) = self.timeline_time()
        {
            self.play_pending.set(false);
            let hold = self.hold_time.get().unwrap_or(0.);
            let rate = self.playback_rate.get();
            if self.start_time.get().is_none() {
                if rate == 0. {
                    self.start_time.set(Some(now));
                } else {
                    self.start_time.set(Some(now - hold / rate));
                    self.hold_time.set(None);
                }
            }
            self.resolve_ready(cx);
        }
        self.update_finished_state(cx, false);
    }

    fn resolve_ready(&self, cx: &mut JSContext) {
        let ready = self.ready.borrow().as_ref().map(|ready| ready.root(cx));
        if let Some(ready) = ready &&
            ready.is_pending()
        {
            ready.resolve_native(cx, self);
        }
    }

    /// Algo ha cambiado: revisa si ha terminado, apunta la animación donde haga falta y
    /// vuelve a calcular el aspecto del elemento.
    pub(crate) fn changed(&self, cx: &mut JSContext, did_seek: bool) {
        self.update_finished_state(cx, did_seek);

        if let Some(target) = self.target() {
            target.track_script_animation(cx, self);
            target.update_script_animations(cx, true);
        }
        let document = self.document();
        document
            .animation_manager()
            .track_script_animation(cx.no_gc(), document.window(), self);

        if self.has_unnotified_finish() {
            let this = Trusted::new(self);
            self.global()
                .task_manager()
                .dom_manipulation_task_source()
                .queue(task!(animation_finished: move |cx| {
                    this.root().notify_finish(cx);
                }));
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#play-an-animation>
    pub(crate) fn play(&self, cx: &mut JSContext) -> ErrorResult {
        let current = self.current_time();
        let end = self.effect_end();
        let rate = self.playback_rate.get();
        let seek = if rate > 0. {
            current
                .is_none_or(|time| time < 0. || time >= end)
                .then_some(0.)
        } else if rate < 0. {
            let seek = current
                .is_none_or(|time| time <= 0. || time > end)
                .then_some(end);
            if seek.is_some_and(f64::is_infinite) {
                return Err(Error::InvalidState(Some(
                    "Cannot play an infinite animation backwards".to_owned(),
                )));
            }
            seek
        } else {
            current.is_none().then_some(0.)
        };

        if seek.is_some() {
            self.hold_time.set(seek);
            self.start_time.set(None);
        } else if self.hold_time.get().is_some() {
            self.start_time.set(None);
        } else if !self.play_pending.get() {
            // Ya estaba en marcha.
            return Ok(());
        }

        self.play_pending.set(true);
        self.replace_state.set(AnimationReplaceState::Active);
        self.renew_ready(cx);
        self.changed(cx, false);
        Ok(())
    }

    fn renew_ready(&self, cx: &mut JSContext) {
        let settled = self
            .ready
            .borrow()
            .as_ref()
            .is_some_and(|ready| !ready.is_pending());
        if settled {
            *self.ready.safe_borrow_mut(cx.no_gc()) = None;
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#pause-an-animation>
    fn pause(&self, cx: &mut JSContext) -> ErrorResult {
        if self.play_state() == AnimationPlayState::Paused {
            return Ok(());
        }
        let current = match self.current_time() {
            Some(current) => current,
            None if self.playback_rate.get() >= 0. => 0.,
            None if self.effect_end().is_infinite() => {
                return Err(Error::InvalidState(Some(
                    "Cannot pause an infinite animation that runs backwards".to_owned(),
                )));
            },
            None => self.effect_end(),
        };
        self.hold_time.set(Some(current));
        self.start_time.set(None);
        self.play_pending.set(false);
        self.resolve_ready(cx);
        self.changed(cx, false);
        Ok(())
    }

    /// <https://drafts.csswg.org/web-animations-1/#cancel-an-animation>
    fn cancel(&self, cx: &mut JSContext) {
        if self.play_state() != AnimationPlayState::Idle {
            for pending in [&self.ready, &self.finished] {
                let promise = pending.borrow().as_ref().map(|promise| promise.root(cx));
                if let Some(promise) = promise {
                    if promise.is_pending() {
                        promise.set_promise_is_handled(cx);
                        promise.reject_error(cx, Error::Abort(None));
                    }
                    *pending.safe_borrow_mut(cx.no_gc()) = None;
                }
            }
            let this = Trusted::new(self);
            self.global()
                .task_manager()
                .dom_manipulation_task_source()
                .queue(task!(animation_cancelled: move |cx| {
                    this.root().fire(cx, "cancel", None);
                }));
        }
        self.hold_time.set(None);
        self.start_time.set(None);
        self.play_pending.set(false);
        self.finish_notified.set(false);
        self.changed(cx, false);
    }

    /// <https://drafts.csswg.org/web-animations-1/#silently-set-the-current-time>
    fn silently_set_current_time(&self, time: f64) {
        let rate = self.playback_rate.get();
        if self.hold_time.get().is_some() ||
            self.start_time.get().is_none() ||
            self.timeline_time().is_none() ||
            rate == 0.
        {
            self.hold_time.set(Some(time));
        } else {
            self.start_time
                .set(self.timeline_time().map(|now| now - time / rate));
        }
        if self.timeline_time().is_none() {
            self.start_time.set(None);
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#set-the-playback-rate>
    fn change_playback_rate(&self, rate: f64) {
        let previous = self.current_time();
        self.playback_rate.set(rate);
        if let Some(previous) = previous {
            self.silently_set_current_time(previous);
        }
    }
}

impl AnimationMethods<crate::DomTypeHolder> for Animation {
    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-animation>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        effect: Option<&AnimationEffect>,
        timeline: Option<Option<&AnimationTimeline>>,
    ) -> DomRoot<Self> {
        // Step 1. Let animation be a new Animation object.
        let animation = Animation::new_with_proto(cx, window.upcast(), proto);

        // Step 2. Run the procedure to set the timeline of an animation on animation passing timeline
        // as the new timeline; or, if the timeline argument is missing, passing the default document
        // timeline of the Document associated with the Window that is the current global object.
        match timeline {
            Some(timeline) => animation.timeline.set(timeline),
            None => animation
                .timeline
                .set(Some(window.Document().Timeline().upcast())),
        }

        // Step 3. Run the procedure to set the associated effect of an animation on animation passing
        // source as the new effect.
        animation.associated_effect.set(effect);
        if let Some(effect) = effect {
            effect.set_animation(Some(&animation));
        }

        animation
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-id>
    fn Id(&self) -> DOMString {
        self.id.borrow().clone().root()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-id>
    fn SetId(&self, id: DOMString) {
        self.set_id(id);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-effect>
    fn GetEffect(&self) -> Option<DomRoot<AnimationEffect>> {
        self.associated_effect.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-effect>
    fn SetEffect(&self, cx: &mut JSContext, effect: Option<&AnimationEffect>) {
        let old_target = self.target();
        if let Some(old) = self.associated_effect.get() {
            old.set_animation(None);
        }
        self.associated_effect.set(effect);
        if let Some(effect) = effect {
            effect.set_animation(Some(self));
        }
        if let Some(old_target) = old_target {
            old_target.forget_script_animation(cx, self);
        }
        self.changed(cx, false);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-animation-effect-timeline-timeline>
    fn GetTimeline(&self) -> Option<DomRoot<AnimationTimeline>> {
        self.timeline.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-animation-effect-timeline-timeline>
    fn SetTimeline(&self, cx: &mut JSContext, timeline: Option<&AnimationTimeline>) {
        self.timeline.set(timeline);
        self.changed(cx, false);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-starttime>
    fn GetStartTime(&self) -> Option<Finite<f64>> {
        self.start_time.get().and_then(Finite::new)
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-starttime>
    fn SetStartTime(&self, cx: &mut JSContext, start: Option<Finite<f64>>) {
        let previous = self.current_time();
        self.play_pending.set(false);
        match start {
            Some(start) => {
                self.start_time.set(Some(*start));
                if self.playback_rate.get() != 0. {
                    self.hold_time.set(None);
                }
            },
            None => {
                self.start_time.set(None);
                self.hold_time.set(previous);
            },
        }
        self.resolve_ready(cx);
        self.changed(cx, true);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-currenttime>
    fn GetCurrentTime(&self) -> Option<Finite<f64>> {
        self.current_time().and_then(Finite::new)
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-currenttime>
    fn SetCurrentTime(&self, cx: &mut JSContext, time: Option<Finite<f64>>) -> ErrorResult {
        let Some(time) = time else {
            return match self.current_time() {
                Some(_) => Err(Error::Type(
                    c"The current time of an active animation cannot be null".to_owned(),
                )),
                None => Ok(()),
            };
        };
        self.silently_set_current_time(*time);
        self.changed(cx, true);
        Ok(())
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-playbackrate>
    fn PlaybackRate(&self) -> Finite<f64> {
        Finite::wrap(self.playback_rate.get())
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-playbackrate>
    fn SetPlaybackRate(&self, cx: &mut JSContext, rate: Finite<f64>) {
        self.change_playback_rate(*rate);
        self.changed(cx, true);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-playstate>
    fn PlayState(&self) -> AnimationPlayState {
        self.play_state()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-replacestate>
    fn ReplaceState(&self) -> AnimationReplaceState {
        self.replace_state.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-pending>
    fn Pending(&self) -> bool {
        self.play_pending.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-ready>
    fn Ready(&self, cx: &mut JSContext) -> RootedPromise {
        if let Some(ready) = self.ready.borrow().as_ref() {
            return ready.root(cx);
        }
        let ready = Promise::new(cx, &self.global());
        *self.ready.safe_borrow_mut(cx.no_gc()) = Some(ready.to_traced());
        if !self.play_pending.get() {
            ready.resolve_native(cx, self);
        }
        ready
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-finished>
    fn Finished(&self, cx: &mut JSContext) -> RootedPromise {
        if let Some(finished) = self.finished.borrow().as_ref() {
            return finished.root(cx);
        }
        let finished = Promise::new(cx, &self.global());
        *self.finished.safe_borrow_mut(cx.no_gc()) = Some(finished.to_traced());
        if self.finish_notified.get() {
            finished.resolve_native(cx, self);
        }
        finished
    }

    // <https://drafts.csswg.org/web-animations-1/#dom-animation-onfinish>
    event_handler!(finish, GetOnfinish, SetOnfinish);
    // <https://drafts.csswg.org/web-animations-1/#dom-animation-oncancel>
    event_handler!(cancel, GetOncancel, SetOncancel);
    // <https://drafts.csswg.org/web-animations-1/#dom-animation-onremove>
    event_handler!(remove, GetOnremove, SetOnremove);

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-cancel>
    fn Cancel(&self, cx: &mut JSContext) {
        self.cancel(cx);
    }

    /// <https://drafts.csswg.org/web-animations-1/#finish-an-animation>
    fn Finish(&self, cx: &mut JSContext) -> ErrorResult {
        let rate = self.playback_rate.get();
        let end = self.effect_end();
        if rate == 0. || (rate > 0. && end.is_infinite()) {
            return Err(Error::InvalidState(Some(
                "This animation never finishes".to_owned(),
            )));
        }
        let target = if rate > 0. { end } else { 0. };
        self.silently_set_current_time(target);
        if self.start_time.get().is_none() {
            self.start_time
                .set(self.timeline_time().map(|now| now - target / rate));
        }
        self.play_pending.set(false);
        self.resolve_ready(cx);
        self.changed(cx, true);
        Ok(())
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-play>
    fn Play(&self, cx: &mut JSContext) -> ErrorResult {
        self.play(cx)
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-pause>
    fn Pause(&self, cx: &mut JSContext) -> ErrorResult {
        self.pause(cx)
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-updateplaybackrate>
    fn UpdatePlaybackRate(&self, cx: &mut JSContext, rate: Finite<f64>) {
        self.change_playback_rate(*rate);
        self.changed(cx, true);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-reverse>
    fn Reverse(&self, cx: &mut JSContext) -> ErrorResult {
        let rate = self.playback_rate.get();
        self.change_playback_rate(-rate);
        let result = self.play(cx);
        if result.is_err() {
            self.change_playback_rate(rate);
        } else {
            self.changed(cx, false);
        }
        result
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-persist>
    fn Persist(&self, cx: &mut JSContext) {
        self.replace_state.set(AnimationReplaceState::Persisted);
        self.changed(cx, false);
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-commitstyles>
    fn CommitStyles(&self, cx: &mut JSContext) -> ErrorResult {
        match self.keyframe_effect() {
            Some(effect) => effect.commit_styles(cx, self),
            None => Ok(()),
        }
    }
}
