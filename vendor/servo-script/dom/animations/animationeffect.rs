/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use cssparser::Parser;
use js::context::JSContext;
use dom_struct::dom_struct;
use script_bindings::cell::DomRefCell;
use script_bindings::codegen::GenericBindings::AnimationEffectBinding::{
    AnimationEffectMethods, ComputedEffectTiming, EffectTiming, FillMode, OptionalEffectTiming,
    PlaybackDirection,
};
use script_bindings::codegen::GenericBindings::WindowBinding::WindowMethods;
use script_bindings::error::{Error, Fallible};
use script_bindings::num::Finite;
use script_bindings::reflector::Reflector;
use script_bindings::root::{Dom, DomRoot};
use script_bindings::str::DOMString;
use style::parser::Parse;
use style::stylesheets::CssRuleType;
use style::values::computed::TimingFunction as ComputedTimingFunction;
use style::values::generics::easing::{BeforeFlag, TimingKeyword};
use style::values::specified::TimingFunction;
use style_traits::{ParsingMode, ToCss};

use crate::css::css::parser_context_for_document;
use crate::dom::animation::Animation;
use crate::dom::bindings::root::MutNullableDom;
use crate::dom::document::Document;
use crate::dom::Window;
use crate::dom::bindings::codegen::UnionTypes::UnrestrictedDoubleOrString;

/// <https://drafts.csswg.org/web-animations-1/#animationeffect>
#[dom_struct]
pub(crate) struct AnimationEffect {
    reflector: Reflector,

    /// The window that this `AnimationEffect` was constructed in.
    window: Dom<Window>,

    specified_timing_properties: DomRefCell<SpecifiedTimingProperties>,

    /// Cambio local de Oxido: la animación que usa este efecto.
    animation: MutNullableDom<Animation>,
}

/// Cambio local de Oxido: lee una función de ritmo, como `ease-out`.
pub(crate) fn parse_easing(document: &Document, easing: &str) -> Option<TimingFunction> {
    let mut parser = Parser::new(easing);
    let urlextradata = document.url().into_url().into();
    let parser_context = parser_context_for_document(
        document,
        CssRuleType::Style,
        ParsingMode::DEFAULT,
        &urlextradata,
    );
    parser
        .parse_entirely(|parser| TimingFunction::parse(&parser_context, parser))
        .ok()
}

/// El valor de una función de ritmo en un punto.
pub(crate) fn apply_easing(
    easing: &ComputedTimingFunction,
    progress: f64,
    before: bool,
    duration_in_ms: f64,
) -> f64 {
    let flag = if before { BeforeFlag::Set } else { BeforeFlag::Unset };
    let epsilon = 1. / (200. * (duration_in_ms / 1000.).max(0.001));
    easing.calculate_output(progress, flag, epsilon)
}

#[derive(Clone, JSTraceable, MallocSizeOf)]
struct SpecifiedTimingProperties {
    /// <https://drafts.csswg.org/web-animations-1/#start-delay>
    start_delay: Finite<f64>,

    /// <https://drafts.csswg.org/web-animations-1/#end-delay>
    end_delay: Finite<f64>,

    /// <https://drafts.csswg.org/web-animations-1/#fill-mode>
    fill_mode: FillMode,

    /// <https://drafts.csswg.org/web-animations-1/#iteration-count>
    iteration_count: f64,

    /// <https://drafts.csswg.org/web-animations-1/#iteration-start>
    iteration_start: Finite<f64>,

    /// <https://drafts.csswg.org/web-animations-1/#iteration-duration>
    iteration_duration: IterationDurationOrAuto,

    /// <https://drafts.csswg.org/web-animations-1/#playback-direction>
    playback_direction: PlaybackDirection,

    /// <https://drafts.csswg.org/css-easing-2/#easing-function>
    #[no_trace]
    easing_function: TimingFunction,
}

impl AnimationEffect {
    pub(crate) fn new_inherited(window: &Window) -> Self {
        Self {
            reflector: Reflector::new(),
            window: Dom::from_ref(window),

            // The default values of the timing properties specified here don't matter.
            // There is no way to construct a AnimationEffect without subsequently initializing them,
            // even if they're not passed to the constructor.
            specified_timing_properties: DomRefCell::new(SpecifiedTimingProperties {
                start_delay: Default::default(),
                end_delay: Default::default(),
                fill_mode: FillMode::None,
                iteration_count: 1.,
                iteration_start: Default::default(),
                iteration_duration: IterationDurationOrAuto::Auto,
                playback_direction: PlaybackDirection::Normal,
                easing_function: TimingFunction::Keyword(TimingKeyword::Linear),
            }),
            animation: Default::default(),
        }
    }

    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    pub(crate) fn set_animation(&self, animation: Option<&Animation>) {
        self.animation.set(animation);
    }

    fn flush_style(&self, cx: &mut JSContext) {
        if let Some(animation) = self.animation() {
            animation.flush_style(cx);
        }
    }

    pub(crate) fn animation(&self) -> Option<DomRoot<Animation>> {
        self.animation.get()
    }

    /// Los tiempos de una animación CSS, en milisegundos, que salen del estilo.
    pub(crate) fn set_css_timing(&self, timing: &CssTiming) {
        let mut properties = self.specified_timing_properties.borrow_mut();
        properties.start_delay = Finite::wrap(timing.delay);
        properties.iteration_duration = IterationDurationOrAuto::Duration(timing.duration);
        properties.iteration_count = timing.iterations;
        properties.playback_direction = timing.direction;
        properties.fill_mode = timing.fill;
    }

    pub(crate) fn set_easing(&self, easing: &str) {
        if let Some(easing) = parse_easing(&self.window.Document(), easing) {
            self.specified_timing_properties
                .borrow_mut()
                .easing_function = easing;
        }
    }

    pub(crate) fn duration(&self) -> f64 {
        self.specified_timing_properties
            .borrow()
            .iteration_duration
            .computed_value()
    }

    /// <https://drafts.csswg.org/web-animations-1/#active-duration>
    fn active_duration(&self) -> f64 {
        let duration = self.duration();
        let iterations = self.specified_timing_properties.borrow().iteration_count;
        if duration == 0. || iterations == 0. {
            0.
        } else {
            duration * iterations
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#end-time>
    pub(crate) fn end_time(&self) -> f64 {
        let active = self.active_duration();
        let timing = self.specified_timing_properties.borrow();
        (*timing.start_delay + active + *timing.end_delay).max(0.)
    }

    /// <https://drafts.csswg.org/web-animations-1/#transformed-progress> y la vuelta por la
    /// que va. `None` si en ese momento el efecto no se aplica.
    pub(crate) fn progress(
        &self,
        local_time: Option<f64>,
        playback_rate: f64,
    ) -> Option<(f64, f64)> {
        let local = local_time?;
        let active_duration = self.active_duration();
        let end = self.end_time();
        let duration = self.duration();
        let timing = self.specified_timing_properties.borrow();
        let delay = *timing.start_delay;
        let before_active = delay.min(end).max(0.);
        let active_after = (delay + active_duration).min(end).max(0.);
        let before = local < before_active || (playback_rate < 0. && local == before_active);
        let after =
            !before && (local > active_after || (playback_rate >= 0. && local == active_after));

        let active_time = if before {
            if !matches!(timing.fill_mode, FillMode::Backwards | FillMode::Both) {
                return None;
            }
            (local - delay).max(0.)
        } else if after {
            if !matches!(timing.fill_mode, FillMode::Forwards | FillMode::Both) {
                return None;
            }
            (local - delay).min(active_duration).max(0.)
        } else {
            local - delay
        };

        let iterations = timing.iteration_count;
        let overall = *timing.iteration_start +
            if duration == 0. {
                if before { 0. } else { iterations }
            } else {
                active_time / duration
            };
        let mut simple = if overall.is_infinite() {
            *timing.iteration_start % 1.
        } else {
            overall % 1.
        };
        if simple == 0. && !before && active_time == active_duration && iterations != 0. {
            simple = 1.;
        }
        let iteration = if after && iterations.is_infinite() {
            f64::INFINITY
        } else if simple == 1. {
            overall.floor() - 1.
        } else {
            overall.floor()
        };
        let reversed = match timing.playback_direction {
            PlaybackDirection::Normal => false,
            PlaybackDirection::Reverse => true,
            PlaybackDirection::Alternate => iteration % 2. == 1.,
            PlaybackDirection::Alternate_reverse => iteration % 2. != 1.,
        };
        let directed = if reversed { 1. - simple } else { simple };
        let easing = timing.easing_function.to_computed_value_without_context();
        let before_flag = (before && !reversed) || (after && reversed);
        Some((
            apply_easing(&easing, directed, before_flag, duration),
            iteration,
        ))
    }

    /// <https://drafts.csswg.org/web-animations-1/#update-the-timing-properties-of-an-animation-effect>
    pub(crate) fn update_the_timing_properties(
        &self,
        input: &OptionalEffectTiming,
    ) -> Fallible<()> {
        // Step 1. If the iterationStart member of input exists and is less than zero,
        // throw a TypeError and abort this procedure.
        if input
            .iterationStart
            .is_some_and(|iteration_start| *iteration_start < 0.0)
        {
            return Err(Error::Type(
                c"Negative values for iterationStart are not allowed".to_owned(),
            ));
        }

        // Step 2. If the iterations member of input exists, and is less than zero or is the value NaN,
        // throw a TypeError and abort this procedure.
        if input
            .iterations
            .is_some_and(|iterations| iterations < 0.0 || iterations.is_nan())
        {
            return Err(Error::Type(
                c"\"iterations\" must be a positive number".to_owned(),
            ));
        }

        // Step 3. If the duration member of input exists, and is less than zero, is the value NaN,
        // or is a string other than the lowercase auto, throw a TypeError and abort this procedure.
        let Ok(duration) = input
            .duration
            .as_ref()
            .map(|duration| match duration {
                UnrestrictedDoubleOrString::UnrestrictedDouble(double) => {
                    if *double < 0.0 || double.is_nan() {
                        Err(())
                    } else {
                        Ok(IterationDurationOrAuto::Duration(*double))
                    }
                },
                UnrestrictedDoubleOrString::String(string) => {
                    if string == "auto" {
                        Ok(IterationDurationOrAuto::Auto)
                    } else {
                        Err(())
                    }
                },
            })
            .transpose()
        else {
            return Err(Error::Type(
                c"\"duration\" must be a positive number".to_owned(),
            ));
        };

        // Step 4. If the easing member of input exists but cannot be parsed using the <easing-function> production [CSS-EASING-1],
        // throw a TypeError and abort this procedure.
        let Ok(easing) = input
            .easing
            .as_ref()
            .map(|easing| {
                parse_easing(&self.window.Document(), &easing.str()).ok_or(())
            })
            .transpose()
        else {
            return Err(Error::Type(
                c"\"easing\" is not a valid timing function".to_owned(),
            ));
        };

        // Step 5. Assign each member that exists in input to the corresponding timing property of effect as follows:
        // delay → start delay
        let mut specified_timing_properties = self.specified_timing_properties.borrow_mut();
        if let Some(start_delay) = input.delay {
            specified_timing_properties.start_delay = start_delay;
        }

        // endDelay → end delay
        if let Some(end_delay) = input.endDelay {
            specified_timing_properties.end_delay = end_delay;
        }

        // fill → fill mode
        if let Some(fill) = input.fill {
            specified_timing_properties.fill_mode = fill;
        }

        // iterationStart → iteration start
        if let Some(iteration_start) = input.iterationStart {
            specified_timing_properties.iteration_start = iteration_start;
        }

        // iterations → iteration count
        if let Some(iterations) = input.iterations {
            specified_timing_properties.iteration_count = iterations;
        }

        // duration → iteration duration
        if let Some(duration) = duration {
            specified_timing_properties.iteration_duration = duration;
        }

        // direction → playback direction
        if let Some(direction) = input.direction {
            specified_timing_properties.playback_direction = direction;
        }

        // easing → easing function
        if let Some(easing) = easing {
            specified_timing_properties.easing_function = easing;
        }
        Ok(())
    }
}

/// Los tiempos de una animación CSS, en milisegundos.
pub(crate) struct CssTiming {
    pub(crate) delay: f64,
    pub(crate) duration: f64,
    pub(crate) iterations: f64,
    pub(crate) direction: PlaybackDirection,
    pub(crate) fill: FillMode,
}

impl AnimationEffectMethods<crate::DomTypeHolder> for AnimationEffect {
    /// <https://drafts.csswg.org/web-animations-1/#dom-animationeffect-gettiming>
    fn GetTiming(&self, cx: &mut JSContext) -> EffectTiming {
        self.flush_style(cx);
        // > Returns the specified timing properties for this animation effect.
        let specified_timing_properties = self.specified_timing_properties.borrow();
        EffectTiming {
            delay: specified_timing_properties.start_delay,
            direction: specified_timing_properties.playback_direction,
            duration: specified_timing_properties.iteration_duration.into(),
            easing: specified_timing_properties
                .easing_function
                .to_css_string()
                .into(),
            endDelay: specified_timing_properties.end_delay,
            fill: specified_timing_properties.fill_mode,
            iterationStart: specified_timing_properties.iteration_start,
            iterations: specified_timing_properties.iteration_count,
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animationeffect-getcomputedtiming>
    fn GetComputedTiming(&self, cx: &mut JSContext) -> ComputedEffectTiming {
        self.flush_style(cx);
        // > Returns the calculated timing properties for this animation effect.
        let end_time = self.end_time();
        let active_duration = self.active_duration();
        let local_time = self.animation.get().and_then(|animation| animation.current_time());
        let rate = self.animation.get().map_or(1., |animation| animation.playback_rate());
        let progress = self.progress(local_time, rate);
        let specified_timing_properties = self.specified_timing_properties.borrow();

        // > while getTiming() can return the string auto, getComputedTiming() must return a number
        // > corresponding to the calculated value of the iteration duration as defined in the description
        // > of the duration member of the EffectTiming interface.
        // > In this level of the specification, that simply means that an auto value is replaced by zero.
        let computed_duration = specified_timing_properties
            .iteration_duration
            .computed_value();

        // > likewise, while getTiming() can return the string auto, getComputedTiming() must return the
        // > specific FillMode used for timing calculations as defined in the description of the fill
        // > member of the EffectTiming interface.
        // > In this level of the specification, that simply means that an auto value is replaced by the none FillMode.
        let computed_fill_mode = if specified_timing_properties.fill_mode == FillMode::Auto {
            FillMode::None
        } else {
            specified_timing_properties.fill_mode
        };

        ComputedEffectTiming {
            parent: EffectTiming {
                delay: specified_timing_properties.start_delay,
                direction: specified_timing_properties.playback_direction,
                duration: UnrestrictedDoubleOrString::UnrestrictedDouble(computed_duration),
                easing: specified_timing_properties
                    .easing_function
                    .to_css_string()
                    .into(),
                endDelay: specified_timing_properties.end_delay,
                fill: computed_fill_mode,
                iterationStart: specified_timing_properties.iteration_start,
                iterations: specified_timing_properties.iteration_count,
            },
            endTime: Some(end_time),
            activeDuration: Some(active_duration),
            localTime: Some(local_time.and_then(Finite::new)),
            progress: Some(progress.and_then(|(progress, _)| Finite::new(progress))),
            currentIteration: Some(progress.map(|(_, iteration)| iteration)),
        }
    }

    /// <https://drafts.csswg.org/web-animations-1/#dom-animationeffect-updatetiming>
    fn UpdateTiming(&self, cx: &mut JSContext, timing: &OptionalEffectTiming) -> Fallible<()> {
        // > Updates the specified timing properties of this animation effect by performing the procedure
        // > to update the timing properties of an animation effect passing the timing parameter as input.
        self.update_the_timing_properties(timing)?;
        if let Some(animation) = self.animation() {
            animation.take_effect_from_style(cx);
            animation.changed(cx, false);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, JSTraceable, MallocSizeOf)]
enum IterationDurationOrAuto {
    Duration(f64),
    Auto,
}

impl IterationDurationOrAuto {
    fn computed_value(&self) -> f64 {
        match self {
            IterationDurationOrAuto::Auto => 0.0,
            IterationDurationOrAuto::Duration(double) => *double,
        }
    }
}

impl From<IterationDurationOrAuto> for UnrestrictedDoubleOrString {
    fn from(value: IterationDurationOrAuto) -> Self {
        match value {
            IterationDurationOrAuto::Auto => {
                UnrestrictedDoubleOrString::String(DOMString::from_static("auto"))
            },
            IterationDurationOrAuto::Duration(double) => {
                UnrestrictedDoubleOrString::UnrestrictedDouble(double)
            },
        }
    }
}
