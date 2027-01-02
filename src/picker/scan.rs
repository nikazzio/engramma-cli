//! Running operation: the steps done so far, the current one and its progress.
use super::{
    findings::Report,
    layout::{Header, fit},
    terminal::{Terminal, draw, terminal_size},
};
use crate::{Result, style::Style};
use std::{
    cell::RefCell,
    fs::File,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Step {
    name: String,
    detail: String,
    started: Instant,
    elapsed: Option<Duration>,
}

#[derive(Default)]
struct Steps {
    list: Vec<Step>,
    count: Option<(usize, usize)>,
}

#[derive(Clone, Default)]
pub(crate) struct ScanProgress(Arc<Mutex<Steps>>);

impl ScanProgress {
    /// Text before the first dot names the step. The rest describes its progress.
    pub(crate) fn phase(&self, phase: String) {
        let Ok(mut steps) = self.0.lock() else {
            return;
        };
        let (name, detail) = phase.split_once(" · ").unwrap_or((&phase, ""));
        if let Some(last) = steps.list.last_mut() {
            if last.name == name {
                last.detail = detail.into();
                return;
            }
            last.elapsed = Some(last.started.elapsed());
        }
        steps.list.push(Step {
            name: name.into(),
            detail: detail.into(),
            started: Instant::now(),
            elapsed: None,
        });
    }

    pub(crate) fn count(&self, done: usize, total: usize) {
        if let Ok(mut steps) = self.0.lock() {
            steps.count = (total > 0).then_some((done, total));
        }
    }

    fn rows(&self, height: usize, columns: usize, marker: char, style: &Style) -> Vec<String> {
        let Ok(steps) = self.0.lock() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if let Some((done, total)) = steps.count {
            let width = columns.saturating_sub(12).min(40);
            let filled = done.min(total) * width / total;
            let (full, empty) = if style.ascii_icons() {
                ("#", ".")
            } else {
                ("━", "─")
            };
            rows.push(format!(
                "{}{} {}",
                style.ok(&full.repeat(filled)),
                style.rule(&empty.repeat(width - filled)),
                style.text(&format!("{done}/{total}"))
            ));
            rows.push(String::new());
        }
        let room = height.saturating_sub(rows.len()).max(1);
        for step in steps
            .list
            .iter()
            .skip(steps.list.len().saturating_sub(room))
        {
            let seconds = step
                .elapsed
                .unwrap_or_else(|| step.started.elapsed())
                .as_secs_f64();
            if step.elapsed.is_some() {
                let time = format!("  {seconds:.1}s");
                rows.push(format!(
                    "{} {}{}",
                    style.ok(style.ok_icon()),
                    style.text(&fit(&step.name, columns.saturating_sub(time.len() + 2))),
                    style.dim(&time)
                ));
            } else {
                let detail = if step.detail.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", step.detail)
                };
                rows.push(style.cyan(&fit(
                    &format!("{marker} {}{detail}  {seconds:.0}s", step.name),
                    columns,
                )));
            }
        }
        rows
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<ScanProgress>> = const { RefCell::new(None) };
}

/// Names the current step for the open progress screen. The CLI prints its own
/// messages, so there this has no effect.
pub(crate) fn phase(text: impl Into<String>) {
    ACTIVE.with_borrow(|active| {
        if let Some(progress) = active {
            progress.phase(text.into());
        }
    });
}

pub(crate) fn scan_count(done: usize, total: usize) {
    ACTIVE.with_borrow(|active| {
        if let Some(progress) = active {
            progress.count(done, total);
        }
    });
}

pub(crate) struct ScanBrowser {
    tree: Option<super::board::Tree>,
    worker: Option<(mpsc::Sender<()>, JoinHandle<()>)>,
    progress: ScanProgress,
    terminal: Terminal,
}

impl ScanBrowser {
    pub(crate) fn open(
        title: &'static str,
        scope: String,
        style: &Style,
        animate: bool,
    ) -> Result<Self> {
        Self::with_tree(title, scope, style, animate, None)
    }

    pub(crate) fn with_tree(
        title: &'static str,
        scope: String,
        style: &Style,
        animate: bool,
        tree: Option<super::board::Tree>,
    ) -> Result<Self> {
        let terminal = Terminal::open(false)?;
        let mut file = terminal.file.try_clone()?;
        let mut header = Header::new(title, &scope, "Scanning");
        header.tree = tree.clone();
        let progress = ScanProgress::default();
        progress.phase("Preparing".into());
        ACTIVE.set(Some(progress.clone()));
        let observer = progress.clone();
        let style = *style;
        let (stop, receiver) = mpsc::channel();
        let mut previous = Vec::new();
        let started = Instant::now();
        let rows = scan_rows(&file, &header, &progress, &style, animate, started, 0);
        draw(&mut file, &mut previous, rows)?;
        let worker = thread::Builder::new()
            .name("eng-scan-screen".into())
            .spawn(move || {
                let mut frame = 0;
                while let Err(RecvTimeoutError::Timeout) =
                    receiver.recv_timeout(Duration::from_millis(80))
                {
                    frame += 1;
                    let rows =
                        scan_rows(&file, &header, &observer, &style, animate, started, frame);
                    if draw(&mut file, &mut previous, rows).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            tree,
            worker: Some((stop, worker)),
            progress,
            terminal,
        })
    }

    pub(crate) fn set_tree(&mut self, tree: &super::board::Tree) {
        self.tree = Some(tree.clone());
    }

    pub(crate) fn progress(&self) -> ScanProgress {
        self.progress.clone()
    }

    fn finish_scan(&mut self) {
        ACTIVE.set(None);
        if let Some((stop, worker)) = self.worker.take() {
            let _ = stop.send(());
            let _ = worker.join();
        }
    }

    pub(crate) fn findings<A: Copy>(
        mut self,
        report: &Report<'_, A>,
        cursor: &mut usize,
        style: &Style,
    ) -> Result<Option<A>> {
        self.finish_scan();
        self.terminal.enable_raw_input()?;
        match super::findings::show(
            &mut self.terminal,
            report,
            cursor,
            style,
            self.tree.as_ref(),
        ) {
            Err(error) if error.code == 130 => Ok(None),
            result => result,
        }
    }
}

impl Drop for ScanBrowser {
    fn drop(&mut self) {
        self.finish_scan();
    }
}

fn scan_rows(
    file: &File,
    header: &Header,
    scan: &ScanProgress,
    style: &Style,
    animate: bool,
    started: Instant,
    frame: usize,
) -> Vec<String> {
    let (height, width) = terminal_size(file);
    let columns = width.saturating_sub(1);
    let mut rows = header.rows(
        height,
        columns,
        style,
        &format!("Running · {}s", started.elapsed().as_secs()),
    );
    let marker = if animate {
        crate::activity::spinner(style, frame)
    } else {
        '·'
    };
    let room = height.saturating_sub(rows.len() + 1);
    if let Some((tree, nav)) = super::board::Tree::sidebar(
        header.tree.as_ref().filter(|tree| tree.triple),
        columns,
        room,
    ) {
        let middle = (columns - nav - 6) / 2;
        let progress = scan.rows(room, columns - nav - middle - 6, marker, style);
        let panel = (0..room)
            .map(|i| {
                super::layout::beside(
                    tree.facts.get(i).map_or("", String::as_str),
                    middle,
                    progress.get(i).map_or("", String::as_str),
                    style,
                )
            })
            .collect::<Vec<_>>();
        rows.extend(tree.beside(nav, &panel, room, style));
    } else if let Some(tree) = header.tree.as_ref().filter(|tree| tree.width == columns)
        && let Some(split) = super::board::split_widths(columns)
    {
        // A short activity panel leaves the selection and its facts in place.
        let panel = (room / 3).clamp(3, 6);
        let page = room.saturating_sub(panel + 1);
        if page >= 4 {
            super::frame::Body {
                list: tree.visible(page),
                detail: tree.facts.clone(),
                split: Some(split),
                focus: super::frame::Focus::List,
                page,
                style,
            }
            .render(&mut rows);
            rows.push(style.brand_rule(columns));
            rows.extend(scan.rows(panel, columns, marker, style));
        } else {
            rows.extend(scan.rows(room, columns, marker, style));
        }
    } else {
        rows.extend(scan.rows(room, columns, marker, style));
    }
    rows.resize(height, String::new());
    rows[height - 1] = style.dim(&fit("Ctrl+C cancel", columns));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_phases_update_one_step() {
        let progress = ScanProgress::default();
        for phase in ["studio · 0/3 repos", "studio · 1/3 repos", "Archive · push"] {
            progress.phase(phase.into());
        }
        let steps = progress.0.lock().unwrap();
        assert_eq!(steps.list.len(), 2);
        assert_eq!(steps.list[0].detail, "1/3 repos");
        assert!(steps.list[0].elapsed.is_some() && steps.list[1].elapsed.is_none());
    }
}
