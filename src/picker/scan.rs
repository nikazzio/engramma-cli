use super::{
    InspectAction, InspectView,
    findings::Report,
    inspect_menu,
    layout::Header,
    layout::fit,
    terminal::{Terminal, draw, terminal_size},
};
use crate::{Result, style::Style};
use std::{
    fs::File,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[derive(Clone, Default)]
pub(crate) struct ScanProgress(Arc<Mutex<String>>);

impl ScanProgress {
    pub(crate) fn phase(&self, phase: String) {
        if let Ok(mut current) = self.0.lock() {
            *current = phase;
        }
    }

    fn current(&self) -> String {
        self.0
            .lock()
            .map_or_else(|_| String::new(), |phase| phase.clone())
    }
}

pub(crate) struct ScanBrowser {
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
        let terminal = Terminal::open(false)?;
        let mut file = terminal.file.try_clone()?;
        let header = Header::new(title, &scope, "Scanning");
        let progress = ScanProgress::default();
        progress.phase("Preparing workspace information".into());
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
            worker: Some((stop, worker)),
            progress,
            terminal,
        })
    }

    pub(crate) fn progress(&self) -> ScanProgress {
        self.progress.clone()
    }

    fn finish_scan(&mut self) {
        if let Some((stop, worker)) = self.worker.take() {
            let _ = stop.send(());
            let _ = worker.join();
        }
    }

    pub(crate) fn inspect(self, view: InspectView<'_>, style: &Style) -> Result<()> {
        self.inspect_links(view, "", &[], style).map(|_| ())
    }

    /// Shows the effects of a write. Details open the full report and come back.
    pub(crate) fn plan<A: Copy>(
        mut self,
        plan: &super::plan::Plan<'_>,
        details: &Report<'_, A>,
        style: &Style,
    ) -> Result<bool> {
        use super::plan::{Choice, show};
        self.finish_scan();
        self.terminal.enable_raw_input()?;
        loop {
            match show(&mut self.terminal, plan, style)? {
                Choice::Cancel => return Ok(false),
                Choice::Apply => return Ok(true),
                Choice::Details => {
                    super::findings::show(&mut self.terminal, details, &mut 0, style)?;
                }
            }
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
        match super::findings::show(&mut self.terminal, report, cursor, style) {
            Err(error) if error.code == 130 => Ok(None),
            result => result,
        }
    }

    pub(crate) fn inspect_links(
        mut self,
        view: InspectView<'_>,
        title: &str,
        actions: &[InspectAction<'_>],
        style: &Style,
    ) -> Result<Option<usize>> {
        self.finish_scan();
        self.terminal.enable_raw_input()?;
        match inspect_menu(&mut self.terminal, view, title, actions, style) {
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
        &format!("Scanning · {}s", started.elapsed().as_secs()),
    );
    let first = rows.len();
    rows.resize(height, String::new());
    if let Some(row) = rows.get_mut(first) {
        let marker = if animate {
            crate::activity::spinner(style, frame)
        } else {
            '·'
        };
        *row = style.cyan(&fit(&format!("{marker} {}", scan.current()), columns));
    }
    if height > first + 1 {
        rows[height - 1] = style.dim(&fit("Ctrl+C cancel", columns));
    }
    rows
}
