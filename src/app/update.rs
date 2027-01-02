//! Updates the program with the operations of `eng update`.
use super::Next;
use crate::{
    Error, Result,
    cancellation::Cancellation,
    config::short,
    picker::{Line, Pane, ScanBrowser, TextStyle, plan},
    style::Style,
    update::{Installation, Progress, Updated},
};

/// Nothing is contacted before this section opens, and nothing changes before the answer.
pub(super) fn run(title: &'static str, explicit: Option<&str>, style: &Style) -> Result<Next> {
    let cancel = Cancellation::new()?;
    let installation = match Installation::open(explicit, Progress::App) {
        Ok(installation) => installation,
        Err(error) => {
            return stopped(title, &error, &cancel, "Nothing changed.".into(), style);
        }
    };
    let kept = format!("Engramma {} stays installed.", installation.version);
    let interrupted = installation.interrupted()?;
    let newer = if interrupted {
        Vec::new()
    } else {
        let screen = ScanBrowser::open(
            title,
            "Reads the published releases. Nothing is installed yet.".into(),
            style,
            true,
        )?;
        let newer = installation.newer();
        drop(screen);
        match newer {
            Ok(newer) => newer,
            Err(error) => return stopped(title, &error, &cancel, kept, style),
        }
    };
    let installed = (
        Style::text as TextStyle,
        format!("Installed  {}", installation.version),
    );
    let (mut lines, apply): (Vec<Line>, String) = match newer.last() {
        _ if interrupted => (
            vec![(
                Style::warn,
                "An earlier update stopped halfway. Finish it now.".into(),
            )],
            "Finish update".into(),
        ),
        Some(next) => (
            vec![installed, (Style::ok, format!("Latest     {next}"))],
            format!("Install {next}"),
        ),
        None => {
            let current = format!("{} Engramma is up to date", style.ok_icon());
            plan::acknowledge(title, vec![(Style::ok, current), installed], style)?;
            return Ok(Next::Continue);
        }
    };
    for text in [
        "Verifies the download. Keeps the previous version.",
        "The app closes afterwards: open it again.",
    ] {
        lines.push((Style::text, text.into()));
    }
    let effects = [Pane {
        title: String::new(),
        lines,
    }];
    if !plan::confirm(title, &effects, &apply, style)? {
        return Ok(Next::Continue);
    }

    let screen = ScanBrowser::open(
        title,
        "Downloads the release, verifies it and installs it.".into(),
        style,
        true,
    )?;
    let updated = install(&installation, &newer, &cancel);
    drop(screen);
    let (updated, notes) = match updated {
        Ok(updated) => updated,
        Err(error) => {
            let kept = if installation.interrupted().unwrap_or(false) {
                format!("The update stopped halfway. Open {title} again to finish it.")
            } else {
                kept
            };
            return stopped(title, &error, &cancel, kept, style);
        }
    };
    let mut panes = vec![Pane {
        title: String::new(),
        lines: vec![
            (
                Style::ok,
                format!(
                    "{} Updated Engramma to {}",
                    style.done_icon(),
                    updated.version
                ),
            ),
            (
                Style::text,
                "The app closes now. Open it again with: eng app".into(),
            ),
            (
                Style::dim,
                format!("Previous version kept in {}", short(&updated.previous)),
            ),
        ],
    }];
    if !interrupted {
        panes[0].lines.insert(
            1,
            (
                Style::ok,
                format!(
                    "{} Downloaded   {} Verified   {} Installed",
                    style.ok_icon(),
                    style.ok_icon(),
                    style.ok_icon()
                ),
            ),
        );
    }
    panes.extend(notes);
    plan::outcome(title, &panes, "Close the app", style)?;
    Ok(Next::Close)
}

/// An interrupted update has no newer versions to choose from.
fn install(
    installation: &Installation<'_>,
    newer: &[String],
    cancel: &Cancellation,
) -> Result<(Updated, Vec<Pane>)> {
    if newer.is_empty() {
        return Ok((installation.resume()?, Vec::new()));
    }
    let mut release = installation.download(newer)?;
    cancel.check()?;
    let notes = std::mem::take(&mut release.notes);
    Ok((installation.install(release)?, notes))
}

fn stopped(
    title: &str,
    error: &Error,
    cancel: &Cancellation,
    kept: String,
    style: &Style,
) -> Result<Next> {
    let reason = if cancel.stopped() {
        "Update canceled".into()
    } else {
        format!("Update stopped: {}", error.reason())
    };
    let mut lines: Vec<Line> = reason
        .lines()
        .map(|line| (Style::text as TextStyle, line.to_owned()))
        .collect();
    if let Some((tone, first)) = lines.first_mut() {
        *tone = Style::warn;
        *first = format!("{} {first}", style.warning_icon());
    }
    lines.push((Style::text, kept));
    plan::acknowledge(title, lines, style)?;
    Ok(Next::Continue)
}
