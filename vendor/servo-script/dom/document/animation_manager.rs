/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! The set of animations for a document.

#![cfg_attr(crown, allow(crown::jscontext_first_arg))]

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use cssparser::ToCss;
use style_traits::ToCss as _;
use embedder_traits::{AnimationState as AnimationsPresentState, UntrustedNodeAddress};
use js::context::NoGC;
use layout_api::AnimatingImages;
use libc::c_void;
use paint_api::ImageUpdate;
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use script_bindings::cell::DomRefCell;
use script_bindings::codegen::GenericBindings::WindowBinding::WindowMethods;
use script_bindings::domstring::TracedDOMString;
use script_bindings::refcounted::Trusted;
use serde::{Deserialize, Serialize};
use servo_base::id::PipelineId;
use servo_constellation_traits::ScriptToConstellationMessage;
use style::animation::{
    Animation, AnimationSetKey, AnimationState, DocumentAnimationSet, ElementAnimationSet,
    KeyframesIterationState, ScriptControl, Transition, ZERO_DURATION,
};
use style::properties::animated_properties::AnimationValue;
use style::properties::longhands::animation_direction::computed_value::single_value::T as AnimationDirection;
use style::properties::longhands::animation_fill_mode::computed_value::single_value::T as AnimationFillMode;
use style::dom::OpaqueNode;
use style::selector_parser::PseudoElement;
use stylo_atoms::Atom;
use timers::TimerId;

use crate::dom::NodeFlags;
use crate::dom::animation::{Animation as ScriptAnimation, CssSource, CssState};
use crate::dom::animationeffect::CssTiming;
use crate::dom::animationevent::AnimationEvent;
use crate::dom::bindings::codegen::Bindings::AnimationEventBinding::AnimationEventInit;
use crate::dom::bindings::codegen::Bindings::AnimationEffectBinding::{FillMode, PlaybackDirection};
use crate::dom::bindings::codegen::Bindings::EventBinding::EventInit;
use crate::dom::bindings::codegen::Bindings::TransitionEventBinding::TransitionEventInit;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::bindings::trace::NoTrace;
use crate::dom::element::Element;
use crate::dom::event::Event;
use crate::dom::keyframeeffect::CssKeyframe;
use crate::dom::node::{Node, NodeDamage, NodeTraits, from_untrusted_node_address};
use crate::dom::transitionevent::TransitionEvent;
use crate::dom::window::Window;
use crate::event_loop::script_thread::with_script_thread;

/// The set of animations for a document.
#[derive(Default, JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
pub(crate) struct AnimationManager {
    /// The map of nodes to their animation states.
    #[no_trace]
    sets: DocumentAnimationSet,

    /// The set of [`AnimatingImages`] which is used to communicate the addition
    /// and removal of animating images from layout.
    #[no_trace]
    #[conditional_malloc_size_of]
    animating_images: Arc<RwLock<AnimatingImages>>,

    /// Whether or not we have animations that are running.
    has_running_animations: Cell<bool>,

    /// A map of nodes with in-progress CSS transitions or pending events.
    rooted_animation_nodes: DomRefCell<FxHashMap<NoTrace<OpaqueNode>, Dom<Node>>>,

    /// A map of nodes with in-progress image animations. This is kept outside
    /// of [`Self::animating_images`] as that data structure is shared with layout.
    rooted_image_nodes: DomRefCell<FxHashMap<NoTrace<OpaqueNode>, Dom<Node>>>,

    /// A list of pending animation-related events.
    pending_events: DomRefCell<Vec<TransitionOrAnimationEvent>>,

    /// The timeline value at the last time all animations were marked dirty.
    /// This is used to prevent marking animations dirty when the timeline
    /// has not changed.
    timeline_value_at_last_dirty: Cell<f64>,

    /// The [`TimerId`] of the currently scheduled animated image update callback.
    #[no_trace]
    image_callback_timer_id: Cell<Option<TimerId>>,

    /// Cambio local de Oxido: las animaciones hechas con `animate()` que están en marcha.
    script_animations: DomRefCell<Vec<Dom<ScriptAnimation>>>,

    /// Cambio local de Oxido: los objetos que la página ha pedido de sus animaciones CSS, mientras
    /// el motor de estilos las conserve.
    css_animations: DomRefCell<Vec<Dom<ScriptAnimation>>>,

    /// Cambio local de Oxido: los elementos que apuntan qué propiedades han dejado de animar.
    releasing_elements: DomRefCell<Vec<Dom<Element>>>,
}

/// Qué animaciones de un elemento interesan.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum AnimationTarget {
    /// Solo las del elemento, o solo las de un pseudoelemento suyo.
    Only(Option<PseudoElement>),
    /// Las del elemento y las de todos sus pseudoelementos.
    All,
}

/// Una animación CSS que aún no ha terminado, para dársela a la página.
struct CssAnimationEntry {
    source: CssSource,
    generation: u64,
    name: String,
    easing: String,
    /// Vacío si la página ya tiene su objeto.
    keyframes: Vec<CssKeyframe>,
}

fn css_direction(direction: AnimationDirection) -> PlaybackDirection {
    match direction {
        AnimationDirection::Normal => PlaybackDirection::Normal,
        AnimationDirection::Reverse => PlaybackDirection::Reverse,
        AnimationDirection::Alternate => PlaybackDirection::Alternate,
        AnimationDirection::AlternateReverse => PlaybackDirection::Alternate_reverse,
    }
}

fn css_fill(fill: AnimationFillMode) -> FillMode {
    match fill {
        AnimationFillMode::None => FillMode::None,
        AnimationFillMode::Forwards => FillMode::Forwards,
        AnimationFillMode::Backwards => FillMode::Backwards,
        AnimationFillMode::Both => FillMode::Both,
    }
}

fn css_keyframe<'a>(
    offset: f64,
    easing: String,
    values: impl IntoIterator<Item = &'a AnimationValue>,
) -> CssKeyframe {
    CssKeyframe {
        offset,
        easing,
        declarations: values.into_iter().map(AnimationValue::uncompute).collect(),
    }
}

impl AnimationManager {
    pub(crate) fn new() -> Self {
        AnimationManager {
            sets: Default::default(),
            animating_images: Default::default(),
            has_running_animations: Cell::new(false),
            rooted_animation_nodes: Default::default(),
            rooted_image_nodes: Default::default(),
            pending_events: Default::default(),
            timeline_value_at_last_dirty: Cell::new(0.0),
            image_callback_timer_id: Default::default(),
            script_animations: Default::default(),
            css_animations: Default::default(),
            releasing_elements: Default::default(),
        }
    }

    /// El elemento ha apuntado propiedades que `animate()` ya no anima. Se olvidan en cuanto se
    /// calcule el estilo.
    pub(crate) fn note_released_properties(&self, no_gc: &NoGC, element: &Element) {
        self.releasing_elements
            .safe_borrow_mut(no_gc)
            .push(Dom::from_ref(element));
    }

    /// Las animaciones de `elements` (`getAnimations()`), por orden de composición: transiciones,
    /// animaciones CSS y las de `animate()`.
    pub(crate) fn animations_of(
        &self,
        cx: &mut js::context::JSContext,
        elements: &[DomRoot<Element>],
        target: AnimationTarget,
        now: f64,
    ) -> Vec<DomRoot<ScriptAnimation>> {
        let pseudo_elements: &[Option<PseudoElement>] = match &target {
            AnimationTarget::Only(pseudo_element) => std::slice::from_ref(pseudo_element),
            AnimationTarget::All => &[
                None,
                Some(PseudoElement::Marker),
                Some(PseudoElement::Before),
                Some(PseudoElement::After),
            ],
        };
        let (mut transitions, mut animations, mut scripted) = (Vec::new(), Vec::new(), Vec::new());
        for element in elements {
            if pseudo_elements[0].is_none() {
                scripted.extend(
                    element
                        .script_animations()
                        .into_iter()
                        .filter(|animation| animation.is_relevant()),
                );
            }
            if !element.upcast::<Node>().get_flag(NodeFlags::HAS_EVER_ANIMATED) {
                continue;
            }
            for pseudo_element in pseudo_elements {
                for entry in self.css_entries(element, *pseudo_element, now) {
                    let list = if entry.source.is_transition {
                        &mut transitions
                    } else {
                        &mut animations
                    };
                    list.push(self.css_animation_object(cx, element, entry));
                }
            }
        }
        scripted.sort_by_key(|animation| animation.sequence());
        transitions.extend(animations);
        transitions.extend(scripted);
        transitions
    }

    fn css_entries(
        &self,
        element: &Element,
        pseudo_element: Option<PseudoElement>,
        now: f64,
    ) -> Vec<CssAnimationEntry> {
        let node = element.upcast::<Node>().to_opaque();
        let sets = self.sets.sets.read();
        let Some(set) = sets.get(&AnimationSetKey::new(node, pseudo_element)) else {
            return Vec::new();
        };
        let source = |id, is_transition| CssSource {
            node,
            pseudo_element,
            id,
            is_transition,
            has_own_effect: false,
        };

        let mut entries: Vec<_> = set
            .transitions
            .iter()
            .filter(|transition| {
                !matches!(
                    transition.state,
                    AnimationState::Canceled | AnimationState::Finished
                ) && transition.script != ScriptControl::Detached &&
                    !transition.has_ended(now)
            })
            .map(|transition| {
                let property = &transition.property_animation;
                let keyframes = if self.known_css_animation(transition.id).is_some() {
                    Vec::new()
                } else {
                    let (from, to) = property.values();
                    vec![
                        css_keyframe(0., "linear".to_owned(), [from]),
                        css_keyframe(1., "linear".to_owned(), [to]),
                    ]
                };
                CssAnimationEntry {
                    source: source(transition.id, true),
                    generation: transition.generation,
                    name: property.property_id().name().into_owned(),
                    easing: property.timing_function().to_css_string(),
                    keyframes,
                }
            })
            .collect();
        entries.sort_by(|a, b| (a.generation, &a.name).cmp(&(b.generation, &b.name)));

        entries.extend(
            set.animations
                .iter()
                .filter(|animation| {
                    let fills_forwards = matches!(
                        animation.fill_mode,
                        AnimationFillMode::Forwards | AnimationFillMode::Both
                    );
                    animation.state != AnimationState::Canceled &&
                        animation.script != ScriptControl::Detached &&
                        (fills_forwards || !animation.has_ended(now))
                })
                .map(|animation| {
                    let keyframes = if self.known_css_animation(animation.id).is_some() {
                        Vec::new()
                    } else {
                        animation
                            .keyframes()
                            .map(|(offset, easing, values)| {
                                css_keyframe(offset, easing.to_css_string(), values)
                            })
                            .collect()
                    };
                    CssAnimationEntry {
                        source: source(animation.id, false),
                        generation: 0,
                        name: animation.name.to_string(),
                        easing: "linear".to_owned(),
                        keyframes,
                    }
                }),
        );
        entries
    }

    /// El objeto que la página ya tiene de una animación CSS.
    fn known_css_animation(&self, id: u64) -> Option<DomRoot<ScriptAnimation>> {
        self.css_animations
            .borrow()
            .iter()
            .find(|animation| {
                animation
                    .css_source()
                    .is_some_and(|source| source.id == id)
            })
            .map(|animation| animation.as_rooted())
    }

    fn css_animation_object(
        &self,
        cx: &mut js::context::JSContext,
        element: &Element,
        entry: CssAnimationEntry,
    ) -> DomRoot<ScriptAnimation> {
        let animation = match self.known_css_animation(entry.source.id) {
            Some(animation) => animation,
            None => {
                let animation = ScriptAnimation::new_for_css(
                    cx,
                    element,
                    entry.source,
                    DOMString::from(entry.name),
                    &entry.easing,
                    entry.keyframes,
                );
                self.css_animations
                    .safe_borrow_mut(cx.no_gc())
                    .push(Dom::from_ref(&*animation));
                animation
            },
        };
        animation.sync_with_style(cx);
        animation
    }

    /// Cómo va una animación CSS. `None` si el motor de estilos ya no la tiene.
    pub(crate) fn css_state(&self, source: &CssSource, now: f64) -> Option<CssState> {
        let sets = self.sets.sets.read();
        let set = sets.get(&AnimationSetKey::new(source.node, source.pseudo_element))?;
        if source.is_transition {
            let transition = set.transitions.iter().find(|transition| {
                transition.id == source.id && transition.state != AnimationState::Canceled
            })?;
            return Some(CssState {
                control: transition.script,
                local_time: transition.local_time(now) * 1000.,
                is_paused: false,
                is_pending: !transition.ticked,
                timing: CssTiming {
                    delay: transition.delay * 1000.,
                    duration: transition.property_animation.duration * 1000.,
                    iterations: 1.,
                    direction: PlaybackDirection::Normal,
                    fill: FillMode::Backwards,
                },
            });
        }
        let animation = set.animations.iter().find(|animation| {
            animation.id == source.id && animation.state != AnimationState::Canceled
        })?;
        Some(CssState {
            control: animation.script,
            local_time: animation.local_time(now) * 1000.,
            is_paused: matches!(animation.state, AnimationState::Paused(_)),
            is_pending: !animation.ticked,
            timing: CssTiming {
                delay: animation.delay * 1000.,
                duration: if animation.duration <= ZERO_DURATION {
                    0.
                } else {
                    animation.duration * 1000.
                },
                iterations: match animation.iteration_state {
                    KeyframesIterationState::Finite(_, max) => max,
                    KeyframesIterationState::Infinite(_) => f64::INFINITY,
                },
                direction: css_direction(animation.direction),
                fill: css_fill(animation.fill_mode),
            },
        })
    }

    /// La página cambia los tiempos de una animación CSS, la cancela o se queda con su efecto.
    pub(crate) fn control_css_animation(
        &self,
        no_gc: &NoGC,
        window: &Window,
        node: &Node,
        source: &CssSource,
        control: ScriptControl,
        now: f64,
    ) {
        let key = AnimationSetKey::new(source.node, source.pseudo_element);
        let pipeline_id = window.pipeline_id();
        {
            let mut sets = self.sets.sets.write();
            let Some(set) = sets.get_mut(&key) else {
                return;
            };
            let is_cancelled = |state: &AnimationState| {
                control == ScriptControl::Detached && *state != AnimationState::Finished
            };
            if source.is_transition {
                let Some(transition) = set
                    .transitions
                    .iter_mut()
                    .find(|transition| transition.id == source.id)
                else {
                    return;
                };
                if is_cancelled(&transition.state) {
                    self.add_transition_event(
                        &key,
                        transition,
                        TransitionOrAnimationEventType::TransitionCancel,
                        now,
                        pipeline_id,
                    );
                }
                transition.set_script_control(control, now);
            } else {
                let Some(animation) = set
                    .animations
                    .iter_mut()
                    .find(|animation| animation.id == source.id)
                else {
                    return;
                };
                if is_cancelled(&animation.state) {
                    self.add_animation_event(
                        &key,
                        animation,
                        TransitionOrAnimationEventType::AnimationCancel,
                        now,
                        pipeline_id,
                    );
                }
                animation.set_script_control(control, now);
            }
        }
        node.dirty(no_gc, NodeDamage::Style);
        // Al menos un fotograma más, para avisar de lo que haya cambiado.
        self.has_running_animations.set(true);
        self.handle_animation_presence_or_pending_events_change(window);
    }

    /// Pone al día los objetos de las animaciones CSS y avisa de las que acaban.
    fn tick_css_animations(&self, cx: &mut js::context::JSContext) {
        if self.css_animations.borrow().is_empty() {
            return;
        }
        let animations: Vec<_> = self
            .css_animations
            .borrow()
            .iter()
            .map(|animation| animation.as_rooted())
            .collect();
        for animation in &animations {
            animation.tick_css(cx);
        }
        self.css_animations
            .safe_borrow_mut(cx.no_gc())
            .retain(|animation| animation.css_source().is_some());
    }

    pub(crate) fn animating_images(&self) -> Arc<RwLock<AnimatingImages>> {
        self.animating_images.clone()
    }

    pub(crate) fn sets(&self) -> DocumentAnimationSet {
        self.sets.clone()
    }

    pub(crate) fn clear(&self) {
        self.sets.sets.write().clear();
        self.animating_images.write().node_to_state_map.clear();
        self.rooted_animation_nodes.borrow_mut().clear();
        self.rooted_image_nodes.borrow_mut().clear();
        self.pending_events.borrow_mut().clear();
        self.script_animations.borrow_mut().clear();
        self.css_animations.borrow_mut().clear();
        self.releasing_elements.borrow_mut().clear();
    }

    /// Sigue una animación de script mientras esté en marcha.
    pub(crate) fn track_script_animation(
        &self,
        no_gc: &NoGC,
        window: &Window,
        animation: &ScriptAnimation,
    ) {
        {
            let mut animations = self.script_animations.safe_borrow_mut(no_gc);
            let tracked = animations.iter().any(|other| &**other == animation);
            if animation.needs_ticks() && !animation.can_sleep() {
                if !tracked {
                    animations.push(Dom::from_ref(animation));
                }
            } else if tracked {
                animations.retain(|other| &**other != animation);
            }
        }
        if !self.script_animations.borrow().is_empty() {
            self.update_running_animations_presence(window, true);
        }
    }

    /// Las animaciones de script que están en marcha.
    fn script_animations(&self) -> Vec<DomRoot<ScriptAnimation>> {
        self.script_animations
            .borrow()
            .iter()
            .map(|animation| animation.as_rooted())
            .collect()
    }

    /// Avanza un fotograma las animaciones de script y avisa de las que acaban, antes de
    /// que se pinte nada: así la página puede dejar puesto el estilo final sin parpadeos.
    pub(crate) fn tick_script_animations(&self, window: &Window, cx: &mut js::context::JSContext) {
        self.tick_css_animations(cx);
        let animations = self.script_animations();
        if animations.is_empty() {
            return;
        }
        let mut targets: Vec<DomRoot<Element>> = Vec::new();
        for animation in &animations {
            animation.tick(cx);
            if let Some(target) = animation.target() &&
                !targets.contains(&target)
            {
                targets.push(target);
            }
        }
        for animation in &animations {
            animation.notify_finish(cx);
        }
        for target in &targets {
            target.update_script_animations(cx, false);
        }
        self.script_animations
            .safe_borrow_mut(cx.no_gc())
            .retain(|animation| animation.needs_ticks() && !animation.can_sleep());
        let running = !self.script_animations.borrow().is_empty() ||
            self.sets
                .sets
                .read()
                .values()
                .any(|state| state.needs_animation_ticks());
        self.update_running_animations_presence(window, running);
    }

    // Mark all animations dirty, if they haven't been marked dirty since the
    // specified `current_timeline_value`. Returns true if animations were marked
    // dirty or false otherwise.
    pub(crate) fn mark_animating_nodes_as_dirty(
        &self,
        no_gc: &NoGC,
        current_timeline_value: f64,
    ) -> bool {
        if current_timeline_value <= self.timeline_value_at_last_dirty.get() {
            return false;
        }
        self.timeline_value_at_last_dirty
            .set(current_timeline_value);

        let mut sets = self.sets.sets.write();
        let rooted_nodes = self.rooted_animation_nodes.borrow();
        for (key, set) in sets.iter_mut() {
            // Cambio local de Oxido: las que ya han terminado o están paradas no cambian nada.
            let needs_restyle = std::mem::take(&mut set.needs_restyle);
            if !needs_restyle && !set.needs_animation_ticks() {
                continue;
            }
            if let Some(node) = rooted_nodes.get(&NoTrace(key.node)) {
                node.dirty(no_gc, NodeDamage::Style);
            }
        }

        true
    }

    pub(crate) fn update_for_new_timeline_value(&self, window: &Window, now: f64) {
        let pipeline_id = window.pipeline_id();
        let mut sets = self.sets.sets.write();

        for (key, set) in sets.iter_mut() {
            // Cambio local de Oxido: primero, las que llevan el tiempo que ha puesto la página.
            for transition in &mut set.transitions {
                transition.tick(now);
            }
            for animation in &mut set.animations {
                if animation.tick(now) {
                    self.add_animation_event(
                        key,
                        animation,
                        TransitionOrAnimationEventType::AnimationIteration,
                        now,
                        pipeline_id,
                    );
                }
            }

            self.start_pending_animations(key, set, now, pipeline_id);

            // When necessary, iterate our running animations to the next iteration.
            if now > self.timeline_value_at_last_dirty.get() {
                for animation in set.animations.iter_mut() {
                    if animation.iterate_if_necessary(now) {
                        self.add_animation_event(
                            key,
                            animation,
                            TransitionOrAnimationEventType::AnimationIteration,
                            now,
                            pipeline_id,
                        );
                    }
                }
            }

            self.finish_running_animations(key, set, now, pipeline_id);
        }

        self.unroot_unused_nodes(&sets);
    }

    /// Cancel animations for the given node, if any exist.
    pub(crate) fn cancel_animations_for_node(&self, node: &Node) {
        if !node.get_flag(NodeFlags::HAS_EVER_ANIMATED) {
            return;
        }

        let opaque_node = node.to_opaque();
        let animation_keys = [
            AnimationSetKey::new_for_non_pseudo(opaque_node),
            AnimationSetKey::new_for_pseudo(opaque_node, PseudoElement::Before),
            AnimationSetKey::new_for_pseudo(opaque_node, PseudoElement::After),
        ];

        let mut animations = self.sets.sets.write();
        for key in animation_keys {
            if let Some(set) = animations.get_mut(&key) {
                set.cancel_all_animations();
            }
        }

        self.animating_images().write().remove(opaque_node);
        self.rooted_image_nodes
            .borrow_mut()
            .remove(&NoTrace(opaque_node));
    }

    /// This does five things:
    ///  - Cancel animations for any nodes that are no longer being rendered or delegating rendering.
    ///  - Process any new animations that were discovered after reflow.
    ///  - Collect pending events for any animations that changed state.
    ///  - Root any nodes with newly animating images
    ///  - Schedule an image update for newly animating images
    pub(crate) fn do_post_reflow_update(&self, window: &Window, now: f64) {
        for element in self.releasing_elements.borrow_mut().drain(..) {
            element.clear_released_script_properties();
        }
        let mut sets = self.sets.sets.write();
        {
            let rooted_nodes = self.rooted_animation_nodes.borrow();
            for (key, set) in sets.iter_mut() {
                if rooted_nodes.get(&NoTrace(key.node)).is_some_and(|node| {
                    !node.is_being_rendered_or_delegates_rendering(key.pseudo_element)
                }) {
                    set.cancel_all_animations();
                }
            }
        }

        let pipeline_id = window.pipeline_id();
        self.root_newly_animating_dom_nodes(&sets);

        for (key, set) in sets.iter_mut() {
            self.handle_canceled_animations(key, set, now, pipeline_id);
            self.handle_new_animations(key, set, now, pipeline_id);
        }

        // Remove empty states from our collection of states in order to free
        // up space as soon as we are no longer tracking any animations for
        // a node.
        sets.retain(|_, state| !state.is_empty());
        let have_running_animations = sets.values().any(|state| state.needs_animation_ticks()) ||
            !self.script_animations.borrow().is_empty();

        self.update_running_animations_presence(window, have_running_animations);

        // Cancel animations for any images that are no longer rendering.
        self.rooted_image_nodes
            .borrow_mut()
            .retain(|opaque_node, node| {
                if node.is_being_rendered(None) {
                    return true;
                }
                self.animating_images.write().remove(opaque_node.0);
                false
            });

        if self.animating_images().write().clear_dirty() {
            self.root_nodes_with_newly_animating_images();
            self.maybe_schedule_image_animation_update(window, now);
        }
    }

    pub(crate) fn update_active_image_animation_frames(&self, window: &Window, now: f64) {
        if self.animating_images.read().is_empty() {
            return;
        }

        let updates = self
            .animating_images
            .write()
            .node_to_state_map
            .values_mut()
            .filter_map(|state| {
                if !state.update_frame_for_animation_timeline_value(now) {
                    return None;
                }

                let image = &state.image;
                let frame = image
                    .frame_data(state.active_frame)
                    .expect("No frame found")
                    .clone();
                if let Some(mut descriptor) =
                    image.webrender_image_descriptor_and_offset_for_frame()
                {
                    descriptor.offset = frame.byte_range.start as i32;
                    Some(ImageUpdate::UpdateImageForAnimation(
                        image.id.unwrap(),
                        descriptor,
                    ))
                } else {
                    error!("Doing normal image update which will be slow!");
                    None
                }
            })
            .collect();
        window
            .paint_api()
            .update_images(window.webview_id().into(), updates);

        self.maybe_schedule_image_animation_update(window, now);
    }

    fn root_nodes_with_newly_animating_images(&self) {
        let mut rooted_nodes = self.rooted_image_nodes.borrow_mut();
        for opaque_node in self.animating_images.read().node_to_state_map.keys() {
            root_node_and_mark_as_having_animated(&mut rooted_nodes, *opaque_node);
        }
    }

    fn maybe_schedule_image_animation_update(&self, window: &Window, now: f64) {
        with_script_thread(|script_thread| {
            if let Some(current_timer_id) = self.image_callback_timer_id.take() {
                self.image_callback_timer_id.set(None);
                script_thread.cancel_timer(current_timer_id);
            }

            if let Some(duration) = self.duration_to_next_image_animation_frame(now) {
                let trusted_window = Trusted::new(window);
                let timer_id = script_thread.schedule_timer(timers::TimerEventRequest {
                    callback: Box::new(move || {
                        let window = trusted_window.root();
                        window.Document().set_has_pending_animated_image_update();
                    }),
                    duration,
                });
                self.image_callback_timer_id.set(Some(timer_id));
            }
        })
    }

    fn duration_to_next_image_animation_frame(&self, now: f64) -> Option<Duration> {
        self.animating_images
            .read()
            .node_to_state_map
            .values()
            .filter_map(|state| state.duration_to_next_frame(now))
            .min()
    }

    fn update_running_animations_presence(&self, window: &Window, new_value: bool) {
        let had_running_animations = self.has_running_animations.get();
        if new_value == had_running_animations {
            return;
        }

        self.has_running_animations.set(new_value);
        self.handle_animation_presence_or_pending_events_change(window);
    }

    fn handle_animation_presence_or_pending_events_change(&self, window: &Window) {
        let has_running_animations = self.has_running_animations.get();
        let has_pending_events = !self.pending_events.borrow().is_empty();

        // Do not send the AnimationCallbacksAbsent state until all pending
        // animation events are delivered.
        let state = match has_running_animations || has_pending_events {
            true => AnimationsPresentState::AnimationsPresent,
            false => AnimationsPresentState::NoAnimationsPresent,
        };
        window.send_to_constellation(ScriptToConstellationMessage::ChangeRunningAnimationsState(
            state,
        ));
    }

    pub(crate) fn running_animation_count(&self) -> usize {
        self.sets
            .sets
            .read()
            .values()
            .map(|state| state.running_animation_and_transition_count())
            .sum()
    }

    /// Cambio local de Oxido: si hay que seguir dando fotogramas, también por las de script.
    pub(crate) fn needs_animation_ticks(&self) -> bool {
        !self.script_animations.borrow().is_empty() || self.running_animation_count() != 0
    }

    /// Walk through the list of pending animations and start all of the ones that
    /// have left the delay phase.
    fn start_pending_animations(
        &self,
        key: &AnimationSetKey,
        set: &mut ElementAnimationSet,
        now: f64,
        pipeline_id: PipelineId,
    ) {
        for animation in set.animations.iter_mut() {
            if animation.state == AnimationState::Pending && animation.started_at <= now {
                animation.state = AnimationState::Running;
                self.add_animation_event(
                    key,
                    animation,
                    TransitionOrAnimationEventType::AnimationStart,
                    now,
                    pipeline_id,
                );
            }
        }

        for transition in set.transitions.iter_mut() {
            if transition.state == AnimationState::Pending && transition.start_time <= now {
                transition.state = AnimationState::Running;
                self.add_transition_event(
                    key,
                    transition,
                    TransitionOrAnimationEventType::TransitionStart,
                    now,
                    pipeline_id,
                );
            }
        }
    }

    /// Walk through the list of running animations and remove all of the ones that
    /// have ended.
    fn finish_running_animations(
        &self,
        key: &AnimationSetKey,
        set: &mut ElementAnimationSet,
        now: f64,
        pipeline_id: PipelineId,
    ) {
        for animation in set.animations.iter_mut() {
            if animation.state == AnimationState::Running && animation.has_ended(now) {
                animation.state = AnimationState::Finished;
                set.needs_restyle = true;
                self.add_animation_event(
                    key,
                    animation,
                    TransitionOrAnimationEventType::AnimationEnd,
                    now,
                    pipeline_id,
                );
            }
        }

        for transition in set.transitions.iter_mut() {
            if transition.state == AnimationState::Running && transition.has_ended(now) {
                transition.state = AnimationState::Finished;
                set.needs_restyle = true;
                self.add_transition_event(
                    key,
                    transition,
                    TransitionOrAnimationEventType::TransitionEnd,
                    now,
                    pipeline_id,
                );
            }
        }
    }

    /// Send events for canceled animations. Currently this only handles canceled
    /// transitions, but eventually this should handle canceled CSS animations as
    /// well.
    fn handle_canceled_animations(
        &self,
        key: &AnimationSetKey,
        set: &mut ElementAnimationSet,
        now: f64,
        pipeline_id: PipelineId,
    ) {
        for transition in &set.transitions {
            if transition.state == AnimationState::Canceled &&
                transition.script != ScriptControl::Detached
            {
                self.add_transition_event(
                    key,
                    transition,
                    TransitionOrAnimationEventType::TransitionCancel,
                    now,
                    pipeline_id,
                );
            }
        }

        for animation in &set.animations {
            if animation.state == AnimationState::Canceled &&
                animation.script != ScriptControl::Detached
            {
                self.add_animation_event(
                    key,
                    animation,
                    TransitionOrAnimationEventType::AnimationCancel,
                    now,
                    pipeline_id,
                );
            }
        }

        set.clear_canceled_animations();
    }

    fn handle_new_animations(
        &self,
        key: &AnimationSetKey,
        set: &mut ElementAnimationSet,
        now: f64,
        pipeline_id: PipelineId,
    ) {
        for animation in set.animations.iter_mut() {
            animation.is_new = false;
        }

        for transition in set.transitions.iter_mut() {
            if transition.is_new {
                self.add_transition_event(
                    key,
                    transition,
                    TransitionOrAnimationEventType::TransitionRun,
                    now,
                    pipeline_id,
                );
                transition.is_new = false;
            }
        }
    }

    /// Ensure that all nodes with new animations are rooted. This should be called
    /// immediately after a restyle, to ensure that these addresses are still valid.
    fn root_newly_animating_dom_nodes(
        &self,
        sets: &style::FxHashMap<AnimationSetKey, ElementAnimationSet>,
    ) {
        let mut rooted_nodes = self.rooted_animation_nodes.borrow_mut();
        for (key, set) in sets.iter() {
            let opaque_node = key.node;
            if rooted_nodes.contains_key(&NoTrace(opaque_node)) {
                continue;
            }

            if set.animations.iter().any(|animation| animation.is_new) ||
                set.transitions.iter().any(|transition| transition.is_new)
            {
                root_node_and_mark_as_having_animated(&mut rooted_nodes, opaque_node);
            }
        }
    }

    // Unroot any nodes that we have rooted but are no longer tracking animations for.
    fn unroot_unused_nodes(&self, sets: &style::FxHashMap<AnimationSetKey, ElementAnimationSet>) {
        let pending_events = self.pending_events.borrow();
        let nodes: style::FxHashSet<OpaqueNode> = sets.keys().map(|key| key.node).collect();
        let pending_nodes: style::FxHashSet<OpaqueNode> =
            pending_events.iter().map(|event| event.node).collect();
        self.rooted_animation_nodes
            .borrow_mut()
            .retain(|node, _| nodes.contains(&node.0) || pending_nodes.contains(&node.0));
    }

    fn add_transition_event(
        &self,
        key: &AnimationSetKey,
        transition: &Transition,
        event_type: TransitionOrAnimationEventType,
        now: f64,
        pipeline_id: PipelineId,
    ) {
        // Calculate the `elapsed-time` property of the event and take the absolute
        // value to prevent -0 values.
        let elapsed_time = match event_type {
            TransitionOrAnimationEventType::TransitionRun |
            TransitionOrAnimationEventType::TransitionStart => transition
                .property_animation
                .duration
                .min((-transition.delay).max(0.)),
            TransitionOrAnimationEventType::TransitionEnd => transition.property_animation.duration,
            TransitionOrAnimationEventType::TransitionCancel => {
                (now - transition.start_time).max(0.)
            },
            _ => unreachable!(),
        }
        .abs();

        self.pending_events
            .borrow_mut()
            .push(TransitionOrAnimationEvent {
                pipeline_id,
                event_type,
                node: key.node,
                pseudo_element: key.pseudo_element,
                property_or_animation_name: transition
                    .property_animation
                    .property_id()
                    .name()
                    .into(),
                elapsed_time,
            });
    }

    fn add_animation_event(
        &self,
        key: &AnimationSetKey,
        animation: &Animation,
        event_type: TransitionOrAnimationEventType,
        now: f64,
        pipeline_id: PipelineId,
    ) {
        let iteration_index = match animation.iteration_state {
            KeyframesIterationState::Finite(current, _) |
            KeyframesIterationState::Infinite(current) => current,
        };

        let active_duration = match animation.iteration_state {
            KeyframesIterationState::Finite(_, max) => max * animation.duration,
            KeyframesIterationState::Infinite(_) => f64::MAX,
        };

        // Calculate the `elapsed-time` property of the event and take the absolute
        // value to prevent -0 values.
        let elapsed_time = match event_type {
            TransitionOrAnimationEventType::AnimationStart => {
                (-animation.delay).max(0.).min(active_duration)
            },
            TransitionOrAnimationEventType::AnimationIteration => {
                iteration_index * animation.duration
            },
            TransitionOrAnimationEventType::AnimationEnd => {
                (iteration_index * animation.duration) + animation.current_iteration_duration()
            },
            TransitionOrAnimationEventType::AnimationCancel => {
                (iteration_index * animation.duration) + (now - animation.started_at).max(0.)
            },
            _ => unreachable!(),
        }
        .abs();
        let elapsed_time = if animation.duration <= ZERO_DURATION {
            0.
        } else {
            elapsed_time
        };

        self.pending_events
            .borrow_mut()
            .push(TransitionOrAnimationEvent {
                pipeline_id,
                event_type,
                node: key.node,
                pseudo_element: key.pseudo_element,
                property_or_animation_name: animation.name.clone(),
                elapsed_time,
            });
    }

    /// An implementation of the final steps of
    /// <https://drafts.csswg.org/web-animations-1/#update-animations-and-send-events>.
    pub(crate) fn send_pending_events(&self, window: &Window, cx: &mut js::context::JSContext) {
        // > 4. Let events to dispatch be a copy of doc’s pending animation event queue.
        // > 5. Clear doc’s pending animation event queue.
        //
        // Take all of the events here, in case sending one of these events
        // triggers adding new events by forcing a layout.
        let events = std::mem::take(&mut *self.pending_events.safe_borrow_mut(cx.no_gc()));
        if events.is_empty() {
            return;
        }

        // > 6. Perform a stable sort of the animation events in events to dispatch as follows:
        // >    1. Sort the events by their scheduled event time such that events that were
        // >       scheduled to occur earlier sort before events scheduled to occur later, and
        // >       events whose scheduled event time is unresolved sort before events with a
        // >       resolved scheduled event time.
        // >    2. Within events with equal scheduled event times, sort by their composite
        // >       order.
        //
        // TODO: Sorting of animation events isn't done yet.

        // 7. Dispatch each of the events in events to dispatch at their corresponding
        // target using the order established in the previous step.
        for event in events.into_iter() {
            // We root the node here to ensure that sending this event doesn't
            // unroot it as a side-effect.
            let node = match self
                .rooted_animation_nodes
                .borrow()
                .get(&NoTrace(event.node))
            {
                Some(node) => DomRoot::from_ref(&**node),
                None => {
                    warn!("Tried to send an event for an unrooted node");
                    continue;
                },
            };

            let event_atom = match event.event_type {
                TransitionOrAnimationEventType::AnimationEnd => atom!("animationend"),
                TransitionOrAnimationEventType::AnimationStart => atom!("animationstart"),
                TransitionOrAnimationEventType::AnimationCancel => atom!("animationcancel"),
                TransitionOrAnimationEventType::AnimationIteration => atom!("animationiteration"),
                TransitionOrAnimationEventType::TransitionCancel => atom!("transitioncancel"),
                TransitionOrAnimationEventType::TransitionEnd => atom!("transitionend"),
                TransitionOrAnimationEventType::TransitionRun => atom!("transitionrun"),
                TransitionOrAnimationEventType::TransitionStart => atom!("transitionstart"),
            };
            let parent = EventInit {
                bubbles: true,
                cancelable: false,
                composed: false,
            };

            let property_or_animation_name =
                TracedDOMString::from(event.property_or_animation_name).root();
            let pseudo_element = event
                .pseudo_element
                .map_or_else(DOMString::new, |pseudo_element| {
                    DOMString::from(pseudo_element.to_css_string())
                });
            let elapsed_time = Finite::new(event.elapsed_time as f32).unwrap();
            let window = node.owner_window();

            if event.event_type.is_transition_event() {
                let event_init = TransitionEventInit {
                    parent,
                    propertyName: property_or_animation_name,
                    elapsedTime: elapsed_time,
                    pseudoElement: pseudo_element,
                };
                TransitionEvent::new(cx, &window, event_atom, &event_init)
                    .upcast::<Event>()
                    .fire(cx, node.upcast());
            } else {
                let event_init = AnimationEventInit {
                    parent,
                    animationName: property_or_animation_name,
                    elapsedTime: elapsed_time,
                    pseudoElement: pseudo_element,
                };
                AnimationEvent::new(cx, &window, event_atom, &event_init)
                    .upcast::<Event>()
                    .fire(cx, node.upcast());
            }
        }

        if self.pending_events.borrow().is_empty() {
            self.handle_animation_presence_or_pending_events_change(window);
        }
    }
}

/// The type of transition event to trigger. These are defined by
/// CSS Transitions § 6.1 and CSS Animations § 4.2
#[derive(Clone, Debug, Deserialize, JSTraceable, MallocSizeOf, Serialize)]
pub(crate) enum TransitionOrAnimationEventType {
    /// "The transitionrun event occurs when a transition is created (i.e., when it
    /// is added to the set of running transitions)."
    TransitionRun,
    /// "The transitionstart event occurs when a transition’s delay phase ends."
    TransitionStart,
    /// "The transitionend event occurs at the completion of the transition. In the
    /// case where a transition is removed before completion, such as if the
    /// transition-property is removed, then the event will not fire."
    TransitionEnd,
    /// "The transitioncancel event occurs when a transition is canceled."
    TransitionCancel,
    /// "The animationstart event occurs at the start of the animation. If there is
    /// an animation-delay then this event will fire once the delay period has expired."
    AnimationStart,
    /// "The animationiteration event occurs at the end of each iteration of an
    /// animation, except when an animationend event would fire at the same time."
    AnimationIteration,
    /// "The animationend event occurs when the animation finishes"
    AnimationEnd,
    /// "The animationcancel event occurs when the animation stops running in a way
    /// that does not fire an animationend event..."
    AnimationCancel,
}

impl TransitionOrAnimationEventType {
    /// Whether or not this event is a transition-related event.
    pub(crate) fn is_transition_event(&self) -> bool {
        match *self {
            Self::TransitionRun |
            Self::TransitionEnd |
            Self::TransitionCancel |
            Self::TransitionStart => true,
            Self::AnimationEnd |
            Self::AnimationIteration |
            Self::AnimationStart |
            Self::AnimationCancel => false,
        }
    }
}

#[derive(Deserialize, JSTraceable, MallocSizeOf, Serialize)]
/// A transition or animation event.
pub(crate) struct TransitionOrAnimationEvent {
    /// The pipeline id of the layout task that sent this message.
    #[no_trace]
    pub(crate) pipeline_id: PipelineId,
    /// The type of transition event this should trigger.
    pub(crate) event_type: TransitionOrAnimationEventType,
    /// The address of the node which owns this transition.
    #[no_trace]
    pub(crate) node: OpaqueNode,
    /// The pseudo element for this transition or animation, if applicable.
    #[no_trace]
    pub(crate) pseudo_element: Option<PseudoElement>,
    /// The name of the property that is transitioning (in the case of a transition)
    /// or the name of the animation (in the case of an animation).
    #[no_trace]
    pub(crate) property_or_animation_name: Atom,
    /// The elapsed time property to send with this transition event.
    pub(crate) elapsed_time: f64,
}

/// Inserts [opaque_node] into [rooted_nodes], if it isn't already present. This should be
/// called immediately after a restyle, to ensure that these addresses are still valid.
fn root_node_and_mark_as_having_animated(
    rooted_nodes: &mut FxHashMap<NoTrace<OpaqueNode>, Dom<Node>>,
    opaque_node: OpaqueNode,
) {
    #[expect(unsafe_code)]
    rooted_nodes.entry(NoTrace(opaque_node)).or_insert_with(|| {
        // SAFETY: This should be safe as this method is run directly after layout,
        // which should not remove any nodes.
        let address = UntrustedNodeAddress(opaque_node.0 as *const c_void);
        let node = unsafe { DomRoot::from_ref(&*from_untrusted_node_address(address)) };
        node.set_flag(NodeFlags::HAS_EVER_ANIMATED, true);
        node.as_traced()
    });
}
