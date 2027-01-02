//! Optional process-local diagnostics. Labels never include paths or command output.
use std::{
    cell::Cell,
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Report {
    milestones: BTreeMap<&'static str, Duration>,
    phases: BTreeMap<&'static str, Duration>,
    waiting: Duration,
}

static REPORT: OnceLock<(Instant, Mutex<Report>)> = OnceLock::new();
thread_local! { static WAIT: Cell<Duration> = const { Cell::new(Duration::ZERO) }; }

pub fn enable(start: Instant) {
    REPORT.get_or_init(|| (start, Mutex::default()));
}

pub fn mark(label: &'static str) {
    if let Some((start, report)) = REPORT.get() {
        report
            .lock()
            .unwrap()
            .milestones
            .entry(label)
            .or_insert_with(|| start.elapsed());
    }
}

pub struct Timer {
    start: Instant,
    label: Option<&'static str>,
    waited: Duration,
}

pub fn phase(label: &'static str) -> Option<Timer> {
    REPORT.get().map(|_| Timer {
        start: Instant::now(),
        label: Some(label),
        waited: WAIT.get(),
    })
}

pub fn input() -> Option<Timer> {
    REPORT.get().map(|_| Timer {
        start: Instant::now(),
        label: None,
        waited: WAIT.get(),
    })
}

impl Drop for Timer {
    fn drop(&mut self) {
        let elapsed = self
            .start
            .elapsed()
            .saturating_sub(WAIT.get() - self.waited);
        let mut report = REPORT.get().unwrap().1.lock().unwrap();
        if let Some(label) = self.label {
            *report.phases.entry(label).or_default() += elapsed;
        } else {
            WAIT.set(WAIT.get() + elapsed);
            report.waiting += elapsed;
        }
    }
}

pub fn print() {
    let Some((start, report)) = REPORT.get() else {
        return;
    };
    let elapsed = start.elapsed();
    let report = report.lock().unwrap();
    let line = |name: &str, time: Duration| {
        eprintln!("  {name:<24} {:>10.2} ms", time.as_secs_f64() * 1000.)
    };
    eprintln!("Timings");
    for (name, time) in &report.milestones {
        line(name, *time);
    }
    line("Execution", elapsed.saturating_sub(report.waiting));
    line("Waiting for input", report.waiting);
    if !report.phases.is_empty() {
        eprintln!("Cumulative phases (may overlap)");
        for (name, time) in &report.phases {
            line(name, *time);
        }
    }
}
