/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido.

use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use dom_struct::dom_struct;
use js::context::{JSContext, NoGC};
use js::jsapi::{HandleValueArray, Heap, IsCallable, IsConstructor, JSObject};
use js::jsval::{JSVal, ObjectValue, UndefinedValue};
use js::panic::maybe_resume_unwind;
use js::rust::wrappers2::{
    Call, Construct1, JS_FreezeObject, JS_NewFloat32Array, JS_NewPlainObject, NewArrayObject,
};
use js::rust::{HandleObject, ToBoolean};
use js::typedarray::Float32Array;
use script_bindings::callback::{HasCallbackHolder, RootedCallback};
use script_bindings::cell::DomRefCell;
use script_bindings::interfaces::HasOrigin;
use script_bindings::js::JS_IsExceptionPending;
use script_bindings::settings_stack::run_a_script;
use servo_base::id::PipelineId;
use servo_constellation_traits::StructuredSerializedData;
use servo_media::audio::block::{Block, FRAMES_PER_BLOCK_USIZE};
use servo_media::audio::worklet_node::WorkletBlock;
use servo_url::{MutableOrigin, ServoUrl};

use crate::dom::audio::audioworklet::{AudioWorkletNodeId, AudioWorkletShared, ParamDescriptor};
use crate::dom::audio::audioworkletprocessor::AudioWorkletProcessor;
use crate::dom::bindings::codegen::Bindings::AudioParamBinding::AutomationRate;
use crate::dom::bindings::codegen::Bindings::AudioWorkletGlobalScopeBinding;
use crate::dom::bindings::codegen::Bindings::AudioWorkletGlobalScopeBinding::{
    AudioParamDescriptor, AudioWorkletGlobalScopeMethods,
};
use crate::dom::bindings::codegen::Bindings::VoidFunctionBinding::VoidFunction;
use crate::dom::bindings::conversions::{get_property, get_property_jsval, root_from_object};
use crate::dom::bindings::error::{
    Error, Fallible, error_info_from_pending_exception, throw_dom_exception,
};
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::num::Finite;
use crate::dom::bindings::root::{DomRoot, MutNullableDom};
use crate::dom::bindings::str::DOMString;
use crate::dom::bindings::structuredclone;
use crate::dom::bindings::trace::HashMapTracedValues;
use crate::dom::bindings::utils::set_dictionary_property;
use crate::dom::globalscope::GlobalScope;
use crate::dom::messageport::MessagePort;
use crate::dom::worklet::WorkletExecutor;
use crate::dom::workletglobalscope::{WorkletGlobalScope, WorkletGlobalScopeInit};
use crate::realms::enter_auto_realm;

type HeapObject = Box<Heap<*mut JSObject>>;

/// Los objetos que recibe `process()`. Se conservan de un bloque a otro mientras tengan la forma que
/// hace falta: crearlos cada vez daría trabajo a la recogida de basura en mitad del sonido.
#[derive(Default, JSTraceable, MallocSizeOf)]
struct Samples {
    /// Lo que ve la página: una lista de puertos con sus canales, o el objeto de los parámetros.
    #[ignore_malloc_size_of = "mozjs"]
    object: HeapObject,
    /// Los `Float32Array` que contiene, seguidos.
    #[ignore_malloc_size_of = "mozjs"]
    arrays: Vec<HeapObject>,
    /// Canales de cada puerto.
    ports: Vec<usize>,
}

impl Samples {
    fn array(&self, index: usize) -> Option<Float32Array> {
        Float32Array::from(self.arrays.get(index)?.get()).ok()
    }

    /// Si sirven para esos puertos y esas longitudes. La página puede haberse llevado la memoria.
    fn fit(&self, ports: &[usize], mut lengths: impl ExactSizeIterator<Item = usize>) -> bool {
        !self.object.get().is_null() &&
            self.ports == ports &&
            self.arrays.len() == lengths.len() &&
            (0..self.arrays.len()).all(|index| {
                self.array(index).map(|array| array.len()) == lengths.next()
            })
    }

    fn write(&self, no_gc: &NoGC, index: usize, samples: &[f32]) {
        if let Some(mut array) = self.array(index) &&
            let Some(array) = array.as_mut_slice_safe(no_gc)
        {
            array.copy_from_slice(samples);
        }
    }
}

/// Un procesador ya construido.
#[derive(JSTraceable, MallocSizeOf)]
struct Processor {
    #[ignore_malloc_size_of = "mozjs"]
    object: HeapObject,
    param_names: Vec<String>,
    inputs: Samples,
    outputs: Samples,
    params: Samples,
}

/// <https://webaudio.github.io/web-audio-api/#audioworkletglobalscope>
#[dom_struct]
pub(crate) struct AudioWorkletGlobalScope {
    worklet_global: WorkletGlobalScope,
    #[no_trace]
    #[ignore_malloc_size_of = "Arc"]
    shared: Arc<AudioWorkletShared>,
    /// <https://webaudio.github.io/web-audio-api/#node-name-to-processor-constructor-map>
    #[ignore_malloc_size_of = "mozjs"]
    constructors: DomRefCell<HashMapTracedValues<String, Box<Heap<JSVal>>>>,
    processors: DomRefCell<HashMapTracedValues<AudioWorkletNodeId, Processor>>,
    /// <https://webaudio.github.io/web-audio-api/#pending-processor-construction-data>
    pending_port: MutNullableDom<MessagePort>,
    current_frame: Cell<u64>,
}

impl AudioWorkletGlobalScope {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        cx: &mut JSContext,
        pipeline_id: PipelineId,
        base_url: ServoUrl,
        inherited_secure_context: Option<bool>,
        executor: WorkletExecutor,
        init: &WorkletGlobalScopeInit,
        closing: Arc<AtomicBool>,
    ) -> DomRoot<AudioWorkletGlobalScope> {
        let global = Box::new(AudioWorkletGlobalScope {
            worklet_global: WorkletGlobalScope::new_inherited(
                pipeline_id,
                base_url,
                inherited_secure_context,
                executor,
                init,
                closing,
            ),
            shared: init
                .audio
                .clone()
                .expect("AudioWorklet always shares its state"),
            constructors: Default::default(),
            processors: Default::default(),
            pending_port: Default::default(),
            current_frame: Cell::new(0),
        });
        AudioWorkletGlobalScopeBinding::Wrap::<crate::DomTypeHolder>(cx, &global.origin(), global)
    }

    pub(crate) fn take_pending_port(&self) -> Option<DomRoot<MessagePort>> {
        let port = self.pending_port.get();
        self.pending_port.set(None);
        port
    }

    pub(crate) fn remove_processor(&self, cx: &mut JSContext, node: AudioWorkletNodeId) {
        self.processors.safe_borrow_mut(cx.no_gc()).remove(&node);
    }

    /// La excepción pendiente acaba con el procesador, y se cuenta a la página.
    fn fail(&self, cx: &mut JSContext, node: AudioWorkletNodeId) {
        rooted!(&in(cx) let mut value = UndefinedValue());
        let error = error_info_from_pending_exception(cx, value.handle_mut()).unwrap_or_default();
        self.remove_processor(cx, node);
        self.worklet_global
            .report_audio_processor_error(node, error);
    }

    fn fail_with(&self, cx: &mut JSContext, node: AudioWorkletNodeId, error: Error) {
        throw_dom_exception(cx, self.upcast(), error);
        self.fail(cx, node);
    }

    /// <https://webaudio.github.io/web-audio-api/#AudioWorkletProcessor-instantiation>
    pub(crate) fn create_processor(
        &self,
        cx: &mut JSContext,
        node: AudioWorkletNodeId,
        name: &str,
        options: StructuredSerializedData,
        port: StructuredSerializedData,
    ) {
        let mut realm = enter_auto_realm(cx, self.upcast::<GlobalScope>());
        let cx = &mut realm.current_realm();
        if let Err(error) = self.construct(cx, node, name, options, port) {
            match error {
                Error::JSFailed => self.fail(cx, node),
                error => self.fail_with(cx, node, error),
            }
        }
        // El constructor puede no haber llegado a llamar a `super()`.
        self.pending_port.set(None);
    }

    #[expect(unsafe_code)]
    fn construct(
        &self,
        cx: &mut JSContext,
        node: AudioWorkletNodeId,
        name: &str,
        options: StructuredSerializedData,
        port: StructuredSerializedData,
    ) -> Fallible<()> {
        let global = self.upcast::<GlobalScope>();
        rooted!(&in(cx) let mut value = UndefinedValue());
        let ports = structuredclone::read(cx, global, port, value.handle_mut())?;
        self.pending_port.set(ports.first().map(|port| &**port));
        structuredclone::read(cx, global, options, value.handle_mut())?;

        rooted!(&in(cx) let mut constructor = UndefinedValue());
        match self.constructors.borrow().get(name) {
            Some(registered) => constructor.set(registered.get()),
            None => return Err(Error::NotSupported(None)),
        }
        rooted_vec!(let mut args);
        args.push(value.get());
        rooted!(&in(cx) let mut object = null_mut::<JSObject>());
        run_a_script::<crate::DomTypeHolder, _, _>(cx, global, |cx| {
            let args = HandleValueArray::from(&args);
            unsafe { Construct1(cx, constructor.handle(), &args, object.handle_mut()) };
            maybe_resume_unwind();
        });
        if JS_IsExceptionPending(cx) || object.is_null() {
            return Err(Error::JSFailed);
        }
        if unsafe { root_from_object::<AudioWorkletProcessor>(cx, object.get()) }.is_err() {
            return Err(Error::Type(
                c"The processor must extend AudioWorkletProcessor".to_owned(),
            ));
        }

        let param_names = self
            .shared
            .descriptors
            .lock()
            .unwrap()
            .get(name)
            .map(|params| params.iter().map(|param| param.name.clone()).collect())
            .unwrap_or_default();
        self.processors.safe_borrow_mut(cx.no_gc()).insert(
            node,
            Processor {
                object: Heap::boxed(object.get()),
                param_names,
                inputs: Default::default(),
                outputs: Default::default(),
                params: Default::default(),
            },
        );
        Ok(())
    }

    /// Crea una lista por puerto con un `Float32Array` por canal, todo congelado.
    #[expect(unsafe_code)]
    fn create_ports(cx: &mut JSContext, ports: Vec<usize>) -> Option<Samples> {
        rooted_vec!(let mut arrays);
        rooted_vec!(let mut lists);
        for channels in &ports {
            let first = arrays.len();
            for _ in 0..*channels {
                let array = unsafe { JS_NewFloat32Array(cx, FRAMES_PER_BLOCK_USIZE) };
                if array.is_null() {
                    return None;
                }
                arrays.push(ObjectValue(array));
            }
            let channels = HandleValueArray {
                length_: *channels,
                elements_: arrays[first..].as_ptr(),
            };
            lists.push(ObjectValue(frozen_array(cx, &channels)?));
        }
        let object = frozen_array(cx, &HandleValueArray::from(&lists))?;
        Some(Samples {
            object: Heap::boxed(object),
            arrays: arrays
                .iter()
                .map(|array| Heap::boxed(array.to_object()))
                .collect(),
            ports,
        })
    }

    /// Crea el objeto con un `Float32Array` por parámetro.
    #[expect(unsafe_code)]
    fn create_params(cx: &mut JSContext, names: &[String], values: &[Vec<f32>]) -> Option<Samples> {
        rooted_vec!(let mut arrays);
        rooted!(&in(cx) let object = unsafe { JS_NewPlainObject(cx) });
        if object.is_null() {
            return None;
        }
        for (name, values) in names.iter().zip(values) {
            let array = unsafe { JS_NewFloat32Array(cx, values.len()) };
            if array.is_null() {
                return None;
            }
            arrays.push(ObjectValue(array));
            rooted!(&in(cx) let value = ObjectValue(array));
            define_param(cx, object.handle(), name, value.handle())?;
        }
        if !unsafe { JS_FreezeObject(cx, object.handle()) } {
            return None;
        }
        Some(Samples {
            object: Heap::boxed(object.get()),
            arrays: arrays
                .iter()
                .map(|array| Heap::boxed(array.to_object()))
                .collect(),
            ports: Vec::new(),
        })
    }

    /// Deja listos los objetos que va a recibir `process()`. `None` si no hay procesador o memoria.
    fn prepare(
        &self,
        cx: &mut JSContext,
        node: AudioWorkletNodeId,
        block: &WorkletBlock,
    ) -> Option<()> {
        let channels = |blocks: &[Block]| -> Vec<usize> {
            blocks
                .iter()
                .map(|block| block.chan_count() as usize)
                .collect()
        };
        let whole_blocks = |ports: &[usize]| {
            std::iter::repeat_n(FRAMES_PER_BLOCK_USIZE, ports.iter().sum::<usize>())
        };
        let (inputs, outputs) = (channels(&block.inputs), channels(&block.outputs));
        let (inputs_fit, outputs_fit, params_fit, names) = {
            let processors = self.processors.borrow();
            let processor = processors.get(&node)?;
            (
                processor.inputs.fit(&inputs, whole_blocks(&inputs)),
                processor.outputs.fit(&outputs, whole_blocks(&outputs)),
                processor
                    .params
                    .fit(&[], block.params.iter().map(|values| values.len())),
                processor.param_names.clone(),
            )
        };
        if !inputs_fit {
            let samples = Self::create_ports(cx, inputs)?;
            let mut processors = self.processors.safe_borrow_mut(cx.no_gc());
            processors.get_mut(&node)?.inputs = samples;
        }
        if !outputs_fit {
            let samples = Self::create_ports(cx, outputs)?;
            let mut processors = self.processors.safe_borrow_mut(cx.no_gc());
            processors.get_mut(&node)?.outputs = samples;
        }
        if !params_fit {
            let samples = Self::create_params(cx, &names, &block.params)?;
            let mut processors = self.processors.safe_borrow_mut(cx.no_gc());
            processors.get_mut(&node)?.params = samples;
        }

        let processors = self.processors.borrow();
        let processor = processors.get(&node)?;
        let channels = block
            .inputs
            .iter()
            .flat_map(|input| (0..input.chan_count()).map(|channel| input.data_chan(channel)));
        for (index, samples) in channels.enumerate() {
            processor.inputs.write(cx.no_gc(), index, samples);
        }
        for index in 0..processor.outputs.arrays.len() {
            processor
                .outputs
                .write(cx.no_gc(), index, &[0.; FRAMES_PER_BLOCK_USIZE]);
        }
        for (index, values) in block.params.iter().enumerate() {
            processor.params.write(cx.no_gc(), index, values);
        }
        Some(())
    }

    /// Pasa un bloque por el procesador. `None` si no existe o acaba de fallar.
    ///
    /// <https://webaudio.github.io/web-audio-api/#rendering-loop>
    #[expect(unsafe_code)]
    pub(crate) fn process(
        &self,
        cx: &mut JSContext,
        node: AudioWorkletNodeId,
        mut block: WorkletBlock,
    ) -> Option<WorkletBlock> {
        self.current_frame.set(block.frame);
        let global = self.upcast::<GlobalScope>();
        let mut realm = enter_auto_realm(cx, global);
        let cx = &mut realm.current_realm();
        if self.prepare(cx, node, &block).is_none() {
            if JS_IsExceptionPending(cx) {
                self.fail(cx, node);
            }
            return None;
        }

        rooted!(&in(cx) let mut object = UndefinedValue());
        rooted_vec!(let mut args);
        {
            let processors = self.processors.borrow();
            let processor = processors.get(&node)?;
            object.set(ObjectValue(processor.object.get()));
            for samples in [&processor.inputs, &processor.outputs, &processor.params] {
                args.push(ObjectValue(samples.object.get()));
            }
        }

        rooted!(&in(cx) let mut result = UndefinedValue());
        let done = run_a_script::<crate::DomTypeHolder, _, _>(cx, global, |cx| {
            rooted!(&in(cx) let this = object.to_object());
            rooted!(&in(cx) let mut function = UndefinedValue());
            get_property_jsval(cx, this.handle(), c"process", function.handle_mut())?;
            if !function.is_object() || !unsafe { IsCallable(function.to_object()) } {
                return Err(Error::Type(c"process is not a function".to_owned()));
            }
            let args = HandleValueArray::from(&args);
            unsafe {
                Call(
                    cx,
                    object.handle(),
                    function.handle(),
                    &args,
                    result.handle_mut(),
                )
            };
            maybe_resume_unwind();
            Ok(())
        });
        match done {
            Err(Error::JSFailed) => {
                self.fail(cx, node);
                return None;
            },
            Err(error) => {
                self.fail_with(cx, node, error);
                return None;
            },
            Ok(()) if JS_IsExceptionPending(cx) => {
                self.fail(cx, node);
                return None;
            },
            Ok(()) => {},
        }
        block.is_active = unsafe { ToBoolean(result.handle()) };

        let processors = self.processors.borrow();
        let samples = &processors.get(&node)?.outputs;
        let mut index = 0;
        for output in &mut block.outputs {
            for channel in 0..output.chan_count() {
                // Si la página se ha llevado la memoria de un canal, ese canal calla.
                if let Some(array) = samples.array(index) &&
                    let Some(array) = array.as_slice_safe(cx.no_gc()) &&
                    array.len() == FRAMES_PER_BLOCK_USIZE
                {
                    output.data_chan_mut(channel).copy_from_slice(array);
                }
                index += 1;
            }
        }
        Some(block)
    }
}

#[expect(unsafe_code)]
fn frozen_array(cx: &mut JSContext, values: &HandleValueArray) -> Option<*mut JSObject> {
    rooted!(&in(cx) let array = unsafe { NewArrayObject(cx, values) });
    let is_frozen = !array.is_null() && unsafe { JS_FreezeObject(cx, array.handle()) };
    is_frozen.then(|| array.get())
}

fn define_param(
    cx: &mut JSContext,
    object: HandleObject,
    name: &str,
    value: js::rust::HandleValue,
) -> Option<()> {
    let name = std::ffi::CString::new(name).ok()?;
    set_dictionary_property(cx, object, &name, value).ok()
}

impl AudioWorkletGlobalScopeMethods<crate::DomTypeHolder> for AudioWorkletGlobalScope {
    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletglobalscope-registerprocessor>
    #[expect(unsafe_code)]
    fn RegisterProcessor(
        &self,
        cx: &mut JSContext,
        name: DOMString,
        constructor: RootedCallback<VoidFunction>,
    ) -> Fallible<()> {
        let name = String::from(name);
        rooted!(&in(cx) let object = constructor.callback_holder().get());

        // Steps 1-2.
        if name.is_empty() {
            return Err(Error::NotSupported(Some("The name is empty".into())));
        }
        if self.constructors.borrow().contains_key(&name) {
            return Err(Error::NotSupported(Some(format!(
                "'{name}' is already registered"
            ))));
        }
        // Step 3.
        if !unsafe { IsConstructor(object.get()) } {
            return Err(Error::Type(c"Not a constructor".to_owned()));
        }
        // Steps 4-5.
        rooted!(&in(cx) let mut prototype = UndefinedValue());
        get_property_jsval(cx, object.handle(), c"prototype", prototype.handle_mut())?;
        if !prototype.is_object() {
            return Err(Error::Type(c"The prototype is not an object".to_owned()));
        }
        // Steps 6-7.
        let descriptors: Vec<AudioParamDescriptor> =
            get_property(cx, object.handle(), c"parameterDescriptors", ())?.unwrap_or_default();
        let mut params: Vec<ParamDescriptor> = Vec::with_capacity(descriptors.len());
        for descriptor in descriptors {
            let param = ParamDescriptor {
                name: String::from(descriptor.name),
                default_value: *descriptor.defaultValue,
                min_value: *descriptor.minValue,
                max_value: *descriptor.maxValue,
                is_k_rate: descriptor.automationRate == AutomationRate::K_rate,
            };
            if params.iter().any(|other| other.name == param.name) {
                return Err(Error::NotSupported(Some(format!(
                    "The parameter '{}' is repeated",
                    param.name
                ))));
            }
            if !(param.min_value..=param.max_value).contains(&param.default_value) {
                return Err(Error::InvalidState(Some(format!(
                    "The default value of '{}' is out of range",
                    param.name
                ))));
            }
            params.push(param);
        }

        // Steps 8-9. La página ve los parámetros en cuanto se resuelve `addModule()`, que es después.
        self.constructors
            .safe_borrow_mut(cx.no_gc())
            .entry(name.clone())
            .or_default()
            .set(ObjectValue(object.get()));
        self.shared.descriptors.lock().unwrap().insert(name, params);
        Ok(())
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletglobalscope-currentframe>
    fn CurrentFrame(&self) -> u64 {
        self.current_frame.get()
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletglobalscope-currenttime>
    fn CurrentTime(&self) -> Finite<f64> {
        Finite::wrap(self.current_frame.get() as f64 / self.shared.sample_rate as f64)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletglobalscope-samplerate>
    fn SampleRate(&self) -> Finite<f32> {
        Finite::wrap(self.shared.sample_rate)
    }

    /// <https://webaudio.github.io/web-audio-api/#dom-audioworkletglobalscope-renderquantumsize>
    fn RenderQuantumSize(&self) -> u32 {
        FRAMES_PER_BLOCK_USIZE as u32
    }
}

impl HasOrigin for AudioWorkletGlobalScope {
    fn origin(&self) -> MutableOrigin {
        self.upcast::<WorkletGlobalScope>().origin()
    }
}
