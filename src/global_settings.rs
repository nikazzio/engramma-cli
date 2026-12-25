use crate::{
    Error, Result, config, destination, installation,
    integrations::Selection,
    json_merge::{self, Event, Mode, Options},
    profile::ComputerProfile,
    storage,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub(crate) struct Outcome {
    pub(crate) source: String,
    pub(crate) events: Result<Vec<Event>>,
}

pub(crate) struct Homes {
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    copilot: PathBuf,
    config: PathBuf,
}

impl Homes {
    pub(crate) fn load() -> Self {
        Self {
            home: config::home(),
            claude: config::directory("ENGRAMMA_CLAUDE_HOME", ".claude"),
            codex: config::directory("CODEX_HOME", ".codex"),
            copilot: config::directory("COPILOT_HOME", ".copilot"),
            config: config::directory("XDG_CONFIG_HOME", ".config"),
        }
    }

    pub(crate) fn expand(&self, value: &str) -> Option<PathBuf> {
        let variables = [
            ("${HOME}", &self.home),
            ("${CLAUDE_HOME}", &self.claude),
            ("${CODEX_HOME}", &self.codex),
            ("${COPILOT_HOME}", &self.copilot),
            ("${XDG_CONFIG_HOME}", &self.config),
        ];
        let mut path = std::ffi::OsString::new();
        let mut remaining = value;
        while let Some((before, after)) = remaining.split_once('$') {
            path.push(before);
            remaining = &remaining[before.len()..];
            let (key, value) = variables
                .iter()
                .find(|(key, _)| remaining.starts_with(key))?;
            path.push(value);
            remaining = &after[key.len() - 1..];
        }
        path.push(remaining);
        Some(PathBuf::from(path))
    }

    pub(crate) fn agent(&self, source: &str, computer: &Path) -> Option<&'static str> {
        if computer.starts_with(&self.claude) || computer == self.home.join(".claude.json") {
            Some("claude")
        } else if computer.starts_with(&self.codex)
            || (computer != self.home.join(".agents/skills")
                && computer.starts_with(self.home.join(".agents/skills")))
        {
            Some("codex")
        } else if computer.starts_with(&self.copilot) {
            Some("copilot")
        } else {
            match source.split_once('/').map(|(prefix, _)| prefix) {
                Some("claude") => Some("claude"),
                Some("codex") => Some("codex"),
                Some("copilot") => Some("copilot"),
                _ => None,
            }
        }
    }
}

struct Integrations<'a> {
    active: BTreeSet<&'a str>,
    excluded_hooks: Vec<String>,
}

fn integration_choices<'a>(list: &'a str, selection: &Selection) -> Integrations<'a> {
    let rows = list
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('#').next()?.split_whitespace();
            let name = fields.next()?;
            Some((name, fields.collect::<Vec<_>>()))
        })
        .collect::<Vec<_>>();
    let active = rows
        .iter()
        .filter_map(|(name, _)| selection.includes(name).then_some(*name))
        .collect();
    let excluded_hooks = rows
        .iter()
        .filter_map(|(name, _)| {
            if selection.includes(name) {
                return None;
            }
            let values = rows
                .iter()
                .filter(|(candidate, _)| candidate == name)
                .flat_map(|(_, fields)| {
                    fields
                        .iter()
                        .filter_map(|value| value.strip_prefix("hooks="))
                })
                .collect::<Vec<_>>()
                .join("\n");
            Some(if values.is_empty() {
                (*name).to_owned()
            } else {
                values
            })
        })
        .collect();
    Integrations {
        active,
        excluded_hooks,
    }
}

pub(crate) fn reconcile(
    archive: &Path,
    profile: &ComputerProfile,
    mode: Mode,
    convert_links: bool,
    interactive: bool,
) -> Result<Vec<Outcome>> {
    let homes = Homes::load();
    let shared_dir = archive.join("shared");
    let link_list = shared_dir.join("links.txt");
    if !link_list.is_file() {
        return Ok(Vec::new());
    }
    let entries = storage::read_optional(&link_list)?;
    let integrations = storage::read_optional(&shared_dir.join("integrations.txt"))?;
    let integrations = integration_choices(&integrations, &profile.integrations);
    let legacy_root = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/global");
    let mut outcomes = Vec::new();
    for line in entries.lines() {
        let mut fields = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let (Some(source), Some(target), Some("merge")) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(computer) = homes.expand(target) else {
            continue;
        };
        let integration =
            fields.find_map(|word| word.strip_prefix('@').filter(|name| !name.is_empty()));
        if integration.is_some_and(|name| !integrations.active.contains(name)) {
            continue;
        }
        if let Some(selected) = &profile.agents.selected
            && let Some(agent) = homes.agent(source, &computer)
            && !selected.split(',').any(|name| name == agent)
        {
            continue;
        }
        let normalized = Path::new(source)
            .components()
            .filter_map(|part| match part {
                std::path::Component::Normal(entry) => Some(Ok(entry)),
                std::path::Component::CurDir => None,
                _ => Some(Err(())),
            })
            .collect::<std::result::Result<PathBuf, ()>>();
        let safe_destination = computer
            .parent()
            .map(destination::resolve)
            .transpose()?
            .is_some_and(|parent| !parent.starts_with(archive));
        let Ok(relative) = normalized else {
            outcomes.push(Outcome {
                source: source.into(),
                events: Err(Error::fail("invalid settings source")),
            });
            continue;
        };
        let archive_file = shared_dir.join(&relative);
        if destination::resolve(&archive_file)? != archive_file
            || !computer.is_absolute()
            || !safe_destination
        {
            outcomes.push(Outcome {
                source: source.into(),
                events: Err(Error::fail("invalid settings source or destination")),
            });
            continue;
        }
        if !archive_file.is_file() {
            continue;
        }
        if mode != Mode::Dry && !crate::checkout::personal_destination(&computer)? {
            outcomes.push(Outcome {
                source: source.into(),
                events: Err(Error::fail("cannot replace a team file")),
            });
            continue;
        }
        let mode = if computer.is_symlink() {
            if !convert_links {
                continue;
            }
            if !std::fs::read_link(&computer).is_ok_and(|link| link == archive_file) {
                outcomes.push(Outcome {
                    source: source.into(),
                    events: Err(Error::fail("the link has changed")),
                });
                continue;
            }
            if mode == Mode::Dry {
                outcomes.push(Outcome {
                    source: source.into(),
                    events: Ok(vec![Event {
                        kind: crate::json_merge::Kind::Applied,
                        path: String::new(),
                        detail: format!(
                            "symlink → copy with 3-way merge ({})",
                            config::short(&computer)
                        ),
                    }]),
                });
                continue;
            }
            Mode::Convert
        } else {
            mode
        };
        let before = (convert_links && mode != Mode::Dry)
            .then(|| installation::fingerprint(&computer).ok())
            .flatten();
        let excluded = if computer == homes.claude.join("settings.json") {
            integrations.excluded_hooks.as_slice()
        } else {
            &[]
        };
        let old_base = legacy_root.join(&relative);
        let mut choices = BTreeMap::new();
        if interactive && mode == Mode::Run {
            let options = Options {
                excluded,
                choices: &choices,
                show_values: true,
            };
            let preview = json_merge::merge_file(
                archive,
                &archive_file,
                &computer,
                &old_base,
                Mode::Dry,
                &options,
            );
            if let Ok(preview) = preview {
                for event in preview
                    .into_iter()
                    .filter(|event| event.kind == crate::json_merge::Kind::Conflict)
                {
                    let answer = crate::terminal_prompt::read(&format!(
                        "{source} {}: changed on both sides\n     {}\n     keep [c] this computer · [e] engramma · [s] skip?",
                        event.path, event.detail
                    ))?;
                    match answer.as_str() {
                        "c" => {
                            choices.insert(event.path, "computer".into());
                        }
                        "e" => {
                            choices.insert(event.path, "engramma".into());
                        }
                        _ => {}
                    }
                }
            }
        }
        let options = Options {
            excluded,
            choices: &choices,
            show_values: false,
        };
        let mut events =
            json_merge::merge_file(archive, &archive_file, &computer, &old_base, mode, &options);
        if mode == Mode::Convert {
            events = match events {
                Ok(items) if items.is_empty() => Ok(vec![Event {
                    kind: crate::json_merge::Kind::Applied,
                    path: String::new(),
                    detail: format!(
                        "symlink → copy with 3-way merge ({})",
                        config::short(&computer)
                    ),
                }]),
                _ => Err(Error::fail("settings conversion failed, link kept")),
            };
        }
        if events.is_ok()
            && let Some(previous) = before
            && installation::record(
                &computer,
                archive,
                &profile.archive_key,
                previous.as_deref(),
            )
            .is_err()
        {
            outcomes.push(Outcome {
                source: source.into(),
                events: Err(Error::fail(
                    "cannot record the installed file for uninstall",
                )),
            });
        }
        outcomes.push(Outcome {
            source: source.into(),
            events,
        });
    }
    Ok(outcomes)
}
