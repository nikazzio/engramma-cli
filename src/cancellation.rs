use crate::{Error, Result};
use signal_hook::{
    SigId,
    consts::{SIGHUP, SIGINT, SIGTERM},
};
use std::{
    io,
    os::unix::process::CommandExt,
    process::{Command, ExitStatus},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

static SIGNAL: OnceLock<Arc<AtomicUsize>> = OnceLock::new();

pub(crate) fn interrupted() -> bool {
    SIGNAL
        .get()
        .is_some_and(|code| code.load(Ordering::Relaxed) != 0)
}

pub(crate) struct Cancellation {
    code: Arc<AtomicUsize>,
    registered: Vec<SigId>,
}

impl Cancellation {
    pub(crate) fn new() -> Result<Self> {
        let mut signals = Self {
            code: SIGNAL.get_or_init(|| Arc::new(AtomicUsize::new(0))).clone(),
            registered: Vec::new(),
        };
        signals.code.store(0, Ordering::Relaxed);
        for signal in [SIGHUP, SIGINT, SIGTERM] {
            signals.registered.push(signal_hook::flag::register_usize(
                signal,
                signals.code.clone(),
                signal as usize,
            )?);
        }
        Ok(signals)
    }

    pub(crate) fn stopped(&self) -> bool {
        self.code.load(Ordering::Relaxed) != 0
    }

    pub(crate) fn run(&self, command: &mut Command) -> io::Result<ExitStatus> {
        if self.stopped() {
            return Err(io::Error::other("Git command interrupted"));
        }
        let mut child = command.process_group(0).spawn()?;
        loop {
            let pending = match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => true,
                Err(_) => false,
            };
            if !pending || self.stopped() {
                if let Some(pid) = i32::try_from(child.id())
                    .ok()
                    .and_then(rustix::process::Pid::from_raw)
                {
                    let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other("Git command interrupted"));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        let code = self.code.load(Ordering::Relaxed);
        if code == 0 {
            Ok(())
        } else {
            Err(Error {
                code: (128 + code) as u8,
                message: String::new(),
            })
        }
    }
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        for registration in self.registered.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
    }
}
