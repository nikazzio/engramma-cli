use crate::{Error, Result};
use signal_hook::{
    SigId,
    consts::{SIGHUP, SIGINT, SIGTERM},
};
use std::{
    fs::File,
    io::{self, Read, Seek},
    os::unix::process::CommandExt,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

/// `eng log` recognizes an interrupted run by this line.
pub(crate) const SYNC_INTERRUPTED: &str = "Sync interrupted. No further changes will be started.";

static SIGNAL: OnceLock<Arc<AtomicUsize>> = OnceLock::new();
/// Operations that handle signals now. One can run inside another, and the
/// signal belongs to all of them.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Who handles signals, operations and screens together. Without anyone a signal
/// has its default action and ends the process.
pub(crate) struct Handling(());

static HANDLING: AtomicUsize = AtomicUsize::new(0);

impl Handling {
    /// Set while the default action applies.
    pub(crate) fn default_action() -> &'static Arc<AtomicBool> {
        static DEFAULT: OnceLock<Arc<AtomicBool>> = OnceLock::new();
        DEFAULT.get_or_init(|| Arc::new(AtomicBool::new(HANDLING.load(Ordering::SeqCst) == 0)))
    }

    pub(crate) fn start() -> Self {
        HANDLING.fetch_add(1, Ordering::SeqCst);
        Self::default_action().store(false, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for Handling {
    fn drop(&mut self) {
        if HANDLING.fetch_sub(1, Ordering::SeqCst) == 1 {
            Self::default_action().store(true, Ordering::SeqCst);
        }
    }
}

pub(crate) fn interrupted() -> bool {
    SIGNAL
        .get()
        .is_some_and(|code| code.load(Ordering::Relaxed) != 0)
}

pub(crate) struct Cancellation {
    code: Arc<AtomicUsize>,
    registered: Vec<SigId>,
    _handling: Handling,
}

impl Cancellation {
    pub(crate) fn new() -> Result<Self> {
        let mut signals = Self {
            code: SIGNAL.get_or_init(|| Arc::new(AtomicUsize::new(0))).clone(),
            registered: Vec::new(),
            _handling: Handling::start(),
        };
        if ACTIVE.fetch_add(1, Ordering::SeqCst) == 0 {
            signals.code.store(0, Ordering::Relaxed);
        }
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
        interrupted()
    }

    pub(crate) fn run(&self, command: &mut Command) -> io::Result<ExitStatus> {
        let mut child = spawn(command.process_group(0))?;
        wait(&mut child)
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

/// Collects what a command prints, and ends it when a signal arrives. The command
/// has to lead its own process group, as one started by `timeout` or `setsid` does.
pub(crate) fn output(command: &mut Command) -> io::Result<Output> {
    let mut stdout = capture()?;
    let mut stderr = capture()?;
    let mut child = spawn(
        command
            .stdin(Stdio::null())
            .stdout(stdout.try_clone()?)
            .stderr(stderr.try_clone()?),
    )?;
    Ok(Output {
        status: wait(&mut child)?,
        stdout: content(&mut stdout)?,
        stderr: content(&mut stderr)?,
    })
}

/// A pipe stays open as long as a process left behind holds it. A file does not.
fn capture() -> io::Result<File> {
    let file = rustix::fs::memfd_create("eng-output", rustix::fs::MemfdFlags::CLOEXEC)?;
    Ok(File::from(file))
}

fn content(file: &mut File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn spawn(command: &mut Command) -> io::Result<Child> {
    if interrupted() {
        return Err(interruption());
    }
    command.spawn()
}

/// Ends the command and everything it started as soon as a signal arrives.
fn wait(child: &mut Child) -> io::Result<ExitStatus> {
    loop {
        let pending = match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => true,
            Err(_) => false,
        };
        if !pending || interrupted() {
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

fn interruption() -> io::Error {
    io::Error::other("interrupted")
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        for registration in self.registered.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
        // The signal belonged to this operation and to those around it, not to the next.
        if ACTIVE.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.code.store(0, Ordering::Relaxed);
        }
    }
}
