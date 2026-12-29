use super::{Config, SETTINGS, Setting, Source, short};
use crate::{
    Result, archive,
    picker::{
        self, Finding, Pane,
        findings::{Choice, Report},
    },
    style::Style,
};

const GROUPS: &[(&str, &[&str])] = &[
    (
        "Appearance & output",
        &[
            "theme", "icons", "color", "density", "width", "progress", "courier", "layout",
        ],
    ),
    ("Archive & workspaces", &["workspaces_root"]),
    (
        "Agents & integrations",
        &["default_agents", "session_start", "context_budget_bytes"],
    ),
    (
        "Sync & history",
        &["parallel", "threads", "prune", "fetch_timeout", "logs_keep"],
    ),
];

/// What a row of a setting does. Each one is an `eng config` command.
#[derive(Clone, Copy)]
enum Change {
    Set(&'static str),
    /// Asks for a value that has no fixed list.
    Edit,
    Unset,
    /// Gives the value in use to every computer.
    Share,
    Unshare,
}

impl Config {
    fn changes(&self, setting: &'static Setting) -> Vec<Choice<(&'static Setting, Change)>> {
        let (value, source) = self.resolve(setting);
        let row = |label: String, current, change| Choice {
            label,
            current,
            action: (setting, change),
        };
        let mark = |choice: &str| {
            if choice == setting.default {
                format!("{choice} (default)")
            } else {
                choice.to_owned()
            }
        };
        let mut rows = setting
            .choices()
            .iter()
            .map(|&choice| row(mark(choice), choice == value, Change::Set(choice)))
            .collect::<Vec<_>>();
        if rows.is_empty() {
            rows.push(row(format!("{} · edit", mark(&value)), true, Change::Edit));
        }
        if self.computer.contains(setting.key) {
            let next = self
                .shared
                .valid(setting)
                .filter(|_| setting.shareable())
                .map_or_else(
                    || format!("default {}", setting.default),
                    |shared| format!("shared value {shared}"),
                );
            rows.push(row(
                format!("Remove from this computer ({next})"),
                false,
                Change::Unset,
            ));
        }
        if setting.shareable() {
            let shared = self.shared.valid(setting);
            if shared.as_ref() != Some(&value) && !matches!(source, Source::Default) {
                rows.push(row(
                    format!("Share {value} with every computer"),
                    false,
                    Change::Share,
                ));
            }
            if let Some(shared) = shared {
                rows.push(row(
                    format!("Stop sharing {shared}"),
                    false,
                    Change::Unshare,
                ));
            }
        }
        rows
    }

    /// Asks again until the value is valid. None when the user leaves.
    fn ask(&self, setting: &Setting, style: &Style) -> Result<Option<String>> {
        let mut value = self.resolve(setting).0;
        let mut prompt = format!("{}: {}", setting.key, setting.expected);
        loop {
            let Some(answer) = picker::edit("Settings", &prompt, &value, style)? else {
                return Ok(None);
            };
            let answer = answer.trim().to_owned();
            if setting.accepts(&answer) {
                return Ok(Some(answer));
            }
            prompt = format!(
                "'{answer}' is not valid for {}. Expected {}",
                setting.key, setting.expected
            );
            value = answer;
        }
    }

    pub(crate) fn app(explicit: Option<&str>, color: Option<&str>) -> Result<()> {
        let mut cursor = 0;
        let mut notice = None;
        loop {
            let config = Self::load(explicit)?;
            let style = Style::new(&config, false, color);
            let row = |group: &str, label: String, title: &str, lines| Finding {
                group: group.into(),
                mark: (
                    Style::command as picker::TextStyle,
                    style.suggestion().into(),
                ),
                label,
                attention: false,
                panes: vec![Pane {
                    title: title.into(),
                    lines,
                }],
                buttons: Vec::new(),
                choices: Vec::new(),
            };
            let mut findings = Vec::new();
            for &(group, keys) in GROUPS {
                for setting in keys
                    .iter()
                    .filter_map(|key| SETTINGS.iter().find(|setting| setting.key == *key))
                {
                    let (value, source) = config.resolve(setting);
                    let mut item = row(
                        group,
                        format!("{} · {value}", setting.key),
                        setting.key,
                        vec![
                            (Style::text, format!("Value in use: {value}")),
                            (Style::text, format!("Comes from: {source}")),
                            (Style::dim, setting.description.into()),
                            (Style::text, String::new()),
                            (
                                Style::command,
                                format!("eng config set {} <value>", setting.key),
                            ),
                        ],
                    );
                    item.choices = config.changes(setting);
                    findings.push(item);
                }
            }
            if let Ok(dir) = archive::select(explicit) {
                findings.push(row(
                    "This computer",
                    "Active archive".into(),
                    "Active archive",
                    vec![(Style::file, short(&dir))],
                ));
                if let Ok(profile) = crate::profile::ComputerProfile::load(&dir, &config, &style) {
                    let agents = match profile.agents.selected.as_deref() {
                        Some(agents) => agents,
                        None if crate::agents::implicit_codex(&dir, &profile.agents)? => {
                            "claude,codex"
                        }
                        None => "claude",
                    };
                    let integrations = profile.active_integrations().collect::<Vec<_>>().join(", ");
                    findings.push(row(
                        "This computer",
                        "Active agents and integrations".into(),
                        "Active agents and integrations",
                        vec![
                            (Style::text, format!("Agents: {agents}")),
                            (
                                Style::text,
                                format!(
                                    "Claude memory: {}",
                                    if profile.agents.claude_memory {
                                        "on"
                                    } else {
                                        "off"
                                    }
                                ),
                            ),
                            (
                                Style::text,
                                format!(
                                    "Integrations: {}",
                                    if integrations.is_empty() {
                                        "none"
                                    } else {
                                        &integrations
                                    }
                                ),
                            ),
                        ],
                    ));
                }
            }
            let report = Report {
                title: "Settings",
                choosing: notice.is_some(),
                summary: notice.take().unwrap_or((
                    Style::dim,
                    "Effective values on this computer and where they come from.".into(),
                )),
                findings,
                decision: Vec::new(),
            };
            let Some((setting, change)) = picker::findings::open(&report, &mut cursor, &style)?
            else {
                return Ok(());
            };
            let key = setting.key;
            let in_use = config.resolve(setting).0;
            let edited = if matches!(change, Change::Edit) {
                let Some(value) = config.ask(setting, &style)? else {
                    continue;
                };
                value
            } else {
                String::new()
            };
            // The same operation as eng config, hooks included.
            let words = match change {
                Change::Set(value) => vec!["set", key, value],
                Change::Edit => vec!["set", key, &edited],
                Change::Unset => vec!["unset", key],
                Change::Share => vec!["set", key, &in_use, "--shared"],
                Change::Unshare => vec!["unset", key, "--shared"],
            };
            let outcome = {
                let _silence = crate::output::Silence::everything()?;
                config.command(&words, &style, explicit)
            };
            let config = Self::load(explicit)?;
            let style = Style::new(&config, false, color);
            notice = Some(match outcome {
                Ok(()) => {
                    let (effective, source) = config.resolve(setting);
                    let ok = |text: String| {
                        (
                            Style::ok as picker::TextStyle,
                            format!("{} {text}", style.ok_icon()),
                        )
                    };
                    match (change, source) {
                        (Change::Share, _) => ok(format!(
                            "{key} = {in_use} for every computer. Sync shared files sends it."
                        )),
                        (Change::Unshare, _) => ok(format!(
                            "{key} no longer shared. Sync shared files sends the change."
                        )),
                        (_, Source::Variable(name)) => (
                            Style::warn,
                            format!(
                                "{} Saved. {name} keeps {key} = {effective} in this shell.",
                                style.warning_icon()
                            ),
                        ),
                        _ => ok(format!("{key} = {effective}")),
                    }
                }
                Err(error) => (
                    Style::warn,
                    format!(
                        "{} {}",
                        style.warning_icon(),
                        crate::output::plain_message(&error.message)
                    ),
                ),
            });
        }
    }
}
