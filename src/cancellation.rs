use crate::{Error, Result};
use signal_hook::{
    SigId,
    consts::{SIGHUP, SIGINT, SIGTERM},
};
use std::{
    io::{self, Read},
    os::unix::process::CommandExt,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// `eng log` recognizes an interrupted run by this line.
pub(crate) const SYNC_INTERRUPTED: &str = "Sync interrupted. No further changes will be started.";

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
        let mut child = self.spawn(command.process_group(0))?;
        self.wait(&mut child)
    }

    /// Collects the output of a command that leads its own session, such as
    /// one started with `setsid`.
    pub(crate) fn output(&self, command: &mut Command) -> io::Result<Output> {
        let mut child = self.spawn(
            command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )?;
        let stdout = collect(child.stdout.take());
        let stderr = collect(child.stderr.take());
        let status = self.wait(&mut child)?;
        Ok(Output {
            status,
            stdout: stdout.join().unwrap_or_default(),
            stderr: stderr.join().unwrap_or_default(),
        })
    }

    fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        if self.stopped() {
            return Err(interruption());
        }
        command.spawn()
    }

    /// Ends the command and everything it started as soon as a signal arrives.
    fn wait(&self, child: &mut Child) -> io::Result<ExitStatus> {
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
                return Err(interruption());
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

fn interruption() -> io::Error {
    io::Error::other("interrupted")
}

fn collect(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        for registration in self.registered.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
    }
}
