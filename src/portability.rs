use crate::workspace_checks::Status;
use crate::{Result, config, workspace_checks::Audit};
use regex::Regex;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

fn collect(root: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_file() {
            files.push(entry.path());
        } else if kind.is_dir() && !matches!(entry.file_name().to_str(), Some(".git" | "memory")) {
            collect(&entry.path(), files)?;
        }
    }
    Ok(())
}

fn without_pattern(path: &str) -> &str {
    path.split(['*', '{'])
        .next()
        .unwrap_or(path)
        .trim_end_matches(['.', ':', '/'])
}

pub(crate) fn report(
    audit: &mut Audit,
    archive: &Path,
    roots: &[PathBuf],
    excluded: &BTreeSet<PathBuf>,
) -> Result<()> {
    let regex = |pattern| Regex::new(pattern).map_err(|error| io::Error::other(error.to_string()));
    let permission =
        regex(r"^(Read|Edit|Write|Glob|Grep)\((/{1,2})((?:home|Users)/[^/]+?)(/[^)]*)?\)$")?;
    let quoted = regex(r#""[^"]*(?:/home|/Users)/[^"]*""#)?;
    let json_path = regex(r#"(/(?:home|Users)/[^\s'()]+)"#)?;
    let text_path = regex(r#"/(?:home|Users)/[^\]\s:"'`<>()|,;\[]+"#)?;
    let portable = regex(r"^/(?:home|Users)/[^/]+(/.*)?$")?;
    let mut files = Vec::new();
    for root in roots {
        collect(root, &mut files)?;
    }
    files.sort_unstable();
    let mut seen = BTreeSet::new();
    for json in [true, false] {
        for file in &files {
            if excluded.contains(file)
                || (file.extension().is_some_and(|ext| ext == "json") != json)
            {
                continue;
            }
            let bytes = fs::read(file)?;
            if bytes.contains(&0) {
                continue;
            }
            let contents = String::from_utf8_lossy(&bytes);
            let name = file.strip_prefix(archive).unwrap_or(file).display();
            if json {
                let paths = quoted
                    .find_iter(&contents)
                    .map(|m| m.as_str().trim_matches('"'))
                    .collect::<BTreeSet<_>>();
                for value in paths {
                    if let Some(fields) = permission.captures(value) {
                        let rest = fields.get(4).map_or("", |part| part.as_str());
                        let original = format!("/{}{rest}", &fields[3]);
                        if seen.insert(without_pattern(&original).to_owned()) {
                            let meaning = if &fields[2] == "/" {
                                "with a single leading /, which Claude Code reads as relative to the settings file"
                            } else {
                                "valid only on this computer"
                            };
                            audit.notice(
                                None,
                                Status::Warning,
                                format!(
                                    "permission {value} {meaning}: write {}(~{rest}) in {name}",
                                    &fields[1]
                                ),
                            );
                        }
                    } else if let Some(found) = json_path.find(value) {
                        let path = without_pattern(found.as_str());
                        if path.contains('$')
                            || !seen.insert(path.to_owned())
                            || Path::new(path).exists()
                        {
                            continue;
                        }
                        let message = if value.starts_with("Bash(") {
                            format!(
                                "rule {value}: {path} does not exist on this computer (remove it if it was for a one-off command) in {name}"
                            )
                        } else {
                            format!("{path} does not exist on this computer in {name}")
                        };
                        audit.notice(None, Status::Warning, message);
                    }
                }
            } else {
                let paths = text_path
                    .find_iter(&contents)
                    .map(|m| m.as_str())
                    .collect::<BTreeSet<_>>();
                for path in paths {
                    let path = without_pattern(path);
                    if path.contains('$') || !seen.insert(path.to_owned()) {
                        continue;
                    }
                    if let Some(fields) = portable.captures(path) {
                        let rest = fields.get(1).map_or("", |part| part.as_str());
                        let absent = if Path::new(path).exists() {
                            ""
                        } else {
                            " · does not exist here"
                        };
                        audit.notice(
                            None,
                            Status::Warning,
                            format!("absolute path {path}: write ~{rest}{absent} in {name}"),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

// The older Codex check reads just the top-level integer on hosts without a TOML reader.
pub(crate) struct CodexLimit {
    enabled: bool,
    path: PathBuf,
    limit: Option<u64>,
    reported: bool,
}

impl CodexLimit {
    pub(crate) fn load(agents: &config::AgentProfile) -> Self {
        let enabled = agents
            .selected
            .as_ref()
            .is_none_or(|names| names.split(',').any(|agent| agent == "codex"))
            && crate::agents::installed("codex");
        let path = config::directory("CODEX_HOME", ".codex").join("config.toml");
        let limit = if enabled { storage_limit(&path) } else { None };
        Self {
            enabled,
            path,
            limit,
            reported: false,
        }
    }

    pub(crate) fn report(
        &mut self,
        audit: &mut Audit,
        repo: Option<&str>,
        file: &Path,
        label: &str,
    ) {
        if !self.enabled {
            return;
        }
        let Ok(meta) = file.metadata() else { return };
        if !meta.is_file() {
            return;
        }
        let Some(limit) = self.limit else {
            if !self.reported {
                self.reported = true;
                audit.notice(
                    repo,
                    Status::Warning,
                    format!(
                        "Cannot read project_doc_max_bytes from {}",
                        config::short(&self.path)
                    ),
                );
            }
            return;
        };
        let size = meta.len();
        if size > limit {
            let count = |bytes| {
                if size >= 1024 && limit % 1024 == 0 {
                    format!("{} KB", bytes / 1024)
                } else {
                    format!("{bytes} bytes")
                }
            };
            audit.notice(repo, Status::Warning, format!("{label}: {}, over the {} of project_doc_max_bytes (Codex truncates the rest without warning · {})", count(size), count(limit), config::short(file)));
        }
    }
}

pub(crate) fn storage_limit(path: &Path) -> Option<u64> {
    let text = crate::storage::read_optional(path).ok()?;
    for line in text
        .lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['))
    {
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "project_doc_max_bytes" {
            return raw
                .split('#')
                .next()?
                .trim()
                .replace('_', "")
                .parse::<u64>()
                .ok()
                .filter(|&value| value <= isize::MAX as u64);
        }
    }
    Some(32768)
}
