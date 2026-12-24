use super::{Config, SETTINGS, Setting, short};
use crate::{
    Result, archive,
    picker::{self, InspectEntry, InspectView},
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

fn entry(title: String) -> InspectEntry {
    InspectEntry {
        label: title.clone(),
        title,
        tone: Style::text,
        attention: false,
        lines: Vec::new(),
        children: Vec::new(),
    }
}

impl Config {
    pub(crate) fn app(explicit: Option<&str>, color: Option<&str>) -> Result<()> {
        let mut root = picker::SelectionState::default();
        let mut appearance = picker::SelectionState::default();
        let mut editing = false;
        loop {
            let config = Self::load()?;
            let style = Style::new(&config, false, color);
            let mut sections = Vec::new();
            for &(label, keys) in GROUPS {
                let mut group = entry(label.into());
                for key in keys {
                    if let Some(setting) = SETTINGS.iter().find(|setting| setting.key == *key) {
                        let (value, source) = config.resolve(setting);
                        let mut item = entry(format!("{key} · {value}"));
                        item.lines.extend([
                            (
                                Style::text as picker::TextStyle,
                                format!("Effective value: {value}"),
                            ),
                            (Style::text, format!("Source: {source}")),
                            (Style::dim, setting.description.into()),
                        ]);
                        group.children.push(item);
                    }
                }
                sections.push(group);
            }
            if let Ok(dir) = archive::select(explicit) {
                let mut item = entry("Active archive".into());
                item.lines.push((Style::text, short(&dir)));
                sections[1].children.insert(0, item);
                if let Ok(profile) = crate::profile::ComputerProfile::load(&dir, &config, &style) {
                    let mut item = entry("Active agents and integrations".into());
                    let agents = match profile.agents.selected.as_deref() {
                        Some(agents) => agents,
                        None if crate::agents::implicit_codex(&dir, &profile.agents)? => {
                            "claude,codex"
                        }
                        None => "claude",
                    };
                    let integrations = profile.active_integrations().collect::<Vec<_>>().join(", ");
                    item.lines.extend([
                        (
                            Style::text as picker::TextStyle,
                            format!("Agents: {agents}"),
                        ),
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
                    ]);
                    sections[2].children.insert(0, item);
                }
            }
            let view = InspectView {
                title: "Settings",
                scope: "This computer",
                overview: "Effective values and sources",
                entries: &sections,
            };
            if !editing {
                let open = picker::InspectAction {
                    primary: None,
                    entry: &sections[0],
                    id: 0,
                    confirmation: None,
                };
                if picker::inspect_section(view, &[open], &style, &mut root)?.is_none() {
                    return Ok(());
                }
                editing = true;
            }
            let editable = ["theme", "icons"];
            let entries = &sections[0].children;
            let actions = entries
                .iter()
                .take(editable.len())
                .enumerate()
                .map(|(id, entry)| picker::InspectAction {
                    primary: None,
                    entry,
                    id,
                    confirmation: None,
                })
                .collect::<Vec<_>>();
            let section = InspectView {
                title: "Settings › Appearance & output",
                entries,
                ..view
            };
            let Some(id) = picker::inspect_section(section, &actions, &style, &mut appearance)?
            else {
                editing = false;
                continue;
            };
            if let Some(setting) = SETTINGS.iter().find(|setting| setting.key == editable[id]) {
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
