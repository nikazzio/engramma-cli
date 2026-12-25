use crate::{
    Error, Result, config, destination, installation,
    json_merge::{self, Choice, Choices, Event, Kind, Mode, Options, Side, Versions},
    profile::ComputerProfile,
    storage::Snapshot,
};
use std::path::{Component, Path, PathBuf};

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

/// A linked file of the archive that merges by key instead of being a link.
#[derive(Clone)]
pub(crate) struct MergedFile {
    pub(crate) archive: PathBuf,
    pub(crate) computer: PathBuf,
    source: String,
    excluded: Vec<String>,
    old_base: PathBuf,
}

impl MergedFile {
    fn merge(&self, dir: &Path, mode: Mode, choices: &Choices) -> Result<Vec<Event>> {
        let options = Options {
            excluded: &self.excluded,
            choices,
        };
        json_merge::merge_file(
            dir,
            &self.archive,
            &self.computer,
            &self.old_base,
            mode,
            &options,
        )
    }

    /// Keys changed on both sides. A check reports a file that cannot be read.
    pub(crate) fn conflicts(&self, dir: &Path) -> Vec<(String, Versions)> {
        if self.computer.is_symlink() {
            return Vec::new();
        }
        self.merge(dir, Mode::Dry, &Choices::new())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|event| Some((event.path, event.versions?)))
            .collect()
    }

    fn converted(&self) -> Event {
        Event {
            kind: Kind::Applied,
            path: String::new(),
            detail: format!(
                "symlink → copy with 3-way merge ({})",
                config::short(&self.computer)
            ),
            versions: None,
        }
    }

    /// Merges the file in the given mode. `record` keeps track of the file for uninstall.
    fn apply(
        &self,
        dir: &Path,
        profile: &ComputerProfile,
        mode: Mode,
        choices: &Choices,
        record: bool,
    ) -> Result<Vec<Event>> {
        let before = record
            .then(|| installation::fingerprint(&self.computer).ok())
            .flatten();
        let mut events = match (mode, self.merge(dir, mode, choices)) {
            (Mode::Convert, Ok(events)) if events.is_empty() => vec![self.converted()],
            (Mode::Convert, _) => {
                return Err(Error::fail("settings conversion failed, link kept"));
            }
            (_, events) => events?,
        };
        if let Some(previous) = before
            && installation::record(
                &self.computer,
                dir,
                &profile.archive_key,
                previous.as_deref(),
            )
            .is_err()
        {
            events.push(Event {
                kind: Kind::Invalid,
                path: String::new(),
                detail: "cannot record the installed file for uninstall".into(),
                versions: None,
            });
        }
        Ok(events)
    }

    /// Saves both files, then merges them with the chosen side of each key.
    /// Returns the backup folder.
    pub(crate) fn resolve(
        &self,
        dir: &Path,
        profile: &ComputerProfile,
        choices: &Choices,
    ) -> Result<(PathBuf, Vec<Event>)> {
        if !crate::checkout::personal_destination(&self.computer)? {
            return Err(Error::fail("cannot replace a team file"));
        }
        let originals = [
            Snapshot::read(&self.archive)?,
            Snapshot::read(&self.computer)?,
        ];
        let backup = crate::conflicts::save_originals(&originals)?;
        let events = self
            .apply(dir, profile, Mode::Run, choices, true)
            .map_err(|error| {
                Error::fail(format!(
                    "{}. Copies preserved in {}",
                    error.message,
                    config::short(&backup)
                ))
            })?;
        Ok((backup, events))
    }

    fn reconcile(
        &self,
        dir: &Path,
        profile: &ComputerProfile,
        mode: Mode,
        convert_links: bool,
        interactive: bool,
    ) -> Result<Option<Vec<Event>>> {
        if mode != Mode::Dry && !crate::checkout::personal_destination(&self.computer)? {
            return Err(Error::fail("cannot replace a team file"));
        }
        let record = convert_links && mode != Mode::Dry;
        if self.computer.is_symlink() {
            if !convert_links {
                return Ok(None);
            }
            if !std::fs::read_link(&self.computer).is_ok_and(|link| link == self.archive) {
                return Err(Error::fail("the link has changed"));
            }
            if mode == Mode::Dry {
                return Ok(Some(vec![self.converted()]));
            }
            return self
                .apply(dir, profile, Mode::Convert, &Choices::new(), record)
                .map(Some);
        }
        if interactive && mode == Mode::Run {
            let choices = self.ask(dir)?;
            if !choices.is_empty() {
                let (backup, events) = self.resolve(dir, profile, &choices)?;
                println!("     Original copies saved in {}", config::short(&backup));
                return Ok(Some(events));
            }
        }
        self.apply(dir, profile, mode, &Choices::new(), record)
            .map(Some)
    }

    fn ask(&self, dir: &Path) -> Result<Choices> {
        let mut choices = Choices::new();
        for (key, reviewed) in self.conflicts(dir) {
            let answer = crate::terminal_prompt::read(&format!(
                "{} {}: changed on both sides\n     {}\n     keep [c] this computer · [e] engramma · [s] skip?",
                self.source,
                crate::conflicts::shown_key(&key),
                reviewed.summary()
            ))?;
            let side = match answer.as_str() {
                "c" => Side::Computer,
                "e" => Side::Archive,
                _ => continue,
            };
            choices.insert(key, Choice { side, reviewed });
        }
        Ok(choices)
    }
}

/// Files to merge for the agents and integrations of this computer, by source.
pub(crate) fn merged_files(
    archive: &Path,
    profile: &ComputerProfile,
) -> Result<Vec<(String, Result<MergedFile>)>> {
    let homes = Homes::load();
    let shared_dir = archive.join("shared");
    let excluded_hooks = profile
        .manifest
        .integrations
        .iter()
        .filter(|integration| !profile.integrations.includes(&integration.name))
        .map(|integration| integration.hooks.clone())
        .collect::<Vec<_>>();
    let legacy_root = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/global");
    let mut files = Vec::new();
    let active = |name: &str| profile.integration_active(name);
    for link in profile.manifest.links.iter().filter(|link| link.merge) {
        let source = link.file.as_str();
        let Some(computer) = homes.expand(&link.to) else {
            continue;
        };
        if !link.integration.as_deref().is_none_or(active) {
            continue;
        }
        if let Some(selected) = &profile.agents.selected
            && let Some(agent) = homes.agent(source, &computer)
            && !selected.split(',').any(|name| name == agent)
        {
            continue;
        }
        // Without the parts that name the same folder, such as "./".
        let relative = Path::new(source)
            .components()
            .filter(|part| *part != Component::CurDir)
            .collect::<PathBuf>();
        let safe_destination = computer
            .parent()
            .map(destination::resolve)
            .transpose()?
            .is_some_and(|parent| !parent.starts_with(archive));
        let archive_file = shared_dir.join(&relative);
        if destination::resolve(&archive_file)? != archive_file
            || !computer.is_absolute()
            || !safe_destination
        {
            files.push((
                source.into(),
                Err(Error::fail("invalid settings source or destination")),
            ));
            continue;
        }
        if !archive_file.is_file() {
            continue;
        }
        let excluded = if computer == homes.claude.join("settings.json") {
            excluded_hooks.clone()
        } else {
            Vec::new()
        };
        files.push((
            source.into(),
            Ok(MergedFile {
                archive: archive_file,
                computer,
                source: source.into(),
                excluded,
                old_base: legacy_root.join(&relative),
            }),
        ));
    }
    Ok(files)
}

pub(crate) fn reconcile(
    archive: &Path,
    profile: &ComputerProfile,
    mode: Mode,
    convert_links: bool,
    interactive: bool,
) -> Result<Vec<Outcome>> {
    let mut outcomes = Vec::new();
    for (source, file) in merged_files(archive, profile)? {
        let events = file
            .and_then(|file| file.reconcile(archive, profile, mode, convert_links, interactive))
            .transpose();
        if let Some(events) = events {
            outcomes.push(Outcome { source, events });
        }
    }
    Ok(outcomes)
}
