/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: tareas con prioridad: <https://wicg.github.io/scheduling-apis/>

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ptr;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dom_struct::dom_struct;
use js::context::JSContext;
use js::jsval::UndefinedValue;
use script_bindings::callback::{RootedCallback, TracedCallback};
use script_bindings::cell::DomRefCell;
use script_bindings::reflector::{Reflector, reflect_weak_referenceable_dom_object_with_proto};
use script_bindings::weakref::WeakRef;

use crate::dom::abortsignal::{AbortAlgorithm, AbortSignal};
use crate::dom::bindings::callback::ExceptionHandling;
use crate::dom::bindings::codegen::Bindings::SchedulerBinding::{
    SchedulerMethods, SchedulerPostTaskCallback, SchedulerPostTaskOptions, TaskPriority,
};
use crate::dom::bindings::codegen::Bindings::WindowBinding::WindowMethods;
use crate::dom::bindings::error::Error;
use crate::dom::bindings::inheritance::Castable;
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::{Dom, DomRoot};
use crate::dom::bindings::str::DOMString;
use crate::dom::globalscope::GlobalScope;
use crate::dom::promise::{Promise, RootedPromise, TracedPromise};
use crate::dom::schedulingstate::SchedulingState;
use crate::dom::tasksignal::TaskSignal;
use crate::dom::window::Window;
use crate::realms::enter_auto_realm;

/// Desde aquí, una tarea pasa por delante de los temporizadores que ya tocan: es lo que la norma
/// sugiere para lo urgente y para lo que sigue tras un `yield()`.
const URGENT: u8 = 3;
/// Lo más que se adelantan seguidas esas tareas, para que un `yield()` sin fin no pare los
/// temporizadores ni la página.
const URGENT_PERIOD: Duration = Duration::from_millis(8);
/// La espera más larga que se acepta, unos 35 años: más no cabe en el reloj del sistema.
const MAX_DELAY: u64 = 1 << 40;

thread_local! {
    /// Los `scheduler` de este bucle de eventos: la siguiente tarea es la mejor de todos.
    static SCHEDULERS: RefCell<Vec<WeakRef<Scheduler>>> = const { RefCell::new(Vec::new()) };
    /// <https://wicg.github.io/scheduling-apis/#event-loop-next-enqueue-order>
    static NEXT_ORDER: Cell<u64> = const { Cell::new(1) };
}

/// Lo que hace una tarea.
#[derive(JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
enum Steps {
    PostTask {
        callback: TracedCallback<SchedulerPostTaskCallback>,
        priority: TaskPriority,
        priority_source: Option<Dom<TaskSignal>>,
    },
    Continuation,
}

/// Una tarea con su <https://wicg.github.io/scheduling-apis/#task-handle>.
#[derive(JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct ScheduledTask {
    id: u64,
    /// <https://wicg.github.io/scheduling-apis/#scheduler-task-enqueue-order>
    order: u64,
    result: TracedPromise,
    signal: Option<Dom<AbortSignal>>,
    steps: Steps,
}

impl js::gc::Rootable for ScheduledTask {}

/// <https://wicg.github.io/scheduling-apis/#scheduler-task-queue>
#[derive(JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
struct SchedulerTaskQueue {
    /// La prioridad de una cola fija; las demás la leen de su señal.
    priority: TaskPriority,
    priority_source: Option<Dom<TaskSignal>>,
    is_continuation: bool,
    tasks: VecDeque<ScheduledTask>,
}

impl SchedulerTaskQueue {
    /// <https://wicg.github.io/scheduling-apis/#scheduler-task-queue-effective-priority>
    fn effective_priority(&self) -> u8 {
        let priority = self
            .priority_source
            .as_ref()
            .map_or(self.priority, |signal| signal.priority());
        let priority = match priority {
            TaskPriority::Background => 0,
            TaskPriority::User_visible => 2,
            TaskPriority::User_blocking => 4,
        };
        priority + u8::from(self.is_continuation)
    }
}

/// <https://wicg.github.io/scheduling-apis/#sec-scheduler>
#[dom_struct]
pub(crate) struct Scheduler {
    reflector_: Reflector,
    /// Las colas que tienen algo. Son pocas: seis fijas y dos por cada señal en uso.
    queues: DomRefCell<Vec<SchedulerTaskQueue>>,
    /// Las tareas que esperan a que pase su `delay`.
    delayed: DomRefCell<Vec<ScheduledTask>>,
    /// Si el bucle de eventos ya tiene un aviso nuestro.
    turn_requested: Cell<bool>,
}

impl Scheduler {
    pub(crate) fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<Scheduler> {
        let scheduler = reflect_weak_referenceable_dom_object_with_proto(
            cx,
            Rc::new(Scheduler {
                reflector_: Reflector::new(),
                queues: Default::default(),
                delayed: Default::default(),
                turn_requested: Default::default(),
            }),
            global,
            None,
        );
        SCHEDULERS.with_borrow_mut(|schedulers| {
            schedulers.retain(|scheduler| scheduler.is_alive());
            schedulers.push(WeakRef::new(&*scheduler));
        });
        scheduler
    }

    /// Un número que no se repite en este bucle de eventos, y siempre mayor que el anterior.
    fn next_order() -> u64 {
        NEXT_ORDER.replace(NEXT_ORDER.get() + 1)
    }

    /// <https://wicg.github.io/scheduling-apis/#select-the-scheduler-task-queue>
    /// <https://wicg.github.io/scheduling-apis/#schedule-a-task-to-invoke-an-algorithm>
    fn enqueue(
        &self,
        mut task: ScheduledTask,
        priority: TaskPriority,
        priority_source: Option<&TaskSignal>,
        is_continuation: bool,
    ) {
        task.order = Self::next_order();
        // Una señal que ya no puede cambiar vale lo mismo que su prioridad.
        let priority = priority_source.map_or(priority, |signal| signal.priority());
        let priority_source = priority_source.filter(|signal| !signal.has_fixed_priority());
        {
            let mut queues = self.queues.borrow_mut();
            let queue = queues.iter_mut().find(|queue| {
                queue.is_continuation == is_continuation &&
                    match (&queue.priority_source, priority_source) {
                        (Some(a), Some(b)) => ptr::eq(&**a, b),
                        (None, None) => queue.priority == priority,
                        _ => false,
                    }
            });
            match queue {
                Some(queue) => queue.tasks.push_back(task),
                None => queues.push(SchedulerTaskQueue {
                    priority,
                    priority_source: priority_source.map(Dom::from_ref),
                    is_continuation,
                    tasks: VecDeque::from([task]),
                }),
            }
        }
        self.request_turn();
    }

    /// Pide al bucle de eventos un turno para la mejor tarea que haya entonces. Basta con uno a la
    /// vez: al usarlo se pide otro si queda trabajo.
    fn request_turn(&self) {
        if self.turn_requested.replace(true) {
            return;
        }
        let this = Trusted::new(self);
        self.global()
            .task_manager()
            .posted_task_source()
            .queue(task!(run_posted_task: move |cx| {
                let this = this.root();
                this.turn_requested.set(false);
                Scheduler::run_next_task(cx, 0);
                if !this.queues.borrow().is_empty() {
                    this.request_turn();
                }
            }));
    }

    /// Si su página está abierta: ni quitada ni guardada en el historial.
    fn is_fully_active(&self) -> bool {
        self.global()
            .downcast::<Window>()
            .is_none_or(|window| window.Document().is_fully_active())
    }

    /// Si sus tareas se pueden ejecutar ahora.
    fn is_runnable(&self) -> bool {
        self.global().can_continue_running() && self.is_fully_active()
    }

    /// Ejecuta la siguiente tarea de todas las páginas de este bucle de eventos: la más antigua
    /// entre las de mayor prioridad. Devuelve si había alguna con esa prioridad por lo menos.
    ///
    /// <https://wicg.github.io/scheduling-apis/#select-the-next-scheduler-task-queue-from-all-schedulers>
    fn run_next_task(cx: &mut JSContext, least_priority: u8) -> bool {
        let schedulers: Vec<DomRoot<Scheduler>> = SCHEDULERS.with_borrow(|schedulers| {
            schedulers
                .iter()
                .filter_map(WeakRef::root)
                .filter(|scheduler| !scheduler.queues.borrow().is_empty())
                .collect()
        });
        let mut best: Option<(u8, u64, &Scheduler, usize)> = None;
        for scheduler in schedulers
            .iter()
            .filter(|scheduler| scheduler.is_runnable())
        {
            for (index, queue) in scheduler.queues.borrow().iter().enumerate() {
                let Some(task) = queue.tasks.front() else {
                    continue;
                };
                let priority = queue.effective_priority();
                if priority >= least_priority &&
                    best.is_none_or(|(best_priority, best_order, ..)| {
                        priority > best_priority ||
                            (priority == best_priority && task.order < best_order)
                    })
                {
                    best = Some((priority, task.order, scheduler, index));
                }
            }
        }
        let Some((_, _, scheduler, index)) = best else {
            return false;
        };
        scheduler.run_first_task(cx, index);
        true
    }

    /// Ejecuta lo urgente que haya quedado pendiente, entre un temporizador y el siguiente.
    pub(crate) fn run_urgent_tasks(cx: &mut JSContext) {
        if SCHEDULERS.with_borrow(|schedulers| schedulers.is_empty()) {
            return;
        }
        let start = Instant::now();
        while Self::run_next_task(cx, URGENT) && start.elapsed() < URGENT_PERIOD {}
    }

    /// Los pasos de una tarea, y después los de
    /// <https://wicg.github.io/scheduling-apis/#task-handle-task-complete-steps>.
    fn run_first_task(&self, cx: &mut JSContext, queue_index: usize) {
        rooted!(&in(cx) let task = {
            let mut queues = self.queues.borrow_mut();
            let queue = &mut queues[queue_index];
            let task = queue.tasks.pop_front();
            if queue.tasks.is_empty() {
                queues.swap_remove(queue_index);
            }
            task
        });
        let Some(task) = (*task).as_ref() else {
            return;
        };

        let global = self.global();
        let mut realm = enter_auto_realm(cx, &*global);
        let cx = &mut realm.current_realm();

        match &task.steps {
            Steps::Continuation => task.result.resolve_native(cx, &()),
            Steps::PostTask {
                callback,
                priority,
                priority_source,
            } => {
                let state = SchedulingState::new(
                    cx,
                    self,
                    task.signal.as_deref(),
                    *priority,
                    priority_source.as_deref(),
                );
                let _scope = SchedulingState::enter(Some(&state));
                rooted!(&in(cx) let mut value = UndefinedValue());
                match callback.Call__(cx, value.handle_mut(), ExceptionHandling::Rethrow) {
                    Ok(()) => task.result.resolve_native(cx, &value.handle()),
                    Err(error) => task.result.reject_error(cx, error),
                }
            },
        }

        if let Some(signal) = &task.signal {
            signal.remove_posted_task(task.id);
        }
        // Cada tarea acaba con sus promesas, aunque se hayan juntado varias en el mismo turno.
        global.perform_a_microtask_checkpoint(cx);
    }

    /// Quita una tarea que se ha cancelado. No pasa nada si ya se ha ejecutado.
    ///
    /// <https://wicg.github.io/scheduling-apis/#task-handle-abort-steps>
    pub(crate) fn remove_task(&self, id: u64) {
        let mut delayed = self.delayed.borrow_mut();
        if let Some(index) = delayed.iter().position(|task| task.id == id) {
            delayed.swap_remove(index);
            return;
        }
        let mut queues = self.queues.borrow_mut();
        for index in 0..queues.len() {
            let tasks = &mut queues[index].tasks;
            if let Some(position) = tasks.iter().position(|task| task.id == id) {
                tasks.remove(position);
                if tasks.is_empty() {
                    queues.swap_remove(index);
                }
                return;
            }
        }
    }

    /// <https://wicg.github.io/scheduling-apis/#create-a-task-handle>
    fn create_task(
        &self,
        result: &RootedPromise,
        signal: Option<&AbortSignal>,
        steps: Steps,
    ) -> ScheduledTask {
        let id = Self::next_order();
        if let Some(signal) = signal {
            signal.add(&AbortAlgorithm::PostedTask {
                scheduler: Dom::from_ref(self),
                id,
                result: result.to_traced(),
            });
        }
        ScheduledTask {
            id,
            order: 0,
            result: result.to_traced(),
            signal: signal.map(Dom::from_ref),
            steps,
        }
    }

    /// Si `signal` ya está cancelada, rechaza la promesa con su motivo.
    fn reject_if_aborted(cx: &mut JSContext, result: &Promise, signal: &AbortSignal) -> bool {
        if signal.aborted() {
            rooted!(&in(cx) let reason = signal.abort_reason());
            result.reject_native(cx, &reason.handle());
        }
        signal.aborted()
    }

    /// Ha pasado el `delay` de una tarea; puede que ya se haya cancelado.
    fn enqueue_delayed(&self, id: u64) {
        let task = {
            let mut delayed = self.delayed.borrow_mut();
            let Some(index) = delayed.iter().position(|task| task.id == id) else {
                return;
            };
            delayed.swap_remove(index)
        };
        let Steps::PostTask {
            priority,
            ref priority_source,
            ..
        } = task.steps
        else {
            return;
        };
        let priority_source = priority_source.as_ref().map(|signal| signal.as_rooted());
        self.enqueue(task, priority, priority_source.as_deref(), false);
    }
}

impl SchedulerMethods<crate::DomTypeHolder> for Scheduler {
    /// <https://wicg.github.io/scheduling-apis/#schedule-a-posttask-task>
    fn PostTask(
        &self,
        cx: &mut JSContext,
        callback: RootedCallback<SchedulerPostTaskCallback>,
        options: &SchedulerPostTaskOptions,
    ) -> RootedPromise {
        let global = self.global();
        // Step 1
        let result = Promise::new(cx, &global);
        // Step 2
        let signal = options.signal.as_deref();
        if !self.is_fully_active() {
            result.reject_error(cx, Error::NotSupported(None));
            return result;
        }
        // Step 3
        if signal.is_some_and(|signal| Self::reject_if_aborted(cx, &result, signal)) {
            return result;
        }
        // Steps 4-8
        let priority = options.priority.unwrap_or(TaskPriority::User_visible);
        let priority_source = match options.priority {
            Some(_) => None,
            None => signal.and_then(|signal| signal.downcast::<TaskSignal>()),
        };
        // Steps 9-10
        let task = self.create_task(
            &result,
            signal,
            Steps::PostTask {
                callback: callback.to_traced(),
                priority,
                priority_source: priority_source.map(Dom::from_ref),
            },
        );
        // Steps 11-14
        if options.delay == 0 {
            self.enqueue(task, priority, priority_source, false);
            return result;
        }
        let id = task.id;
        self.delayed.borrow_mut().push(task);
        let this = Trusted::new(self);
        global.run_steps_after_a_timeout(
            DOMString::from_static("scheduler-postTask"),
            options.delay.min(MAX_DELAY) as i64,
            move |_, _| this.root().enqueue_delayed(id),
        );
        result
    }

    /// <https://wicg.github.io/scheduling-apis/#schedule-a-yield-continuation>
    fn Yield(&self, cx: &mut JSContext) -> RootedPromise {
        // Step 1
        let result = Promise::new(cx, &self.global());
        if !self.is_fully_active() {
            result.reject_error(cx, Error::NotSupported(None));
            return result;
        }
        // Steps 2-3
        let state = SchedulingState::current().filter(|state| state.belongs_to(self));
        let signal = state.as_ref().and_then(|state| state.abort_source());
        // Step 4
        if signal.is_some_and(|signal| Self::reject_if_aborted(cx, &result, signal)) {
            return result;
        }
        // Steps 5-6
        let priority = state
            .as_ref()
            .map_or(TaskPriority::User_visible, |state| state.priority());
        let priority_source = state.as_ref().and_then(|state| state.priority_source());
        // Steps 7-10
        let task = self.create_task(&result, signal, Steps::Continuation);
        self.enqueue(task, priority, priority_source, true);
        result
    }
}
