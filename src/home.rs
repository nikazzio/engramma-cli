use crate::{
    Error, Result,
    picker::{self, InspectEntry, InspectView},
    style::Style,
};

const ACTIONS: &[(&str, &[&str])] = &[
    (
        "Check this computer and its workspaces",
        &["check", "--browse"],
    ),
    ("Check a workspace or repository", &["check", "--select"]),
    (
        "Preview a workspace or repository sync",
        &["sync", "--select", "--dry-run", "--browse"],
    ),
    ("Sync a workspace or repository", &["sync", "--select"]),
    ("Inspect workspace status", &["status", "--browse"]),
    ("Read the latest log", &["log"]),
    ("Browse run history", &["log", "browse"]),
    ("Configure this computer", &["setup", "--wizard"]),
    ("Show the command reference", &[]),
];

pub(crate) fn run(style: &Style, dispatch: impl Fn(&[&str]) -> Result<()>) -> Result<()> {
    let labels = ACTIONS
        .iter()
        .map(|(label, command)| {
            if command.is_empty() {
                (*label).to_owned()
            } else {
                format!("{label} · eng {}", command.join(" "))
            }
        })
        .collect::<Vec<_>>();
    while let Some(index) = picker::select("Engramma", &labels, style)? {
        let (label, command) = ACTIONS[index];
        let result = if command.is_empty() {
            report(label, include_str!("help.txt"), Style::text, style)
        } else {
            dispatch(command)
        };
        match result {
            Err(error) if error.code == 130 => return Err(error),
            Err(Error { message, .. }) if !message.is_empty() => {
                report(label, &message, Style::error, style)?;
            }
            _ => {}
        }
    }
    Ok(())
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
