mod dashboard;
use crate::{
    Error, Result,
    config::Config,
    picker::{self, InspectEntry, InspectView},
    style::Style,
};

// The menu and direct shortcuts share the same actions and navigation.
const TOOLS: &[(&str, &str)] = &[
    ("Run history", "log"),
    ("Settings", "settings"),
    ("Search & notes", "context"),
    ("Help", "help"),
];

pub(crate) fn run(args: &[&str], explicit: Option<&str>, color: Option<&str>) -> Result<()> {
    let mut session = picker::AppSession::open(explicit)?;
    match args {
        [] => dashboard::home(&mut session, explicit, color, true),
        // Sync and Check start from the same tree, which lists every target.
        ["sync" | "check"] => dashboard::home(&mut session, explicit, color, true),
        [section] => {
            open(&mut session, section, explicit, color)?;
            if session.returned_left() {
                dashboard::home(&mut session, explicit, color, false)?;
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
) -> Result<()> {
    let config = Config::load()?;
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
    match section {
        "log" => crate::log::browse(false, false, explicit, &config, &style),
        "settings" => Config::app(explicit, color),
        "context" => {
            let choices = ["Search".into(), "Add note".into()];
            let mut state = picker::SelectionState::default();
            while let Some(index) = picker::select_saved(label, &choices, &mut state, &style)? {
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
}

fn report(title: &str, text: &str, tone: picker::TextStyle, style: &Style) -> Result<()> {
    let entry = InspectEntry {
        title: title.into(),
        label: title.into(),
        tone,
        attention: false,
        lines: text.lines().map(|line| (tone, line.to_owned())).collect(),
        children: Vec::new(),
    };
    picker::read_report(
        InspectView {
            title: "Engramma",
            scope: "",
            overview: "",
            entries: &[],
        },
        &entry,
        style,
    )
}
