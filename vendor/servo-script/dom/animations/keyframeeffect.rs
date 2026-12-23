/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::cell::Cell;
use std::ffi::CString;
use std::ops::ControlFlow;
use std::ptr::NonNull;
use std::sync::LazyLock;

use cssparser::{Parser, ToCss as _};
use dom_struct::dom_struct;
use js::context::JSContext;
use js::conversions::{
    ConversionResult, FromJSValConvertible, ToJSValConvertible, jsstr_to_string,
};
use js::gc::{HandleValue, RootedVec};
use js::jsapi::{Heap, JS_GetPropertyById, JSITER_OWNONLY, JSObject};
use js::jsval::{ObjectValue, UndefinedValue};
use js::rust::{
    ForOfIterationFailure, HandleObject, IdVector, IntoHandle, IntoMutableHandle, for_of,
};
use rustc_hash::FxHashMap;
use script_bindings::cell::DomRefCell;
use script_bindings::codegen::GenericBindings::KeyframeEffectBinding::{
    BaseKeyframe, CompositeOperation, CompositeOperationOrAuto,
};
use script_bindings::codegen::GenericBindings::CSSStyleDeclarationBinding::CSSStyleDeclarationMethods;
use script_bindings::codegen::GenericBindings::HTMLElementBinding::HTMLElementMethods;
use script_bindings::codegen::GenericBindings::SVGElementBinding::SVGElementMethods;
use script_bindings::codegen::GenericBindings::WindowBinding::WindowMethods;
use script_bindings::codegen::GenericBindings::AnimationEffectBinding::OptionalEffectTiming;
use script_bindings::codegen::GenericUnionTypes::{
    UnrestrictedDoubleOrKeyframeEffectOptions, UnrestrictedDoubleOrString,
};
use script_bindings::domstring::TracedDOMString;
use script_bindings::conversions::StringificationBehavior;
use script_bindings::error::{Error, Fallible};
use script_bindings::inheritance::Castable;
use script_bindings::js::{
    GetPropertyKeys, JS_DefineProperty, JS_IdToValue, JS_NewObject, PropertyFlags,
};
use script_bindings::num::Finite;
use script_bindings::reflector::reflect_dom_object_with_proto;
use script_bindings::root::DomRoot;
use script_bindings::str::DOMString;
use servo_arc::Arc as ServoArc;
use style::parser::ParserContext;
use style::properties::animated_properties::{AnimationValue, AnimationValueMap};
use style::properties::{CSSWideKeyword, ComputedValues, OwnedPropertyDeclarationId, PropertyDeclarationId};
use style::selector_parser::PseudoElement;
use style::shared_lock::StylesheetGuards;
use style::values::animated::{Animate, Procedure};
use style::values::computed::TimingFunction;
use style::values::generics::easing::TimingKeyword;
use style::properties::generated::PropertyDeclaration;
use style::properties::{
    Importance, LonghandId, NonCustomPropertyId, PropertyDeclarationBlock, PropertyId,
    SourcePropertyDeclaration,
};
use style::stylesheets::CssRuleType;
use style_traits::{CssWriter, ParsingMode, ToCss};

use crate::css::css::parser_context_for_document;
use crate::dom::Document;
use crate::dom::animation::Animation;
use crate::dom::animationeffect::{AnimationEffect, apply_easing, parse_easing};
use crate::dom::bindings::codegen::Bindings::KeyframeEffectBinding::{
    BaseComputedKeyframe, KeyframeEffectMethods,
};
use crate::dom::bindings::root::MutNullableDom;
use crate::dom::element::Element;
use crate::dom::html::htmlelement::HTMLElement;
use crate::dom::node::{FlatTreeParent, Node, NodeTraits};
use crate::dom::svg::svgelement::SVGElement;
use crate::dom::window::Window;
use crate::layout_dom::ServoDangerousStyleElement;

/// <https://drafts.csswg.org/web-animations-1/#keyframeeffect>
#[dom_struct]
pub(crate) struct KeyframeEffect {
    animationeffect: AnimationEffect,

    /// <https://drafts.csswg.org/web-animations-1/#effect-target-target-element>
    // FIXME: Store a target pseudo-selector
    // to fully match the concept of the effect target
    //
    // https://drafts.csswg.org/web-animations-1/#effect-target-target-pseudo-selector
    // https://drafts.csswg.org/web-animations-1/#keyframe-effect-effect-target.
    target_element: MutNullableDom<Element>,

    /// <https://drafts.csswg.org/web-animations-1/#keyframe>
    keyframes: DomRefCell<Vec<Keyframe>>,

    /// <https://drafts.csswg.org/web-animations-1/#effect-target-target-pseudo-selector>
    pseudo_element: DomRefCell<Option<TracedDOMString>>,

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-composite>
    composite: Cell<CompositeOperation>,

    /// Cambio local de Oxido: los fotogramas clave ya convertidos en valores que se pueden
    /// interpolar. Vacío hasta que el elemento tiene estilo.
    #[no_trace]
    #[ignore_malloc_size_of = "valores de estilo, pequeños"]
    resolved: DomRefCell<Option<Vec<AnimatedProperty>>>,
}

/// Un fotograma clave de una animación CSS.
pub(crate) struct CssKeyframe {
    pub(crate) offset: f64,
    pub(crate) easing: String,
    pub(crate) declarations: Vec<PropertyDeclaration>,
}

/// Una propiedad animada y sus valores a lo largo de la animación.
struct AnimatedProperty {
    id: OwnedPropertyDeclarationId,
    /// El valor que tendría el elemento sin la animación.
    base: AnimationValue,
    steps: Vec<Step>,
}

const LINEAR: TimingFunction = TimingFunction::Keyword(TimingKeyword::Linear);

struct Step {
    offset: f64,
    easing: TimingFunction,
    composite: CompositeOperation,
    value: AnimationValue,
}

impl KeyframeEffect {
    pub(crate) fn new_inherited(window: &Window) -> Self {
        Self {
            animationeffect: AnimationEffect::new_inherited(window),
            target_element: Default::default(),
            keyframes: Default::default(),
            pseudo_element: Default::default(),
            composite: Cell::new(CompositeOperation::Replace),
            resolved: Default::default(),
        }
    }

    fn new_with_proto(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
    ) -> DomRoot<Self> {
        reflect_dom_object_with_proto(cx, Box::new(Self::new_inherited(window)), window, proto)
    }


    /// El efecto de una animación CSS: los fotogramas clave vienen ya calculados del estilo.
    pub(crate) fn new_for_css(
        cx: &mut JSContext,
        window: &Window,
        target: &Element,
        pseudo_element: Option<PseudoElement>,
        keyframes: Vec<CssKeyframe>,
    ) -> DomRoot<Self> {
        let effect = Self::new_with_proto(cx, window, None);
        effect.target_element.set(Some(target));
        *effect.pseudo_element.borrow_mut() =
            pseudo_element.map(|pseudo| DOMString::from(pseudo.to_css_string()).traced());
        *effect.keyframes.borrow_mut() = keyframes
            .into_iter()
            .map(|keyframe| Keyframe {
                offset: Finite::new(keyframe.offset),
                computed_offset: keyframe.offset,
                easing_function: DOMString::from(keyframe.easing),
                composite: CompositeOperationOrAuto::Auto,
                declarations: keyframe
                    .declarations
                    .into_iter()
                    .map(|declaration| {
                        let property_id = match declaration.id() {
                            PropertyDeclarationId::Longhand(id) => PropertyId::NonCustom(id.into()),
                            PropertyDeclarationId::Custom(name) => PropertyId::Custom(name.clone()),
                        };
                        let mut block = PropertyDeclarationBlock::new();
                        block.push(declaration, Importance::Normal);
                        KeyframePropertyDeclaration { property_id, block }
                    })
                    .collect(),
            })
            .collect();
        effect
    }

    /// El elemento que se anima. Los pseudoelementos (`::before`…) aún no se admiten.
    pub(crate) fn target(&self) -> Option<DomRoot<Element>> {
        if self.pseudo_element.borrow().is_some() {
            return None;
        }
        self.target_element.get()
    }

    /// Falta algún valor inicial o final, que sale del estilo actual del elemento.
    fn has_implicit_keyframes(&self) -> bool {
        let keyframes = self.keyframes.borrow();
        let declares = |offset: f64, id: &PropertyId| {
            keyframes
                .iter()
                .filter(|keyframe| keyframe.computed_offset == offset)
                .flat_map(|keyframe| &keyframe.declarations)
                .any(|declaration| &declaration.property_id == id)
        };
        keyframes
            .iter()
            .flat_map(|keyframe| &keyframe.declarations)
            .any(|declaration| {
                !declares(0., &declaration.property_id) || !declares(1., &declaration.property_id)
            })
    }

    /// Convierte los fotogramas clave en valores que se pueden interpolar. Hace falta el
    /// estilo del elemento; con `flush` se calcula si no lo tiene al día.
    pub(crate) fn resolve(&self, cx: &mut JSContext, flush: bool) {
        if self.resolved.borrow().is_some() || self.keyframes.borrow().is_empty() {
            return;
        }
        let Some(target) = self.target() else {
            return;
        };
        let mut style = target.style_without_reflow();
        if flush && (style.is_none() || self.has_implicit_keyframes()) {
            style = target.style(cx);
        }
        let Some(style) = style else {
            return;
        };
        // `inherit` es el valor del padre, no el del propio elemento.
        let parent_style = match target.upcast::<Node>().parent_in_flat_tree(cx.no_gc()) {
            FlatTreeParent::Parent(parent) => parent
                .downcast::<Element>()
                .and_then(|parent| parent.style_without_reflow()),
            _ => None,
        };
        let resolved = self.resolve_with_style(&target, &style, parent_style.as_ref());
        *self.resolved.borrow_mut() = Some(resolved);
    }

    fn resolve_with_style(
        &self,
        target: &Element,
        base: &ServoArc<ComputedValues>,
        parent_style: Option<&ServoArc<ComputedValues>>,
    ) -> Vec<AnimatedProperty> {
        let document = target.owner_document();
        let window = document.window();
        let mut layout = window.layout_mut();
        let stylist = layout.stylist_mut();
        let locks = document.shared_style_locks();
        let author = locks.author.read();
        let ua_or_user = locks.ua_or_user.read();
        let guards = StylesheetGuards {
            author: &author,
            ua_or_user: &ua_or_user,
        };

        let inherits = |declaration: &PropertyDeclaration| {
            let id = declaration.id();
            match declaration.get_css_wide_keyword() {
                Some(CSSWideKeyword::Inherit) => true,
                Some(CSSWideKeyword::Unset) => {
                    id.as_longhand().is_some_and(|longhand| longhand.inherited())
                },
                _ => false,
            }
        };

        let mut properties: Vec<AnimatedProperty> = Vec::new();
        for keyframe in self.keyframes.borrow().iter() {
            let mut block = PropertyDeclarationBlock::new();
            for declaration in &keyframe.declarations {
                for value in declaration.block.declarations() {
                    block.push(value.to_physical(base.writing_mode), Importance::Normal);
                }
            }
            if block.is_empty() {
                continue;
            }
            let ids: Vec<(OwnedPropertyDeclarationId, bool)> = block
                .declarations()
                .iter()
                .map(|declaration| (declaration.id().to_owned(), inherits(declaration)))
                .collect();
            let style = stylist.compute_for_declarations::<ServoDangerousStyleElement<'_>>(
                &guards,
                base,
                ServoArc::new(locks.author.wrap(block)),
            );
            let easing = parse_easing(&document, &keyframe.easing_function.str())
                .map(|easing| easing.to_computed_value_without_context())
                .unwrap_or(LINEAR);
            let composite = match keyframe.composite {
                CompositeOperationOrAuto::Auto => self.composite.get(),
                CompositeOperationOrAuto::Replace => CompositeOperation::Replace,
                CompositeOperationOrAuto::Add => CompositeOperation::Add,
                CompositeOperationOrAuto::Accumulate => CompositeOperation::Accumulate,
            };
            for (id, inherits) in ids {
                let style = match parent_style {
                    Some(parent_style) if inherits => parent_style,
                    _ => &style,
                };
                let Some(value) = AnimationValue::from_computed_values(id.as_borrowed(), style)
                else {
                    continue;
                };
                let step = Step {
                    offset: keyframe.computed_offset,
                    easing: easing.clone(),
                    composite,
                    value,
                };
                if let Some(property) = properties.iter_mut().find(|property| property.id == id) {
                    property.steps.push(step);
                    continue;
                }
                let Some(base) = AnimationValue::from_computed_values(id.as_borrowed(), base)
                else {
                    continue;
                };
                properties.push(AnimatedProperty {
                    id,
                    base,
                    steps: vec![step],
                });
            }
        }

        // Lo que no se dice al principio o al final es el valor que ya tiene el elemento.
        for property in &mut properties {
            let implicit = |offset| Step {
                offset,
                easing: LINEAR,
                composite: CompositeOperation::Replace,
                value: property.base.clone(),
            };
            let first = property.steps.first().is_none_or(|step| step.offset != 0.);
            let last = property.steps.last().is_none_or(|step| step.offset != 1.);
            let (start, end) = (implicit(0.), implicit(1.));
            if first {
                property.steps.insert(0, start);
            }
            if last {
                property.steps.push(end);
            }
        }
        properties
    }

    /// Las propiedades que anima, para saber si otra animación la tapa por completo.
    pub(crate) fn animated_properties(&self) -> Vec<OwnedPropertyDeclarationId> {
        self.resolved
            .borrow()
            .iter()
            .flatten()
            .map(|property| property.id.clone())
            .collect()
    }

    /// Añade a `values` lo que vale cada propiedad en este momento de la animación.
    /// <https://drafts.csswg.org/web-animations-1/#the-effect-value-of-a-keyframe-animation-effect>
    pub(crate) fn sample(&self, animation: &Animation, values: &mut AnimationValueMap) {
        let effect = self.upcast::<AnimationEffect>();
        let Some((progress, _)) =
            effect.progress(animation.current_time(), animation.playback_rate())
        else {
            return;
        };
        let duration = effect.duration();
        for property in self.resolved.borrow().iter().flatten() {
            let steps = &property.steps;
            let from_index = steps[..steps.len() - 1]
                .iter()
                .rposition(|step| step.offset <= progress && step.offset < 1.)
                .unwrap_or(0);
            let (from, to) = (&steps[from_index], &steps[from_index + 1]);
            let length = to.offset - from.offset;
            let local = if length > 0. {
                (progress - from.offset) / length
            } else {
                (progress >= to.offset) as u8 as f64
            };
            let local = apply_easing(&from.easing, local, false, duration * length);

            let underlying = values.get(&property.id).unwrap_or(&property.base);
            let composed = |step: &Step| {
                let procedure = match step.composite {
                    CompositeOperation::Replace => return step.value.clone(),
                    CompositeOperation::Add => Procedure::Add,
                    CompositeOperation::Accumulate => Procedure::Accumulate { count: 1 },
                };
                underlying
                    .animate(&step.value, procedure)
                    .unwrap_or_else(|()| step.value.clone())
            };
            let (from, to) = (composed(from), composed(to));
            let value = from
                .animate(&to, Procedure::Interpolate { progress: local })
                .unwrap_or(if local < 0.5 { from } else { to });
            values.insert(property.id.clone(), value);
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animation-commitstyles>
    pub(crate) fn commit_styles(&self, cx: &mut JSContext, animation: &Animation) -> Fallible<()> {
        let Some(target) = self.target() else {
            return Ok(());
        };
        self.resolve(cx, true);
        let mut values = AnimationValueMap::default();
        self.sample(animation, &mut values);
        let style = if let Some(element) = target.downcast::<HTMLElement>() {
            element.Style(cx)
        } else if let Some(element) = target.downcast::<SVGElement>() {
            element.Style(cx)
        } else {
            return Ok(());
        };
        for value in values.values() {
            let mut text = String::new();
            if value.uncompute().to_css(&mut text).is_err() {
                continue;
            }
            style.SetProperty(
                cx,
                DOMString::from(value.id().name().into_owned()),
                DOMString::from(text),
                DOMString::new(),
            )?;
        }
        Ok(())
    }
}

impl KeyframeEffectMethods<crate::DomTypeHolder> for KeyframeEffect {
    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-keyframeeffect>
    fn Constructor(
        cx: &mut JSContext,
        window: &Window,
        proto: Option<HandleObject>,
        target: Option<&Element>,
        keyframes: *mut JSObject,
        options: UnrestrictedDoubleOrKeyframeEffectOptions,
    ) -> Fallible<DomRoot<KeyframeEffect>> {
        rooted!(&in(cx) let keyframes = keyframes);

        // Step 1. Create a new KeyframeEffect object, effect.
        let effect = KeyframeEffect::new_with_proto(cx, window, proto);

        // Step 2. Set the target element of effect to target.
        effect.target_element.set(target);

        // Step 3. Set the target pseudo-selector.
        // Step 4. Let timing input be the result corresponding to the first matching condition.
        // Step 6. Assign the composite property of effect.
        let timing = match &options {
            UnrestrictedDoubleOrKeyframeEffectOptions::UnrestrictedDouble(duration) => {
                OptionalEffectTiming {
                    delay: None,
                    direction: None,
                    duration: Some(UnrestrictedDoubleOrString::UnrestrictedDouble(*duration)),
                    easing: None,
                    endDelay: None,
                    fill: None,
                    iterationStart: None,
                    iterations: None,
                }
            },
            UnrestrictedDoubleOrKeyframeEffectOptions::KeyframeEffectOptions(options) => {
                effect.composite.set(options.composite);
                *effect.pseudo_element.borrow_mut() =
                    options.pseudoElement.clone().map(|pseudo| pseudo.traced());
                OptionalEffectTiming {
                    delay: Some(options.parent.delay),
                    direction: Some(options.parent.direction),
                    duration: Some(match &options.parent.duration {
                        UnrestrictedDoubleOrString::UnrestrictedDouble(duration) => {
                            UnrestrictedDoubleOrString::UnrestrictedDouble(*duration)
                        },
                        UnrestrictedDoubleOrString::String(duration) => {
                            UnrestrictedDoubleOrString::String(duration.clone())
                        },
                    }),
                    easing: Some(options.parent.easing.clone()),
                    endDelay: Some(options.parent.endDelay),
                    fill: Some(options.parent.fill),
                    iterationStart: Some(options.parent.iterationStart),
                    iterations: Some(options.parent.iterations),
                }
            },
        };

        // Step 5. Call the procedure to update the timing properties of an animation effect of
        // effect from timing input.
        effect
            .upcast::<AnimationEffect>()
            .update_the_timing_properties(&timing)?;

        // Step 7. Initialize the set of keyframes by performing the procedure defined for setKeyframes()
        // passing keyframes as the input.
        effect.SetKeyframes(cx, keyframes.get())?;

        Ok(effect)
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-target>
    fn GetTarget(&self) -> Option<DomRoot<Element>> {
        self.target_element.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-pseudoelement>
    fn GetPseudoElement(&self) -> Option<DOMString> {
        self.pseudo_element
            .borrow()
            .as_ref()
            .map(|pseudo| pseudo.clone().root())
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-composite>
    fn Composite(&self) -> CompositeOperation {
        self.composite.get()
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-composite>
    fn SetComposite(&self, cx: &mut JSContext, composite: CompositeOperation) {
        self.composite.set(composite);
        *self.resolved.borrow_mut() = None;
        if let Some(animation) = self.upcast::<AnimationEffect>().animation() {
            animation.take_effect_from_style(cx);
            animation.changed(cx, false);
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-getkeyframes>
    fn GetKeyframes(
        &self,
        cx: &mut JSContext,
        result: &mut RootedVec<'_, Box<Heap<*mut JSObject>>>,
    ) -> Fallible<()> {
        let window = self.upcast::<AnimationEffect>().window();

        // Step 1. Let result be an empty sequence of objects.
        debug_assert!(result.is_empty());

        // Step 2. Let keyframes be one of the following:
        // If this keyframe effect is associated with a CSSAnimation, and its keyframes have not been replaced
        // by a successful call to setKeyframes(),
        // the computed keyframes for this keyframe effect.
        // Otherwise,
        // the result of applying the procedure compute missing keyframe offsets to the keyframes for this keyframe effect.
        // TODO: We don't compute missing keyframe offsets yet. But that will likely happen in stylo, not here.
        let keyframes = self.keyframes.borrow();

        // Step 3. For each keyframe in keyframes perform the following steps:
        for keyframe in keyframes.iter() {
            // Step 3.1 Initialize a dictionary object, output keyframe, using the following definition:
            // TODO Step 3.2 Set the offset, computedOffset, easing, and composite members of output keyframe
            // to the respective keyframe offset, computed keyframe offset, keyframe-specific easing function,
            // and keyframe-specific composite operation values of keyframe.
            let base_keyframe = BaseComputedKeyframe {
                composite: keyframe.composite,
                offset: keyframe.offset,
                computedOffset: Finite::new(keyframe.computed_offset),
                easing: keyframe.easing_function.clone(),
            };
            rooted!(&in(cx) let mut output_keyframe = JS_NewObject(cx, None));
            base_keyframe.to_jsobject(cx, output_keyframe.handle_mut());

            // Step 3.3 For each animation property-value pair declaration in keyframe, perform the following steps:
            for property_value_pair in &keyframe.declarations {
                debug_assert!(property_value_pair.property_id.is_animatable());

                // Step 3.3.1 Let property name be the result of applying the animation property name to IDL attribute
                // name algorithm to the property name of declaration.
                let mut property_name = String::new();
                let mut writer = CssWriter::new(&mut property_name);
                if property_value_pair.property_id.to_css(&mut writer).is_err() {
                    continue;
                }
                let property_name = animation_property_name_to_idl_attribute_name(&property_name);

                // Step 3.3.2 Let IDL value be the result of serializing the property value of declaration
                // by passing declaration to the algorithm to serialize a CSS value [CSSOM].
                let mut value_string = String::new();
                let is_single_value_value_to_css = {
                    let mut layout = window.layout_mut();
                    property_value_pair.block.single_value_to_css(
                        &property_value_pair.property_id,
                        &mut value_string,
                        None,
                        layout.stylist_mut(),
                    )
                };
                if is_single_value_value_to_css.is_err() {
                    continue;
                }

                // Step 3.3.3 Let value be the result of converting IDL value to an ECMAScript String value.
                rooted!(&in(cx) let mut value = UndefinedValue());
                value_string.to_jsval(cx, value.handle_mut());

                // Step 3.3.4 Call the [[DefineOwnProperty]] internal method on output keyframe with property
                // name property name, Property Descriptor { [[Writable]]: true, [[Enumerable]]: true, [[Configurable]]:
                // true, [[Value]]: value } and Boolean flag false.
                let Ok(property_name) = CString::new(property_name) else {
                    continue;
                };

                let success = JS_DefineProperty(
                    cx,
                    output_keyframe.handle(),
                    &property_name,
                    value.handle(),
                    PropertyFlags::ENUMERABLE |
                        PropertyFlags::WRITABLE |
                        PropertyFlags::CONFIGURABLE,
                );
                if !success {
                    if cfg!(debug_assertions) {
                        unreachable!("Setting a property on output_keyframe should never fail");
                    }
                    return Err(Error::Operation(None));
                }
            }

            // Step 3.4 Append output keyframe to result.
            result.push(Heap::boxed(output_keyframe.get()))
        }

        // Step 4. Return result.
        Ok(())
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-keyframeeffect-setkeyframes>
    fn SetKeyframes(&self, cx: &mut JSContext, keyframes: *mut JSObject) -> Fallible<()> {
        // > This effect’s set of keyframes is replaced with the result of performing the procedure to
        // > process a keyframes argument. If that procedure throws an exception, this effect’s
        // > keyframes are not modified.
        let document = self.upcast::<AnimationEffect>().window().Document();
        let keyframes = process_a_keyframes_argument(cx, &document, keyframes)?;
        *self.keyframes.safe_borrow_mut(cx.no_gc()) = keyframes;
        *self.resolved.borrow_mut() = None;
        if let Some(animation) = self.upcast::<AnimationEffect>().animation() {
            animation.take_effect_from_style(cx);
            animation.changed(cx, false);
        }
        Ok(())
    }
}

/// <https://drafts.csswg.org/web-animations-1/#process-a-keyframes-argument>
fn process_a_keyframes_argument(
    cx: &mut JSContext,
    document: &Document,
    keyframes: *mut JSObject,
) -> Fallible<Vec<Keyframe>> {
    // Step 1. If object is null, return an empty sequence of keyframes.
    if keyframes.is_null() {
        return Ok(Vec::new());
    }

    // Step 3. Let method be the result of GetMethod(object, @@iterator).
    // Step 5. Perform the steps corresponding to the first matching condition below:
    rooted!(&in(cx) let iterable = ObjectValue(keyframes));
    let mut keyframes = Vec::new();
    let result = for_of(cx, iterable.handle(), |cx, iterator_element| {
        // Step 5.3.6 If Type(nextItem) is not Undefined, Null or Object, then throw a TypeError
        // and abort these steps.
        if !iterator_element.is_null_or_undefined() && !iterator_element.is_object() {
            return Err(ForOfIterationFailure::Other(Error::Type(
                c"Keyframe must be an object, null or undefined".to_owned(),
            )));
        }

        // Step 5.3.7 Append to processed keyframes the result of running the procedure to process a
        // keyframe-like object passing nextItem as the keyframe input with the allow lists flag set to false.
        keyframes.push(process_a_keyframe_like_object(
            cx,
            document,
            iterator_element,
        )?);

        Ok(ControlFlow::Continue(()))
    });
    match result {
        Ok(()) => {},
        Err(ForOfIterationFailure::ValueIsNotIterable) => {
            keyframes = process_property_indexed_keyframes(cx, document, iterable.handle())?;
        },
        Err(ForOfIterationFailure::JSFailed) => return Err(Error::JSFailed),
        Err(ForOfIterationFailure::Other(error)) => return Err(error),
    }

    // Step 6. If processed keyframes is not loosely sorted by offset, throw a TypeError.
    // Step 7. If there exist any keyframe whose offset is less than zero or greater than one,
    // throw a TypeError.
    let mut last_offset = 0.;
    for offset in keyframes.iter().filter_map(|keyframe| keyframe.offset) {
        if *offset < last_offset || *offset > 1. {
            return Err(Error::Type(
                c"Keyframe offsets must be between 0 and 1, in ascending order".to_owned(),
            ));
        }
        last_offset = *offset;
    }

    // Step 8. For each frame in processed keyframes, parse its easing.
    for keyframe in &mut keyframes {
        let Some(easing) = parse_easing(document, &keyframe.easing_function.str()) else {
            return Err(Error::Type(
                c"\"easing\" is not a valid timing function".to_owned(),
            ));
        };
        keyframe.easing_function =
            DOMString::from(easing.to_computed_value_without_context().to_css_string());
    }

    compute_missing_keyframe_offsets(&mut keyframes);
    Ok(keyframes)
}

/// <https://drafts.csswg.org/web-animations-1/#compute-missing-keyframe-offsets>
fn compute_missing_keyframe_offsets(keyframes: &mut [Keyframe]) {
    let count = keyframes.len();
    if count == 0 {
        return;
    }
    let mut offsets: Vec<Option<f64>> = keyframes
        .iter()
        .map(|keyframe| keyframe.offset.map(|offset| *offset))
        .collect();
    if count > 1 {
        offsets[0].get_or_insert(0.);
    }
    offsets[count - 1].get_or_insert(1.);
    let mut previous = 0;
    for index in 0..count {
        let Some(offset) = offsets[index] else {
            continue;
        };
        let start = offsets[previous].unwrap_or(0.);
        let gap = (index - previous) as f64;
        for missing in previous + 1..index {
            offsets[missing] = Some(start + (offset - start) * (missing - previous) as f64 / gap);
        }
        previous = index;
    }
    for (keyframe, offset) in keyframes.iter_mut().zip(offsets) {
        keyframe.computed_offset = offset.unwrap_or(0.);
    }
}

/// La forma `{ opacity: [0, 1], easing: 'ease' }`, el último caso del paso 5 de
/// <https://drafts.csswg.org/web-animations-1/#process-a-keyframes-argument>.
fn process_property_indexed_keyframes(
    cx: &mut JSContext,
    document: &Document,
    input: HandleValue,
) -> Fallible<Vec<Keyframe>> {
    rooted!(&in(cx) let object = input.to_object());
    let properties = get_property_declarations(cx, object.handle())?;
    let urlextradata = document.url().into_url().into();
    let mut parser_context = parser_context_for_document(
        document,
        CssRuleType::Style,
        ParsingMode::DEFAULT,
        &urlextradata,
    );

    let mut keyframes: Vec<Keyframe> = Vec::new();
    let (mut offsets, mut easings, mut composites) = (Vec::new(), Vec::new(), Vec::new());
    for (property, values) in properties {
        let property = match property {
            Property::Css(property) => property,
            Property::Offset => {
                offsets = values;
                continue;
            },
            Property::Easing => {
                easings = values;
                continue;
            },
            Property::Composite => {
                composites = values;
                continue;
            },
        };
        let count = values.len();
        for (index, value) in values.iter().enumerate() {
            let offset = if count == 1 {
                1.
            } else {
                index as f64 / (count - 1) as f64
            };
            let position = keyframes.partition_point(|other| other.computed_offset < offset);
            if keyframes
                .get(position)
                .is_none_or(|other| other.computed_offset != offset)
            {
                keyframes.insert(
                    position,
                    Keyframe {
                        offset: None,
                        computed_offset: offset,
                        easing_function: DOMString::from("linear"),
                        composite: CompositeOperationOrAuto::Auto,
                        declarations: Vec::new(),
                    },
                );
            }
            if let Some(declaration) =
                parse_single_property_declaration(&property, &value.str(), &mut parser_context)
            {
                keyframes[position].declarations.push(declaration);
            }
        }
    }

    for (index, keyframe) in keyframes.iter_mut().enumerate() {
        if let Some(offset) = offsets.get(index) {
            keyframe.offset = offset
                .str()
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(Finite::new);
        }
        if !easings.is_empty() {
            keyframe.easing_function = easings[index % easings.len()].clone();
        }
        if !composites.is_empty() {
            keyframe.composite = match &*composites[index % composites.len()].str() {
                "replace" => CompositeOperationOrAuto::Replace,
                "add" => CompositeOperationOrAuto::Add,
                "accumulate" => CompositeOperationOrAuto::Accumulate,
                _ => CompositeOperationOrAuto::Auto,
            };
        }
    }
    Ok(keyframes)
}

/// Lo que puede llevar un fotograma clave.
enum Property {
    Css(PropertyId),
    Offset,
    Easing,
    Composite,
}

/// Un valor suelto o una lista de ellos, como texto.
fn read_property_values(cx: &mut JSContext, value: HandleValue) -> Fallible<Vec<DOMString>> {
    if value.is_object() {
        let mut values = Vec::new();
        let result = for_of(cx, value, |cx, element| {
            values.push(to_dom_string(cx, element).map_err(ForOfIterationFailure::Other)?);
            Ok(ControlFlow::Continue(()))
        });
        match result {
            Ok(()) => return Ok(values),
            Err(ForOfIterationFailure::ValueIsNotIterable) => {},
            Err(ForOfIterationFailure::JSFailed) => return Err(Error::JSFailed),
            Err(ForOfIterationFailure::Other(error)) => return Err(error),
        }
    }
    Ok(vec![to_dom_string(cx, value)?])
}

fn to_dom_string(cx: &mut JSContext, value: HandleValue) -> Fallible<DOMString> {
    match DOMString::from_jsval(cx, value, StringificationBehavior::Default) {
        Ok(ConversionResult::Success(value)) => Ok(value),
        Ok(ConversionResult::Failure(message)) => Err(Error::Operation(
            message.to_str().ok().map(|message| message.to_owned()),
        )),
        Err(_) => Err(Error::JSFailed),
    }
}

/// <https://drafts.csswg.org/web-animations-1/#keyframe>
#[derive(JSTraceable, MallocSizeOf)]
struct Keyframe {
    offset: Option<Finite<f64>>,
    computed_offset: f64,
    easing_function: DOMString,
    composite: CompositeOperationOrAuto,
    declarations: Vec<KeyframePropertyDeclaration>,
}

#[derive(JSTraceable, MallocSizeOf)]
struct KeyframePropertyDeclaration {
    #[no_trace]
    property_id: PropertyId,
    /// The block is known to only contain declarations for `property_id`. There might
    /// be more than one value if `property_id` is a shorthand.
    #[no_trace]
    block: PropertyDeclarationBlock,
}

/// <https://drafts.csswg.org/web-animations-1/#process-a-keyframe-like-object>
fn process_a_keyframe_like_object(
    cx: &mut JSContext,
    document: &Document,
    keyframe_input: HandleValue,
) -> Fallible<Keyframe> {
    // Step 1. Run the procedure to convert an ECMAScript value to a dictionary type [WEBIDL] with keyframe input
    // as the ECMAScript value, and the dictionary type depending on the value of the allow lists flag as follows:
    // If allow lists is true,
    // Use the following dictionary type:
    //
    // dictionary BasePropertyIndexedKeyframe {
    //   (double? or sequence<double?>)                         offset = [];
    //   (DOMString or sequence<DOMString>)                     easing = [];
    //   (CompositeOperationOrAuto or sequence<CompositeOperationOrAuto>) composite = [];
    // };
    //
    // Otherwise,
    //     Use the following dictionary type:
    //
    //     dictionary BaseKeyframe {
    //       double?                  offset = null;
    //       DOMString                easing = "linear";
    //       CompositeOperationOrAuto composite = "auto";
    //     };
    //
    // Store the result of this procedure as keyframe output.
    //
    // Note: 'allow lists' is currently never true.
    // Use the following dictionary type:
    let Ok(keyframe_output) = BaseKeyframe::from_jsval(cx, keyframe_input, ()) else {
        return Err(Error::JSFailed);
    };
    let ConversionResult::Success(keyframe_output) = keyframe_output else {
        return Err(Error::Operation(None));
    };
    let mut keyframe_output = Keyframe {
        offset: keyframe_output.offset,
        computed_offset: 0.,
        easing_function: keyframe_output.easing,
        composite: keyframe_output.composite,
        declarations: Vec::new(),
    };

    // Step 2. If keyframe input is null or undefined, return keyframe output.
    if keyframe_input.is_null_or_undefined() {
        return Ok(keyframe_output);
    }

    // From Step 3 onwards our implementation diverges from the specification. The spec
    // wants us to build a list of animatable CSS properties and a list of properties on
    // the object, then compute the union between the two.
    //
    // Instead, we iterate over all properties on the object and then check if they correspond
    // to an animatable property.
    let urlextradata = document.url().into_url().into();
    let mut parser_context = parser_context_for_document(
        document,
        CssRuleType::Style,
        ParsingMode::DEFAULT,
        &urlextradata,
    );
    rooted!(&in(cx) let object = keyframe_input.to_object());

    // Steps 2 - 6 are in get_property_declarations
    keyframe_output.declarations = get_property_declarations(cx, object.handle())?
        .into_iter()
        .filter_map(|(property, values)| {
            let Property::Css(property) = property else {
                return None;
            };
            parse_single_property_declaration(&property, &values.first()?.str(), &mut parser_context)
        })
        .collect();

    // Step 7. Return keyframe output.
    Ok(keyframe_output)
}

/// Implements Step 2-6 of  <https://drafts.csswg.org/web-animations-1/#process-a-keyframe-like-object>.
#[expect(unsafe_code)]
fn get_property_declarations(
    cx: &mut JSContext,
    object: HandleObject,
) -> Fallible<Vec<(Property, Vec<DOMString>)>> {
    // The spec tells us to iterate over all animatable properties and see if they're defined
    // on the object. Instead we can iterate over the own properties of the object and see
    // if they're animated properties, that's easier.
    let mut ids = IdVector::new(cx);
    if !GetPropertyKeys(cx, object, JSITER_OWNONLY, ids.handle_mut()) {
        return Ok(Vec::new());
    }

    let mut declarations = Vec::with_capacity(ids.len());
    for id in ids.iter() {
        rooted!(&in(cx) let id = *id);

        // See if the id for the current property on the object represents a animatable CSS property.
        if !id.is_string() {
            continue;
        }
        rooted!(&in(cx) let mut key_value = UndefinedValue());
        if !JS_IdToValue(cx, id.handle().get(), key_value.handle_mut()) {
            continue;
        }
        rooted!(&in(cx) let js_string = key_value.to_string());
        let Some(js_string) = NonNull::new(js_string.get()) else {
            continue;
        };
        let property_name = unsafe { jsstr_to_string(cx, js_string) };

        let property = match &*property_name {
            "offset" => Property::Offset,
            "easing" => Property::Easing,
            "composite" => Property::Composite,
            name => match lookup_css_property_by_idl_attribute_name(name) {
                Some(property) => Property::Css(property),
                None => continue,
            },
        };

        // Step 6.1 Let raw value be the result of calling the [[Get]] internal method on keyframe input,
        // with property name as the property key and keyframe input as the receiver.
        // Step 6.2 Check the completion record of raw value.
        rooted!(&in(cx) let mut property_value = UndefinedValue());
        if !unsafe {
            JS_GetPropertyById(
                cx.raw_cx(),
                object.into_handle(),
                id.handle().into_handle(),
                property_value.handle_mut().into_handle_mut(),
            )
        } {
            continue;
        }

        // Step 6.3 Convert raw value to a DOMString or to a sequence of DOMStrings property values as follows:
        // If allow lists is true, [..] (Note: We don't implement "allow lists")
        // Otherwise,
        // Let property values be the result of converting raw value to a DOMString using the procedure
        // for converting an ECMAScript value to a DOMString [WEBIDL].
        let property_values = read_property_values(cx, property_value.handle())?;

        // Step 6.4 Calculate the normalized property name as the result of applying the IDL attribute name
        // to animation property name algorithm to property name.
        // Note: Due to the way our implementation differs from the spec (refer to the comment at
        // the top of this function), we already have the normalized property name.

        // Step 6.5 Add a property to keyframe output with normalized property name as the property name,
        // and property values as the property value.
        declarations.push((property, property_values));
    }

    Ok(declarations)
}

/// Parses `input` as a value for `property`, returning `None` on failure.
fn parse_single_property_declaration(
    property: &PropertyId,
    input: &str,
    parser_context: &mut ParserContext<'_>,
) -> Option<KeyframePropertyDeclaration> {
    let mut declaration = SourcePropertyDeclaration::default();
    let mut parser = Parser::new(input);

    // TODO: Consider reporting parse errors somewhere useful, like the devtools console.
    parser
        .parse_entirely(|parser| {
            PropertyDeclaration::parse_into(
                &mut declaration,
                property.clone(),
                parser_context,
                parser,
            )
        })
        .ok()?;

    let mut block = PropertyDeclarationBlock::new();
    block.extend(declaration.drain(), Importance::Normal);

    Some(KeyframePropertyDeclaration {
        property_id: property.clone(),
        block,
    })
}

/// This is the inverse of <https://drafts.csswg.org/web-animations-1/#animation-property-name-to-idl-attribute-name>.
fn lookup_css_property_by_idl_attribute_name(attribute_name: &str) -> Option<PropertyId> {
    // Step 1. If property follows the <custom-property-name> production, return property.
    if attribute_name.starts_with("--") {
        return PropertyId::parse_enabled_for_all_content(attribute_name).ok();
    }

    // Step 2. If property refers to the CSS float property, return the string "cssFloat".
    if attribute_name == "cssFloat" {
        return Some(PropertyId::NonCustom(LonghandId::Float.into()));
    }

    // Step 3. If property refers to the CSS offset property, return the string "cssOffset".
    // NOTE: "offset" is not supported yet.

    // Step 4. Otherwise, return the result of applying the CSS property to IDL attribute algorithm
    // [CSSOM] to property.
    static IDL_ATTRIBUTE_TO_ANIMATED_PROPERTY_LOOKUP_TABLE: LazyLock<
        FxHashMap<String, NonCustomPropertyId>,
    > = LazyLock::new(|| {
        log::debug!("Initializing map from IDL attribute names to CSS properties");

        NonCustomPropertyId::iter()
            .filter(|non_custom_property| non_custom_property.is_animatable())
            .filter(|non_custom_property| {
                non_custom_property
                    .to_property_id()
                    .enabled_for_all_content()
            })
            .map(|non_custom_property| {
                let idl_attribute_name =
                    animation_property_name_to_idl_attribute_name(non_custom_property.name());
                (idl_attribute_name, non_custom_property)
            })
            .collect()
    });
    IDL_ATTRIBUTE_TO_ANIMATED_PROPERTY_LOOKUP_TABLE
        .get(attribute_name)
        .map(|property| PropertyId::NonCustom(*property))
}

/// <https://drafts.csswg.org/web-animations-1/#animation-property-name-to-idl-attribute-name>
///
/// # Panics
/// Panics when the property name is empty or consists only of `-` characters.
/// In general it is assumed that `property_name` is a CSS property.
fn animation_property_name_to_idl_attribute_name(property_name: &str) -> String {
    match property_name {
        "float" => return "cssFloat".to_owned(),
        "offset" => return "cssOffset".to_owned(),
        name if name.starts_with("--") => return name.to_owned(),
        _ => {},
    }

    let mut idl_attribute_name = String::with_capacity(property_name.len());

    let mut chunks = property_name.split('-');
    let Some(first_chunk) = chunks.next() else {
        unreachable!("CSS property name should not consist only of dashes");
    };
    idl_attribute_name.push_str(first_chunk);
    for chunk in chunks {
        let mut characters = chunk.chars();
        let Some(to_capitalize) = characters.next() else {
            continue;
        };
        idl_attribute_name.push(to_capitalize.to_ascii_uppercase());
        idl_attribute_name.push_str(characters.as_str());
    }

    idl_attribute_name
}
