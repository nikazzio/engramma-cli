use crate::{
    Error, Result,
    config::{self, Config},
    picker::{self, InspectEntry, InspectView},
    style::Style,
};

const ACTIONS: &[(&str, &[&str])] = &[
    ("Sync", &["app", "sync"]),
    ("Check", &["app", "check"]),
    ("Run history", &["log", "browse"]),
    ("Settings", &["app", "settings"]),
    ("Search & notes", &["app", "context"]),
    ("Help", &["app", "help"]),
];

pub(crate) fn run(
    explicit: Option<&str>,
    color: Option<&str>,
    dispatch: impl Fn(&[&str]) -> Result<()>,
) -> Result<()> {
    let mut state = picker::SelectionState::default();
    loop {
        let style = Style::new(&Config::load()?, false, color);
        let mut actions = ACTIONS.to_vec();
        let (scope, overview) = match crate::archive::select(explicit) {
            Ok(dir) => (
                format!("Archive · {}", config::short(&dir)),
                crate::status::home_summary(&dir).unwrap_or_else(|_| {
                    "Archive status unavailable. Open Check for details.".into()
                }),
            ),
            Err(_) => {
                actions.push(("Setup Wizard", &["setup", "--wizard"]));
                (
                    "No archive configured".into(),
                    "Open Setup Wizard to connect or create an archive.".into(),
                )
            }
        };
        let labels = actions
            .iter()
            .map(|(label, _)| (*label).to_owned())
            .collect::<Vec<_>>();
        let Some(index) =
            picker::select_overview("Engramma", &scope, &overview, &labels, &mut state, &style)?
        else {
            return Ok(());
        };
        let (label, command) = actions[index];
        match dispatch(command) {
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
