use super::{Config, SETTINGS, Setting, short};
use crate::{
    Result, archive,
    picker::{self, Button, Finding, Pane, findings::Report},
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

/// Settings the app can change. The others show the command that changes them.
const EDITABLE: [&str; 2] = ["theme", "icons"];

impl Config {
    pub(crate) fn app(explicit: Option<&str>, color: Option<&str>) -> Result<()> {
        let mut cursor = 0;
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
                    if EDITABLE.contains(&setting.key) {
                        item.buttons = vec![Button::new("e", "Change", setting.key)];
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
                summary: (
                    Style::dim,
                    "Effective values on this computer and where they come from.".into(),
                ),
                findings,
                decision: Vec::new(),
            };
            let Some(key) = picker::findings::open(&report, &mut cursor, &style)? else {
                return Ok(());
            };
            if let Some(setting) = SETTINGS.iter().find(|setting| setting.key == key) {
                config.edit_appearance(setting, color, &style)?;
            }
        }
    }

    fn edit_appearance(&self, setting: &Setting, color: Option<&str>, style: &Style) -> Result<()> {
        let mut labels: Vec<String> = setting
            .choices()
            .iter()
            .map(|value| (*value).into())
            .collect();
        labels.push(format!("Reset to default ({})", setting.default));
        let mut state = picker::SelectionState::default();
        while let Some(index) = picker::select_overview(
            &format!("Appearance & output › Choose {}", setting.key),
            "This computer",
            &format!("Current value: {}", self.get(setting.key)),
            &labels,
            &mut state,
            style,
        )? {
            let value = setting.choices().get(index).copied();
            let mut preview = Self {
                values: self.values.clone(),
            };
            if let Some(value) = value {
                preview.values.insert(setting.key.into(), value.into());
            } else {
                preview.values.remove(setting.key);
            }
            let preview_style = Style::new(&preview, false, color);
            let (effective, source) = preview.resolve(setting);
            let label = format!("Save {} preference", setting.key);
            let choices = ["Cancel".into(), label];
            let overview = format!(
                "{} Done · {} Error · Effective: {effective} ({source})",
                preview_style.done_icon(),
                preview_style.error_icon()
            );
            if picker::select_overview(
                "Preview appearance",
                setting.key,
                &overview,
                &choices,
                &mut picker::SelectionState::default(),
                &preview_style,
            )? == Some(1)
            {
                Self::persist(setting, value, &preview_style)?;
                break;
            }
        }
        Ok(())
    }
}
