use crate::{
    config::{self, Config},
    picker::ScanProgress,
    report,
    style::Style,
};
use std::{
    collections::VecDeque,
    fmt::Write as _,
    io::{self, IsTerminal, Write},
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

pub(crate) struct Activity<'a> {
    config: &'a Config,
    style: &'a Style,
    enabled: bool,
    started: Instant,
    scan: Option<ScanProgress>,
}

impl<'a> Activity<'a> {
    pub(crate) fn new(config: &'a Config, style: &'a Style, disabled: bool) -> Self {
        let enabled = !disabled
            && !style.plain
            && style.uses_color()
            && config.get("progress") == "live"
            && config::variable("CI").is_none()
            && config::variable("TERM").is_some_and(|term| term != "dumb")
            && io::stdout().is_terminal();
        Self {
            config,
            style,
            enabled,
            started: Instant::now(),
            scan: None,
        }
    }

    pub(crate) fn with_scan(mut self, scan: Option<ScanProgress>) -> Self {
        if scan.is_some() {
            self.enabled = false;
        }
        self.scan = scan;
        self
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub(crate) fn during<T>(&self, label: &str, operation: impl FnOnce(&dyn Fn(&str)) -> T) -> T {
        self.run(label, None, 0, |send| {
            operation(&|detail| send("", detail, 0))
        })
    }

    pub(crate) fn workspace<T>(
        &self,
        name: &str,
        operation: impl FnOnce(&dyn Fn(&str, &str)) -> T,
    ) -> T {
        self.run(name, Some(name), 0, |send| {
            operation(&|task, detail| send(task, detail, 0))
        })
    }

    pub(crate) fn repositories<T>(
        &self,
        name: &str,
        total: usize,
        operation: impl FnOnce(&dyn Fn(&str, &str, usize)) -> T,
    ) -> T {
        self.run(name, Some(name), total, operation)
    }

    fn run<T>(
        &self,
        label: &str,
        workspace: Option<&str>,
        total: usize,
        operation: impl FnOnce(&dyn Fn(&str, &str, usize)) -> T,
    ) -> T {
        if let Some(scan) = &self.scan {
            scan.phase(label.to_owned());
            return operation(&|task, detail, _| {
                let progress = if workspace.is_some() { task } else { detail };
                if !progress.is_empty() && progress != label {
                    scan.phase(format!("{label} · {progress}"));
                }
            });
        }
        if !self.enabled {
            return operation(&|_, _, _| {});
        }
        std::thread::scope(|scope| {
            let (send, receive) = mpsc::channel();
            scope.spawn(move || self.render(label, workspace, total, receive));
            operation(&move |task, detail, done| {
                let clean = |text: &str| {
                    text.chars()
                        .filter(|ch| !ch.is_control())
                        .collect::<String>()
                };
                let _ = send.send((clean(task), clean(detail), done));
            })
        })
    }

    fn render(
        &self,
        label: &str,
        workspace: Option<&str>,
        total: usize,
        receive: mpsc::Receiver<(String, String, usize)>,
    ) {
        const FRAME_INTERVAL: Duration = Duration::from_millis(80);
        let phase_started = Instant::now();
        let mut title = label.to_owned();
        let mut completed = 0;
        let mut trail = VecDeque::<String>::new();
        let mut deadline = Instant::now() + Duration::from_millis(16);
        let mut drawn = 0usize;
        let mut frame = 0;
        let mut width = 0;
        let mut rule = String::new();
        let mut update = String::new();
        let mut previous: Vec<String> = Vec::new();
        let mut pending = false;
        loop {
            let mut finished = false;
            match receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok((task, detail, done)) => {
                    completed = done.min(total);
                    if let Some(name) = workspace {
                        title = if task.is_empty() || task == name {
                            name.to_string()
                        } else if total > 0 {
                            format!("{task} › {name}")
                        } else {
                            format!("{name} › {task}")
                        };
                    }
                    let detail = self.style.message(&detail);
                    if total > 0 {
                        trail.clear();
                        if !detail.is_empty() {
                            trail.push_back(detail);
                        }
                    } else if !detail.is_empty() && trail.back() != Some(&detail) {
                        if trail.len() == 5 {
                            trail.pop_front();
                        }
                        trail.push_back(detail);
                    }
                    pending = true;
                    if Instant::now() < deadline {
                        continue;
                    }
                }
                // Flush the last activity on an existing display. Fast operations
                // that never opened the live zone should not flash one on exit.
                Err(RecvTimeoutError::Disconnected) if drawn > 0 && pending => finished = true,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let current_width = report::width(self.config);
            if width != current_width {
                width = current_width;
                if total == 0 {
                    rule = self.style.brand_text(&"─".repeat(width.saturating_sub(1)));
                }
            }
            let mut suffix = format!(" · {}s", phase_started.elapsed().as_secs());
            if total > 0 {
                suffix = format!(
                    " · {completed}/{total} repo · run {}s",
                    self.elapsed().as_secs()
                );
                if width >= 60 {
                    let filled = completed * 8 / total;
                    suffix = format!(" {}{}{suffix}", "━".repeat(filled), "─".repeat(8 - filled));
                }
            }
            // Reserve the spinner and count first. A very narrow terminal may
            // have room only for the count, so trim it too before drawing.
            let room = width.saturating_sub(5);
            let suffix_width = unicode_width::UnicodeWidthStr::width(suffix.as_str());
            let (shown, suffix) = if suffix_width >= room {
                let count = if total > 0 {
                    format!("{completed}/{total} repo")
                } else {
                    suffix.trim_start_matches(" · ").to_owned()
                };
                (String::new(), report::fit(&count, room))
            } else {
                (report::fit(&title, room - suffix_width), suffix)
            };
            let available_rows = rustix::termios::tcgetwinsize(io::stdout())
                .ok()
                .map(|size| usize::from(size.ws_row))
                .filter(|&n| n > 0)
                .unwrap_or(24);
            let mut rows = Vec::new();
            if total == 0 && available_rows >= 3 {
                rows.push(rule.clone());
            }
            rows.push(if width <= 3 {
                self.style.cyan(&spinner(self.style, frame).to_string())
            } else {
                format!(
                    "  {} {}{}",
                    self.style.cyan(&spinner(self.style, frame).to_string()),
                    self.style.text(&shown),
                    self.style.dim(&suffix)
                )
            });
            let details = available_rows
                .saturating_sub(rows.len() + 1)
                .min(trail.len());
            for detail in trail
                .iter()
                .skip(trail.len() - details)
                .filter(|_| width > 7)
            {
                rows.push(format!(
                    "    {} {}",
                    self.style.rule("│"),
                    self.style
                        .dim(&report::fit(detail, width.saturating_sub(7)))
                ));
            }
            update.clear();
            if rows.len() < drawn {
                erase_frame(&mut update, drawn);
                drawn = 0;
                previous.clear();
            }
            for (index, line) in rows.iter().enumerate() {
                if previous.get(index) == Some(line) {
                    continue;
                }
                if index < drawn {
                    let distance = drawn - 1 - index;
                    update.push('\r');
                    if distance > 0 {
                        let _ = write!(update, "\x1b[{distance}A");
                    }
                    let _ = write!(update, "{line}\x1b[K");
                    if distance > 0 {
                        let _ = write!(update, "\x1b[{distance}B");
                    }
                } else {
                    if drawn > 0 {
                        update.push('\n');
                    }
                    update.push('\r');
                    update.push_str(line);
                    drawn += 1;
                }
            }
            paint_frame(&update);
            if finished {
                break;
            }
            pending = false;
            previous = rows;
            frame += 1;
            deadline = Instant::now() + FRAME_INTERVAL;
        }
        if drawn != 0 {
            update.clear();
            erase_frame(&mut update, drawn);
            paint_frame(&update);
        }
    }
}

fn erase_frame(update: &mut String, drawn: usize) {
    update.push('\r');
    if drawn > 1 {
        let _ = write!(update, "\x1b[{}A", drawn - 1);
    }
    update.push_str("\x1b[J");
}

pub(crate) fn spinner(style: &Style, frame: usize) -> char {
    let frames: &[char] = if style.ascii_icons() {
        &['-', '\\', '|', '/']
    } else {
        &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏']
    };
    frames[frame % frames.len()]
}

fn paint_frame(frame: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(frame.as_bytes());
    let _ = out.flush();
}
