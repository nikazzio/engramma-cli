use crate::{
    config::{self, AgentProfile, Config, ProjectRepository},
    project_destinations::agent,
    workspace_checks::{Audit, Status, files},
};
use regex::Regex;
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

const INSTRUCTION_BUDGET: u64 = 32768;
const MEMORY_LINES: usize = 200;
const MEMORY_BYTES: usize = 25 * 1024;
const FILE_EXTENSIONS: [&str; 8] = [
    ".md", ".txt", ".json", ".yaml", ".yml", ".toml", ".sh", ".py",
];

static IMPORT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^@([^\s`'"<>()]+)$"#).expect("constant import pattern"));
static MARKDOWN_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]+\]\(([^)#?\s]+)\)").expect("constant link pattern"));
static INLINE_DOC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"`((?:\./)?docs/[^`\s]+)`").expect("constant inline link pattern")
});

fn text(path: &Path) -> Option<String> {
    path.is_file()
        .then(|| {
            fs::read(path)
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        })
        .flatten()
}

fn visible_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut fence = None;
    text.lines().enumerate().filter_map(move |(line, value)| {
        let start = value.trim_start();
        if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|mark| start.starts_with(mark))
        {
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
            return None;
        }
        fence.is_none().then_some((line + 1, value))
    })
}

pub(crate) fn imports_workspace_rules(notes: &Path) -> bool {
    text(&notes.join(".claude/CLAUDE.md")).is_some_and(|body| {
        visible_lines(&body).any(|(_, line)| import(line) == Some("../AGENTS.md"))
    })
}

fn template(target: &str) -> bool {
    target.contains(['$', '*', '{', '}', '<', '>'])
}

fn file_extension(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    FILE_EXTENSIONS.iter().any(|suffix| lower.ends_with(suffix))
}

fn import(line: &str) -> Option<&str> {
    let target = IMPORT.captures(line.trim())?.get(1)?.as_str();
    (!template(target) && (target.contains('/') || file_extension(target))).then_some(target)
}

fn expand(target: &str, home: &Path) -> Option<PathBuf> {
    if let Some(relative) = target.strip_prefix("~/") {
        Some(home.join(relative))
    } else {
        Path::new(target).is_absolute().then(|| target.into())
    }
}

fn human_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if bytes.is_multiple_of(1024) {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

/// The memories that their index does not name, by file or with a link to the name.
fn unlisted(scope: &Path, index: &str) -> Vec<String> {
    let index = index.replace("%20", " ");
    // `rest-api.md` does not name `api.md`.
    let longer = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    files(scope)
        .into_iter()
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let file = path.file_name()?.to_str()?.to_owned();
            let name = file.strip_suffix(".md")?;
            let listed = index
                .match_indices(&file)
                .any(|(at, _)| !index[..at].ends_with(longer))
                || [
                    format!("]({name})"),
                    format!("[[{name}]]"),
                    format!("[[{name}|"),
                ]
                .iter()
                .any(|link| index.contains(link));
            (name != "MEMORY" && !listed).then_some(file)
        })
        .collect()
}

fn memory(audit: &mut Audit, notes: &Path, selected: Option<&str>) {
    let root = notes.join("memory");
    let scopes = if let Some(name) = selected {
        vec![root.join(name)]
    } else {
        files(&root)
            .into_iter()
            .filter(|path| path.is_dir() && !path.is_symlink())
            .collect()
    };
    for scope in scopes {
        let file = scope.join("MEMORY.md");
        if file.is_symlink() || !file.is_file() {
            continue;
        }
        let Ok(raw) = fs::read(&file) else { continue };
        let lines = String::from_utf8_lossy(&raw).lines().count();
        let name = scope.file_name().unwrap_or_default().to_string_lossy();
        let repo = (name != "_workspace").then_some(name.as_ref());
        if lines > MEMORY_LINES || raw.len() > MEMORY_BYTES {
            audit.notice(repo, Status::Warning, format!(
                "memory/{name}/MEMORY.md: {lines} lines ({}), over Claude Code's startup limit (200 lines / 25 KB)",
                human_bytes(raw.len() as u64)
            ));
            audit.suggest(format!("move details into topic files under memory/{name}/ and keep MEMORY.md under 200 lines and 25 KB"));
        }
        let index = String::from_utf8_lossy(&raw);
        let missing = unlisted(&scope, &index);
        if !missing.is_empty() {
            audit.notice(
                repo,
                Status::Warning,
                format!(
                    "Claude Code may miss {}. Missing from the index at memory/{name}/MEMORY.md.",
                    missing.join(", ")
                ),
            );
            audit.suggest(format!(
                "In the archive, edit workspaces/{}/memory/{name}/MEMORY.md. Add a link for each relevant note, for example [Topic]({}). Then check again.",
                audit.name, missing[0].replace(' ', "%20")
            ));
        }
    }
}

fn instruction_bytes(
    paths: Vec<PathBuf>,
    agent: &str,
    home: &Path,
    seen: &mut BTreeSet<PathBuf>,
) -> u64 {
    let mut pending = VecDeque::from_iter(paths.into_iter().map(|path| (path, 0)));
    let mut visited = BTreeSet::new();
    let mut bytes = 0u64;
    while let Some((path, depth)) = pending.pop_front() {
        let Ok(real) = path.canonicalize() else {
            continue;
        };
        let Ok(meta) = real.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        if seen.insert(real) {
            bytes = bytes.saturating_add(meta.len());
        }
        if depth == 4 || agent == "codex" || !visited.insert(path.clone()) {
            continue;
        }
        let (Some(raw), Some(parent)) = (text(&path), path.parent()) else {
            continue;
        };
        for target in visible_lines(&raw).filter_map(|(_, line)| import(line)) {
            let next = match expand(target, home) {
                Some(absolute) if agent == "claude" => absolute,
                Some(_) => continue,
                None => parent.join(target),
            };
            pending.push_back((next, depth + 1));
        }
    }
    bytes
}

struct Context<'a> {
    shared_dir: PathBuf,
    notes: &'a Path,
    workspace: PathBuf,
    repositories: Vec<(&'a str, PathBuf)>,
    home: PathBuf,
    codex: PathBuf,
}

impl Context<'_> {
    fn budgets(&self, audit: &mut Audit, enabled: &[&str], budget: u64) {
        let shared = self.shared_dir.join("AGENTS.md");
        let claude = self.shared_dir.join("claude/CLAUDE.md");
        let workspace_paths = [
            self.notes.join("AGENTS.md"),
            self.notes.join(".claude/CLAUDE.md"),
            self.workspace.join("AGENTS.md"),
            self.workspace.join("CLAUDE.md"),
        ];
        for &agent in enabled {
            let (global_candidates, repo_names, limit, suggestion) = match agent {
                "codex" => (
                    vec![self.codex.join("AGENTS.md"), shared.clone(), claude.clone()],
                    ["AGENTS.override.md", "AGENTS.md", "CLAUDE.md"],
                    crate::portability::storage_limit(&self.codex.join("config.toml"))
                        .filter(|&value| value > 0)
                        .unwrap_or(INSTRUCTION_BUDGET),
                    "move detailed guides into docs/ or raise project_doc_max_bytes in ~/.codex/config.toml",
                ),
                _ => (
                    if agent == "claude" {
                        vec![claude.clone(), shared.clone()]
                    } else {
                        vec![shared.clone(), claude.clone()]
                    },
                    if agent == "claude" {
                        ["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md"]
                    } else {
                        [".github/copilot-instructions.md", "AGENTS.md", "CLAUDE.md"]
                    },
                    budget,
                    "move detailed guides into docs/ and keep root instructions concise, or adjust context_budget_bytes in eng config",
                ),
            };
            let mut seen = BTreeSet::new();
            let shared_bytes = instruction_bytes(
                global_candidates
                    .into_iter()
                    .find(|file| file.is_file())
                    .into_iter()
                    .collect(),
                agent,
                &self.home,
                &mut seen,
            );
            let workspace =
                instruction_bytes(workspace_paths.to_vec(), agent, &self.home, &mut seen);
            let base = shared_bytes.saturating_add(workspace);
            let detail = format!(
                "shared {} + workspace {}",
                human_bytes(shared_bytes),
                human_bytes(workspace)
            );
            if base > limit {
                audit.notice(
                    None,
                    Status::Warning,
                    format!(
                        "combined {agent} instructions: {} ({detail}), over {}",
                        human_bytes(base),
                        human_bytes(limit)
                    ),
                );
                audit.suggest(suggestion);
                continue;
            }
            for (name, dir) in &self.repositories {
                let paths = repo_names.map(|file| dir.join(file));
                let candidates = if agent == "codex" {
                    paths
                        .into_iter()
                        .find(|file| file.is_file())
                        .into_iter()
                        .collect()
                } else {
                    paths.to_vec()
                };
                let bytes = instruction_bytes(candidates, agent, &self.home, &mut seen.clone());
                let total = base.saturating_add(bytes);
                if total > limit {
                    audit.notice(None, Status::Warning, format!("combined {agent} instructions for {name}: {} ({detail} + repo {}), over {}",
                        human_bytes(total), human_bytes(bytes), human_bytes(limit)));
                    audit.suggest(suggestion);
                }
            }
        }
    }

    fn references(&self, audit: &mut Audit) {
        let mut targets = vec![
            (
                "workspace AGENTS.md".to_owned(),
                self.notes.join("AGENTS.md"),
                vec![self.notes, &self.workspace],
            ),
            (
                "workspace .claude/CLAUDE.md".to_owned(),
                self.notes.join(".claude/CLAUDE.md"),
                vec![self.notes, &self.workspace],
            ),
        ];
        for (name, repo) in &self.repositories {
            targets.extend(["AGENTS.md", "CLAUDE.md", "CLAUDE.local.md"].map(|file| {
                (
                    format!("{name}/{file}"),
                    repo.join(file),
                    vec![repo.as_path(), &self.workspace],
                )
            }));
        }
        let mut seen = BTreeSet::new();
        for (label, file, bases) in targets {
            let Ok(real) = file.canonicalize() else {
                continue;
            };
            if !seen.insert(real.clone()) {
                continue;
            }
            let Some(contents) = text(&real) else {
                continue;
            };
            for (number, line) in visible_lines(&contents) {
                let markdown = MARKDOWN_LINK
                    .captures_iter(line)
                    .filter_map(|capture| capture.get(1))
                    .map(|capture| capture.as_str())
                    .filter(|target| {
                        (target.starts_with("docs/") || target.starts_with("./docs/"))
                            && !template(target)
                    });
                let inline = INLINE_DOC
                    .captures_iter(line)
                    .filter_map(|capture| capture.get(1))
                    .map(|capture| capture.as_str())
                    .filter(|target| !template(target) && file_extension(target));
                let mut unique = BTreeSet::new();
                for reference in import(line).into_iter().chain(markdown).chain(inline) {
                    let path = reference.split(['#', '?']).next().unwrap_or_default();
                    if path.is_empty() || !unique.insert(reference) {
                        continue;
                    }
                    let exists = expand(path, &self.home).map_or_else(
                        || {
                            file.parent()
                                .into_iter()
                                .chain(bases.iter().copied())
                                .any(|base| base.join(path).exists())
                        },
                        |absolute| absolute.exists(),
                    );
                    if !exists {
                        audit.broken_reference(
                            format!("{label}:{number}: broken reference '{reference}'"),
                            format!("create '{reference}' or update the reference in {label}"),
                        );
                    }
                }
            }
        }
    }

    fn precedence(&self, audit: &mut Audit, claude: bool) {
        for (name, repo) in &self.repositories {
            let Ok(team) = repo.join("AGENTS.md").canonicalize() else {
                continue;
            };
            if !team.is_file() {
                continue;
            }
            for (file, message, suggestion) in [
                (
                    "CLAUDE.md",
                    "both AGENTS.md and CLAUDE.md exist (agents may load different rules)",
                    "consolidate shared rules in AGENTS.md and reference @AGENTS.md from CLAUDE.md, or keep only one",
                ),
                (
                    "CLAUDE.local.md",
                    "AGENTS.md and CLAUDE.local.md coexist (precedence depends on agent loading order)",
                    "add @AGENTS.md to CLAUDE.local.md: otherwise Claude Code does not read AGENTS.md",
                ),
            ] {
                if file == "CLAUDE.local.md" && !claude {
                    continue;
                }
                let candidate = repo.join(file);
                let Some(contents) = text(&candidate) else {
                    continue;
                };
                if candidate.canonicalize().ok().as_ref() != Some(&team)
                    && !visible_lines(&contents)
                        .filter_map(|(_, line)| import(line))
                        .any(|target| matches!(target, "AGENTS.md" | "./AGENTS.md"))
                {
                    audit.notice(None, Status::Warning, format!("{name}: {message}"));
                    audit.suggest(suggestion);
                }
            }
        }
    }
}

pub(crate) fn report(
    audit: &mut Audit,
    archive: &Path,
    notes: &Path,
    repos: &[ProjectRepository],
    profile: &AgentProfile,
    config: &Config,
    selected: Option<&str>,
) {
    let implicit_codex = crate::agents::implicit_codex(archive, profile).unwrap_or(false);
    let enabled = ["claude", "codex", "copilot"]
        .into_iter()
        .filter(|name| agent(profile, name) || (*name == "codex" && implicit_codex))
        .collect::<Vec<_>>();
    if enabled.is_empty() {
        return;
    }
    let before = audit.items.len();
    let claude = enabled.contains(&"claude");
    if claude {
        memory(audit, notes, selected);
        for item in &mut audit.items[before..] {
            item.memory_index = true;
        }
    }
    let ctx = Context {
        shared_dir: archive.join("shared"),
        notes,
        workspace: audit.directory.clone(),
        repositories: repos
            .iter()
            .filter_map(|repo| {
                let dir = audit.directory.join(&repo.folder);
                dir.is_dir().then_some((repo.folder.as_str(), dir))
            })
            .collect(),
        home: config::home(),
        codex: config::directory("CODEX_HOME", ".codex"),
    };
    let limit = config
        .get("context_budget_bytes")
        .parse()
        .unwrap_or(INSTRUCTION_BUDGET);
    ctx.budgets(audit, &enabled, limit);
    ctx.references(audit);
    ctx.precedence(audit, claude);
    if audit.items.len() == before {
        audit.notice(None, Status::Fine, "context files within limits");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_checks::Mode;

    fn audit(workspace: &Path) -> Audit {
        Audit {
            scope: crate::workspace_checks::AuditScope::Workspace,
            mode: Mode::Check,
            name: "app".into(),
            directory: workspace.into(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        }
    }

    #[test]
    fn memories_missing_from_their_index_are_named() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("memory/api");
        fs::create_dir_all(&folder).unwrap();
        for name in [
            "listed.md",
            "linked.md",
            "plain.md",
            "alias.md",
            "my note.md",
            "rest-api.md",
            "api.md",
            "data.json",
        ] {
            fs::write(folder.join(name), "text\n").unwrap();
        }
        fs::write(
            folder.join("MEMORY.md"),
            "- [Listed](listed.md)\n- See [[linked]] and [[alias|Alias]]\n- [P](plain)\n- [N](my%20note.md)\n- `rest-api.md`\n",
        )
        .unwrap();
        let mut found = audit(dir.path());
        memory(&mut found, dir.path(), None);
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].repo.as_deref(), Some("api"));
        assert!(
            found.items[0]
                .suggestion
                .as_ref()
                .unwrap()
                .contains("[Topic](api.md)")
        );
        assert!(found.items[0].message.contains(
            "Claude Code may miss api.md. Missing from the index at memory/api/MEMORY.md."
        ));
    }

    #[test]
    fn memory_warnings_apply_to_the_selected_repositories() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (name, body) in [
            ("_workspace", "- entry\n".repeat(205)),
            ("api", "x".repeat(26 * 1024)),
        ] {
            let folder = root.join("memory").join(name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("MEMORY.md"), body).unwrap();
        }
        let mut all = audit(root);
        memory(&mut all, root, None);
        assert_eq!(all.items.len(), 2);
        assert!(
            all.items[0]
                .message
                .contains("memory/_workspace/MEMORY.md: 205 lines")
        );
        assert!(
            all.items[1]
                .message
                .contains("memory/api/MEMORY.md: 1 lines (26 KB)")
        );

        let mut api = audit(root);
        memory(&mut api, root, Some("api"));
        assert_eq!(api.items.len(), 1);
        assert_eq!(api.items[0].message, all.items[1].message);
    }

    #[test]
    fn budgets_count_imports_for_claude_and_report_missing_references() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let notes = root.join("archive/workspaces/app");
        let repo = root.join("app/api");
        let imported = notes.join("docs/api.md");
        fs::create_dir_all(imported.parent().unwrap()).unwrap();
        fs::create_dir_all(&repo).unwrap();
        fs::write(&imported, "x".repeat(2000)).unwrap();
        fs::write(repo.join("AGENTS.md"), "# Team\n").unwrap();
        fs::write(
            repo.join("CLAUDE.local.md"),
            format!(
                "@AGENTS.md\n@{}\nSee [this](docs/missing.md).\n```\n@docs/ignored.md\n```\n",
                imported.display()
            ),
        )
        .unwrap();
        let ctx = Context {
            shared_dir: root.join("archive/shared"),
            notes: &notes,
            workspace: root.join("app"),
            repositories: vec![("api", repo)],
            home: root.join("home"),
            codex: root.join("codex"),
        };
        let mut audit = audit(&ctx.workspace);
        ctx.budgets(&mut audit, &["claude", "codex"], 1500);
        ctx.references(&mut audit);
        ctx.precedence(&mut audit, true);
        assert_eq!(audit.items.len(), 2);
        assert!(
            audit.items[0]
                .message
                .starts_with("combined claude instructions for api")
        );
        assert!(audit.items[1].message.contains("docs/missing.md"));
        assert!(
            audit
                .items
                .iter()
                .all(|finding| finding.suggestion.is_some())
        );
    }

    #[test]
    fn instruction_budgets_sum_global_workspace_and_repository_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shared_dir = root.join("archive/shared");
        let notes = root.join("archive/workspaces/app");
        let workspace = root.join("app");
        let repo = workspace.join("api");
        let codex = root.join("codex");
        for (path, size) in [
            (shared_dir.join("claude/CLAUDE.md"), 12000),
            (notes.join("AGENTS.md"), 10000),
            (repo.join("AGENTS.md"), 15000),
        ] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x".repeat(size)).unwrap();
        }
        fs::create_dir(&codex).unwrap();
        fs::write(codex.join("config.toml"), "project_doc_max_bytes = 65536\n").unwrap();
        let ctx = Context {
            shared_dir,
            notes: &notes,
            workspace,
            repositories: vec![("api", repo)],
            home: root.join("home"),
            codex,
        };
        let mut result = audit(&ctx.workspace);
        ctx.budgets(&mut result, &["claude", "codex"], 32768);
        assert_eq!(result.items.len(), 1);
        assert!(
            result.items[0]
                .message
                .starts_with("combined claude instructions for api")
        );
    }

    #[test]
    fn detects_missing_docs_and_conflicting_instruction_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let notes = root.join("archive/workspaces/app");
        let workspace = root.join("app");
        let repo = workspace.join("api");
        fs::create_dir_all(notes.join("docs")).unwrap();
        fs::create_dir_all(&repo).unwrap();
        std::os::unix::fs::symlink(notes.join("docs"), workspace.join("docs")).unwrap();
        fs::write(notes.join("docs/existing.md"), "Shared guide").unwrap();
        fs::write(
            repo.join("AGENTS.md"),
            "\
@docs/missing-import.md
@docs/existing.md
See [guide](docs/missing-guide.md) and `docs/missing-inline.md`.
Ping @maintainer for review.
```markdown
@docs/inside-fence.md
`docs/also-inside-fence.md`
```
",
        )
        .unwrap();
        fs::write(repo.join("CLAUDE.md"), "Different rules").unwrap();
        fs::write(repo.join("CLAUDE.local.md"), "Local notes").unwrap();
        let ctx = Context {
            shared_dir: root.join("archive/shared"),
            notes: &notes,
            workspace,
            repositories: vec![("api", repo.clone())],
            home: root.join("home"),
            codex: root.join("codex"),
        };
        let mut references = audit(&ctx.workspace);
        ctx.references(&mut references);
        assert_eq!(references.items.len(), 3);
        for missing in ["missing-import.md", "missing-guide.md", "missing-inline.md"] {
            assert!(
                references
                    .items
                    .iter()
                    .any(|item| item.message.contains(missing))
            );
        }

        let mut conflicts = audit(&ctx.workspace);
        ctx.precedence(&mut conflicts, true);
        assert_eq!(conflicts.items.len(), 2);
        assert!(
            conflicts.items[0]
                .message
                .contains("both AGENTS.md and CLAUDE.md exist")
        );
        assert!(
            conflicts.items[1]
                .message
                .contains("AGENTS.md and CLAUDE.local.md coexist")
        );
        fs::write(repo.join("CLAUDE.md"), "@AGENTS.md").unwrap();
        fs::write(repo.join("CLAUDE.local.md"), "@AGENTS.md").unwrap();
        conflicts.items.clear();
        ctx.precedence(&mut conflicts, true);
        assert!(conflicts.items.is_empty());
    }
}
