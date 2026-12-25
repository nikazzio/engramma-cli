use super::{Config, SETTINGS, short};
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
            "theme", "icons", "color", "density", "width", "progress", "courier",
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

impl Config {
    pub(crate) fn app(explicit: Option<&str>, color: Option<&str>) -> Result<()> {
        let mut cursor = 0;
        let mut notice = None;
        loop {
            let config = Self::load()?;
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
                            (Style::text, format!("Effective value: {value}")),
                            (Style::text, format!("Source: {source}")),
                            (Style::dim, setting.description.into()),
                            (Style::text, String::new()),
                            (
                                Style::command,
                                format!("eng config set {} <value>", setting.key),
                            ),
                        ],
                    );
                    item.choices = setting
                        .choices()
                        .iter()
                        .map(|&choice| Choice {
                            label: choice.into(),
                            current: choice == value,
                            action: (setting.key, Some(choice)),
                        })
                        .collect();
                    if !item.choices.is_empty() && config.values.contains_key(setting.key) {
                        item.choices.push(Choice {
                            label: format!("Reset to default ({})", setting.default),
                            current: false,
                            action: (setting.key, None),
                        });
                    }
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
            let Some((key, value)) = picker::findings::open(&report, &mut cursor, &style)? else {
                return Ok(());
            };
            // The same operation as eng config, hooks included.
            let words = match value {
                Some(value) => vec!["set", key, value],
                None => vec!["unset", key],
            };
            let outcome = {
                let _silence = crate::output::Silence::everything()?;
                config.command(&words, &style, explicit)
            };
            let config = Self::load()?;
            let style = Style::new(&config, false, color);
            notice = Some(match outcome {
                Ok(()) => {
                    let effective = config.get(key);
                    let asked = value.unwrap_or(&effective);
                    if effective == asked {
                        (
                            Style::ok as picker::TextStyle,
                            format!("{} {key} = {effective}", style.ok_icon()),
                        )
                    } else {
                        (
                            Style::warn,
                            format!(
                                "{} Saved {key} = {asked}. An environment variable keeps {effective} in this shell.",
                                style.warning_icon()
                            ),
                        )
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
