/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

#[cfg(not(target_os = "windows"))]
use std::process::Child;
#[cfg(target_os = "windows")]
use std::{thread, time::Duration};

use crossbeam_channel::{Receiver, Select};
/// Cambio local de Oxido: en Windows el proceso lo crea ipc-channel, para que no herede nada (ver
/// broker.rs).
#[cfg(target_os = "windows")]
use ipc_channel::ipc::Child;
use log::{debug, warn};
use profile_traits::mem::{ProfilerChan, ProfilerMsg};
use servo_base::generic_channel::SendError;
use servo_base::id::ScriptEventLoopId;

pub enum Process {
    Unsandboxed(Child),
    Sandboxed(u32),
}

impl Process {
    fn pid(&self) -> u32 {
        match self {
            Self::Unsandboxed(child) => child.id(),
            Self::Sandboxed(pid) => *pid,
        }
    }

    /// Cambio local de Oxido: sin parar al resto, porque un proceso puede no terminar nunca.
    #[cfg(target_os = "windows")]
    fn wait(self) {
        let spawned = thread::Builder::new()
            .name("ProcessReaper".into())
            .spawn(move || {
                if let Self::Unsandboxed(mut child) = self {
                    let _ = child.wait_or_kill(Duration::from_secs(5));
                }
            });
        if let Err(error) = spawned {
            warn!("Could not wait for a content process: {error}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn wait(self) {
        match self {
            Self::Unsandboxed(mut child) => {
                let _ = child.wait();
            },
            Self::Sandboxed(_pid) => {
                // TODO: use nix::waitpid() on supported platforms.
                warn!("wait() is not yet implemented for sandboxed processes.");
            },
        }
    }
}

type ProcessReceiver = Receiver<Result<(), SendError>>;

pub(crate) struct ProcessManager {
    /// Cambio local de Oxido: con las páginas que lleva cada proceso, salvo los de los service
    /// workers.
    processes: Vec<(Process, ProcessReceiver, Option<ScriptEventLoopId>)>,
    mem_profiler_chan: ProfilerChan,
}

impl ProcessManager {
    pub fn new(mem_profiler_chan: ProfilerChan) -> Self {
        Self {
            processes: vec![],
            mem_profiler_chan,
        }
    }

    pub fn add(
        &mut self,
        receiver: ProcessReceiver,
        process: Process,
        event_loop: Option<ScriptEventLoopId>,
    ) {
        debug!("Adding process pid={}", process.pid());
        self.processes.push((process, receiver, event_loop));
    }

    pub fn register<'a>(&'a self, select: &mut Select<'a>) {
        for (_, receiver, _) in &self.processes {
            select.recv(receiver);
        }
    }

    pub fn receiver_at(&self, index: usize) -> &ProcessReceiver {
        let (_, receiver, _) = &self.processes[index];
        receiver
    }

    #[servo_tracing::instrument(skip_all)]
    pub fn remove(&mut self, index: usize) -> Option<ScriptEventLoopId> {
        let (process, _, event_loop) = self.processes.swap_remove(index);
        debug!("Removing process pid={}", process.pid());
        // Unregister this process system memory profiler
        self.mem_profiler_chan
            .send(ProfilerMsg::UnregisterReporter(format!(
                "system-content-{}",
                process.pid()
            )));
        process.wait();
        event_loop
    }
}
