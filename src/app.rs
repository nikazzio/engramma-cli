mod dashboard;
pub(crate) use dashboard::refresh_tree;
mod update;
mod workspace;
use crate::{Error, Result, config::Config, picker, style::Style};

// The menu and direct shortcuts share the same actions and navigation.
const TOOLS: &[(&str, &str)] = &[
    ("Logs", "log"),
    ("Settings", "settings"),
    ("Search & notes", "context"),
    ("Update Engramma", "update"),
    ("Help", "help"),
];

/// What follows a section.
enum Next {
    Continue,
    /// The program was replaced: this process still runs the previous one.
    Close,
}

pub(crate) fn run(args: &[&str], explicit: Option<&str>, color: Option<&str>) -> Result<()> {
    let mut session = picker::AppSession::open(explicit)?;
    match args {
        [] => dashboard::home(&mut session, explicit, color, dashboard::Start::Overview),
        // Sync and Check start from the same tree, which lists every target.
        ["sync" | "check"] => {
            dashboard::home(&mut session, explicit, color, dashboard::Start::Targets)
        }
        [section] => {
            let next = open(&mut session, section, explicit, color)?;
            if matches!(next, Next::Continue) && session.returned_left() {
                dashboard::home(&mut session, explicit, color, dashboard::Start::Tree)?;
            }
            Ok(())
        }
        _ => Err(Error::usage("app", "Expected one app section")),
    }
}

fn open(
    session: &mut picker::AppSession,
    section: &str,
    explicit: Option<&str>,
    color: Option<&str>,
) -> Result<Next> {
    let config = Config::load(explicit)?;
    let style = Style::new(&config, false, color);
    let label = match section {
        "search" | "note" => "Search & notes",
        name => TOOLS
            .iter()
            .find(|(_, key)| *key == name)
            .map(|(label, _)| *label)
            .ok_or_else(|| Error::usage("app", format!("Unknown app section: {name}")))?,
    };
    session.section(label);
    if section == "update" {
        return update::run(label, explicit, &style);
    }
    match section {
        "log" => crate::log::browse(false, false, explicit, &config, &style),
        "settings" => Config::app(explicit, color),
        "context" => {
            let choices = ["Search".into(), "Add note".into()];
            let mut state = picker::SelectionState::default();
            while let Some(index) = picker::choose(label, "", &choices, &mut state, &style)? {
                if index == 0 {
                    crate::search::app(explicit, &style)?;
                } else {
                    crate::note::app(explicit, &config, &style)?;
                }
            }
            Ok(())
        }
        "search" => crate::search::app(explicit, &style),
        "note" => crate::note::app(explicit, &config, &style),
        "help" => crate::help::app(&style),
        _ => unreachable!(),
    }
    .map(|()| Next::Continue)
}

fn report(title: &str, text: &str, tone: picker::TextStyle, style: &Style) -> Result<()> {
    let lines = text.lines().map(|line| (tone, line.to_owned())).collect();
    picker::plan::acknowledge(title, lines, style)
}
