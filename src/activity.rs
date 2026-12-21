use crate::{
    config::{self, Config},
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
}

impl<'a> Activity<'a> {
    pub(crate) fn new(config: &'a Config, style: &'a Style, disabled: bool) -> Self {
        let enabled = !disabled
            && !style.plain
            && config.get("progress") == "live"
            && config::variable("CI").is_none()
            && config::variable("NO_COLOR").is_none()
            && config::variable("TERM").is_some_and(|term| term != "dumb")
            && io::stdout().is_terminal();
        Self {
            config,
            style,
            enabled,
            started: Instant::now(),
        }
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
        let frames: &[char] = if self.style.ascii_icons() {
            &['-', '\\', '|', '/']
        } else {
            &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏']
        };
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
                        } else {
                            format!("{name} › {task}")
                        };
                    }
                    let detail = self.style.message(&detail);
                    if !detail.is_empty() && trail.back() != Some(&detail) {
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
                rule = self.style.brand_text(&"─".repeat(width.saturating_sub(1)));
            }
            let mut suffix = format!(" · {}s", self.elapsed().as_secs());
            if total > 0 {
                suffix = format!(" · {completed}/{total} repo{suffix}");
                if width >= 60 {
                    let filled = completed * 8 / total;
                    suffix = format!(" {}{}{suffix}", "━".repeat(filled), "─".repeat(8 - filled));
                }
            }
            // Reserve the entire prefix and leave the last column free to avoid wrapping.
            let room =
                width.saturating_sub(5 + unicode_width::UnicodeWidthStr::width(suffix.as_str()));
            let shown = report::fit(&title, room);
            let available_rows = rustix::termios::tcgetwinsize(io::stdout())
                .ok()
                .map(|size| usize::from(size.ws_row))
                .filter(|&n| n > 0)
                .unwrap_or(24);
            let details = available_rows.saturating_sub(3).min(trail.len());
            let mut rows = vec![
                rule.clone(),
                format!(
                    "  {} {}{}",
                    self.style.cyan(&frames[frame].to_string()),
                    self.style.text(&shown),
                    self.style.dim(&suffix)
                ),
            ];
            for detail in trail.iter().skip(trail.len() - details) {
                rows.push(format!(
                    "    {} {}",
                    self.style.rule("│"),
                    self.style
                        .dim(&report::fit(detail, width.saturating_sub(7)))
                ));
            }
            update.clear();
            if rows.len() < drawn {
                let _ = write!(update, "\r\x1b[{}A\x1b[J", drawn - 1);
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
            frame = (frame + 1) % frames.len();
            deadline = Instant::now() + FRAME_INTERVAL;
        }
        if drawn != 0 {
            update.clear();
            let _ = write!(update, "\r\x1b[{}A\x1b[J", drawn - 1);
            paint_frame(&update);
        }
    }
}

fn paint_frame(frame: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(frame.as_bytes());
    let _ = out.flush();
}
