/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido.

//! Sonido calculado por el código de la página en su propio hilo.
//!
//! Hay tres hilos: el de la página, con `AudioWorklet` y `AudioWorkletNode`; el que mezcla el
//! sonido, con el nodo del motor; y el del código, con `AudioWorkletGlobalScope`. El que mezcla
//! entrega cada bloque al del código con [`ProcessorHandle`] y espera la respuesta.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use dom_struct::dom_struct;
use js::context::JSContext;
use malloc_size_of::malloc_size_of_is_0;
use script_bindings::reflector::reflect_dom_object;
use servo_media::audio::worklet_node::{WorkletBlock, WorkletOutcome, WorkletProcessor};

use crate::dom::audio::audioworkletglobalscope::AudioWorkletGlobalScope;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::root::DomRoot;
use crate::dom::window::Window;
use crate::dom::worklet::{SingleWorkletTaskSender, SingleWorkletThread, Worklet, WorkletId};
use crate::dom::workletglobalscope::{WorkletGlobalScopeInit, WorkletGlobalScopeType};

/// Lo que se espera al código de la página antes de dejar un bloque en silencio. Es lo que hay
/// preparado por delante: con más, se cortaría también el resto del sonido.
const PATIENCE: Duration = Duration::from_millis(20);
/// Lo que se espera a una respuesta que ya llegó tarde: lo que dura un bloque.
const LATE_PATIENCE: Duration = Duration::from_millis(3);

/// Identifica un nodo, y su procesador, desde cualquiera de los hilos.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct AudioWorkletNodeId(u64);

malloc_size_of_is_0!(AudioWorkletNodeId);

impl AudioWorkletNodeId {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        AudioWorkletNodeId(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// <https://webaudio.github.io/web-audio-api/#audioparamdescriptor>
#[derive(Clone, Debug)]
pub(crate) struct ParamDescriptor {
    pub(crate) name: String,
    pub(crate) default_value: f32,
    pub(crate) min_value: f32,
    pub(crate) max_value: f32,
    pub(crate) is_k_rate: bool,
}

/// Lo que comparten la página y el hilo del código.
pub(crate) struct AudioWorkletShared {
    pub(crate) sample_rate: f32,
    /// <https://webaudio.github.io/web-audio-api/#node-name-to-parameter-descriptor-map>
    pub(crate) descriptors: Mutex<HashMap<String, Vec<ParamDescriptor>>>,
    /// Cómo mandar trabajo a ese hilo, si ya existe.
    tasks: OnceLock<SingleWorkletTaskSender>,
}

/// <https://webaudio.github.io/web-audio-api/#audioworklet>
#[dom_struct]
pub(crate) struct AudioWorklet {
    worklet: Worklet,
    #[no_trace]
    #[ignore_malloc_size_of = "Arc"]
    shared: Arc<AudioWorkletShared>,
}

impl AudioWorklet {
    pub(crate) fn new(
        cx: &mut JSContext,
        window: &Window,
        sample_rate: f32,
    ) -> DomRoot<AudioWorklet> {
        let shared = Arc::new(AudioWorkletShared {
            sample_rate,
            descriptors: Default::default(),
            tasks: OnceLock::new(),
        });
        let mut init: WorkletGlobalScopeInit = window.into();
        init.audio = Some(shared.clone());
        let shared_with_thread = shared.clone();
        let spawn = Box::new(move || {
            let thread = SingleWorkletThread::spawn(init);
            let _ = shared_with_thread.tasks.set(thread.task_sender());
            Rc::new(thread) as Rc<_>
        });
        reflect_dom_object(
            cx,
            Box::new(AudioWorklet {
                worklet: Worklet::new_inherited(window, WorkletGlobalScopeType::Audio, spawn),
                shared,
            }),
            window,
        )
    }

    /// Los parámetros del procesador con ese nombre, si alguien lo ha registrado.
    pub(crate) fn descriptors(&self, name: &str) -> Option<Vec<ParamDescriptor>> {
        self.shared.descriptors.lock().unwrap().get(name).cloned()
    }

    /// `None` si aún no se ha cargado ningún módulo.
    pub(crate) fn processor_handle(
        &self,
        node: AudioWorkletNodeId,
        is_offline: bool,
    ) -> Option<ProcessorHandle> {
        Some(ProcessorHandle {
            node,
            worklet: self.upcast::<Worklet>().worklet_id(),
            tasks: self.shared.tasks.get()?.clone(),
            is_offline,
            late: None,
        })
    }
}

/// El extremo del hilo que mezcla el sonido. Al soltarlo, el procesador desaparece.
pub(crate) struct ProcessorHandle {
    node: AudioWorkletNodeId,
    worklet: WorkletId,
    tasks: SingleWorkletTaskSender,
    /// Nadie está escuchando, así que se puede esperar lo que haga falta.
    is_offline: bool,
    /// La respuesta que no llegó a tiempo.
    late: Option<Receiver<Option<WorkletBlock>>>,
}

impl ProcessorHandle {
    /// `false` si el hilo del código ya ha terminado.
    pub(crate) fn run(
        &self,
        task: impl FnOnce(&mut JSContext, &AudioWorkletGlobalScope, AudioWorkletNodeId) + Send + 'static,
    ) -> bool {
        let node = self.node;
        self.tasks.send(self.worklet, move |cx, global| {
            let global = global
                .downcast::<AudioWorkletGlobalScope>()
                .expect("AudioWorklet tasks only run in an AudioWorkletGlobalScope");
            task(cx, global, node)
        })
    }
}

impl WorkletProcessor for ProcessorHandle {
    fn process(&mut self, block: WorkletBlock) -> WorkletOutcome {
        if let Some(answer) = self.late.take() {
            match answer.recv_timeout(LATE_PATIENCE) {
                Ok(Some(_)) => {},
                Err(RecvTimeoutError::Timeout) => {
                    self.late = Some(answer);
                    return WorkletOutcome::Late;
                },
                Ok(None) | Err(RecvTimeoutError::Disconnected) => return WorkletOutcome::Gone,
            }
        }

        // Un canal por bloque: si el hilo termina con la tarea pendiente, la espera también acaba.
        let (sender, answer) = bounded(1);
        let sent = self.run(move |cx, global, node| {
            let _ = sender.send(global.process(cx, node, block));
        });
        if !sent {
            return WorkletOutcome::Gone;
        }
        let patience = if self.is_offline {
            Duration::MAX
        } else {
            PATIENCE
        };
        match answer.recv_timeout(patience) {
            Ok(Some(block)) => WorkletOutcome::Done(block),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => WorkletOutcome::Gone,
            Err(RecvTimeoutError::Timeout) => {
                self.late = Some(answer);
                WorkletOutcome::Late
            },
        }
    }
}

impl Drop for ProcessorHandle {
    fn drop(&mut self) {
        self.run(|cx, global, node| global.remove_processor(cx, node));
    }
}
