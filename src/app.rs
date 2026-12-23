use crate::{
    Error, Result,
    config::Config,
    picker::{self, InspectEntry, InspectView},
    style::Style,
};

// The menu and direct shortcuts share the same actions and navigation.
const ACTIONS: &[(&str, &str)] = &[
    ("Sync", "sync"),
    ("Check", "check"),
    ("Run history", "log"),
    ("Settings", "settings"),
    ("Search & notes", "context"),
    ("Help", "help"),
];

pub(crate) fn run(args: &[&str], explicit: Option<&str>, color: Option<&str>) -> Result<()> {
    let mut session = picker::AppSession::open(explicit)?;
    match args {
        [] => home(&mut session, explicit, color),
        [section] => open(&mut session, section, explicit, color),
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
        name => ACTIONS
            .iter()
            .find(|(_, key)| *key == name)
            .map(|(label, _)| *label)
            .ok_or_else(|| Error::usage("app", format!("Unknown app section: {name}")))?,
    };
    session.section(label);
    match section {
        "sync" => crate::project_sync::app(explicit, &config, &style),
        "check" => crate::check::app(explicit, &config, &style),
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

fn home(
    session: &mut picker::AppSession,
    explicit: Option<&str>,
    color: Option<&str>,
) -> Result<()> {
    let mut state = picker::SelectionState::default();
    loop {
        session.section("");
        let style = Style::new(&Config::load()?, false, color);
        let mut actions = ACTIONS.to_vec();
        if crate::archive::select(explicit).is_err() {
            actions.push(("Setup Wizard", "setup"));
        }
        let labels = actions
            .iter()
            .map(|(label, _)| (*label).to_owned())
            .collect::<Vec<_>>();
        let Some(index) = picker::select_saved("Engramma", &labels, &mut state, &style)? else {
            return Ok(());
        };
        let (label, section) = actions[index];
        let result = if section == "setup" {
            session.suspend(|| {
                crate::workstation::run(
                    explicit,
                    &["--wizard"],
                    &Config::load()?,
                    &style,
                    false,
                    false,
                )
            })
        } else {
            open(session, section, explicit, color)
        };
        match result {
            Err(error) if error.code == 130 => return Err(error),
            Err(Error { message, .. }) if !message.is_empty() => {
                report(label, &message, Style::error, &style)?;
            }
            _ => {}
        }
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
