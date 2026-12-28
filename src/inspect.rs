//! Local comparisons for the dashboard and repository diffs. No fetch or index writes.
use crate::{
    Error, Result,
    archive_overview::{self, File, Overview},
    checkout, config,
    git::Repository,
    log,
    picker::changes::{self, Diff},
    style::Style,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Direction {
    Blocked,
    Incoming,
    Outgoing,
    Local,
    Unknown,
}

#[derive(Clone)]
pub(crate) struct Item {
    pub direction: Direction,
    pub source: String,
    pub title: String,
    pub description: String,
    file: Option<(PathBuf, String, bool)>,
}

impl Item {
    pub fn heading(&self, style: &Style) -> String {
        let (icon, name) = match self.direction {
            Direction::Blocked => (style.error_icon(), "Blocked"),
            Direction::Incoming => (style.behind(), "Incoming"),
            Direction::Outgoing => (style.ahead(), "Outgoing"),
            Direction::Local => (style.present(), "Local"),
            Direction::Unknown => (style.warning_icon(), "Not compared"),
        };
        format!("{icon} {name} · {}", self.source)
    }

    pub fn automatic(&self) -> bool {
        self.source != "Archive" && self.direction == Direction::Incoming
    }
    pub fn has_patch(&self) -> bool {
        self.file.is_some()
    }
    pub fn patch(&self) -> Vec<Diff> {
        let Some((root, path, untracked)) = &self.file else {
            return Vec::new();
        };
        match read_patch(root, path, *untracked, self.direction) {
            Ok(text) => changes::parse(&text),
            Err(reason) => vec![Diff::Note(reason.into())],
        }
    }
}

fn read_patch(
    root: &Path,
    path: &str,
    untracked: bool,
    direction: Direction,
) -> std::result::Result<String, &'static str> {
    const LIMIT: u64 = 128 * 1024;
    const HIDDEN: &str = "Preview hidden · potentially sensitive content.";
    const LARGE: &str = "Preview hidden · large file or patch.";
    const FAILED: &str = "Could not read the file difference. Refresh the dashboard.";
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if path.contains('\u{fffd}')
        || path.chars().any(char::is_control)
        || name.starts_with(".env")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.starts_with("id_")
        || [".npmrc", ".netrc", ".pypirc", "credentials", "auth.json"].contains(&name.as_str())
        || name.contains("secret")
        || name.contains("credential")
    {
        return Err(HIDDEN);
    }
    let spec = format!(":(top,literal){path}");
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
    ];
    match direction {
        Direction::Local if untracked => {
            let file = root.join(path);
            let meta = file.symlink_metadata().map_err(|_| FAILED)?;
            if !meta.is_file()
                || !file
                    .canonicalize()
                    .map_err(|_| FAILED)?
                    .starts_with(root.canonicalize().map_err(|_| FAILED)?)
            {
                return Err(HIDDEN);
            }
            if meta.len() > LIMIT {
                return Err(LARGE);
            }
            args.extend(["--no-index", "--", "/dev/null", path]);
        }
        Direction::Local => args.extend(["HEAD", "--", &spec]),
        Direction::Incoming => args.extend(["HEAD...@{upstream}", "--", &spec]),
        Direction::Outgoing => args.extend(["@{upstream}...HEAD", "--", &spec]),
        _ => return Err(FAILED),
    }
    let mut child = Repository::new(root)
        .command(&args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| FAILED)?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(LIMIT + 1)
        .read_to_end(&mut data);
    if read.is_err() || data.len() as u64 > LIMIT {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| FAILED)?;
    if data.len() as u64 > LIMIT
        || data.iter().filter(|&&b| b == b'\n').count() > 1500
        || data.split(|&b| b == b'\n').any(|line| line.len() > 4096)
    {
        return Err(LARGE);
    }
    if read.is_err() || !(status.success() || untracked && status.code() == Some(1)) {
        return Err(FAILED);
    }
    if data
        .split(|&b| b == b'\n')
        .any(crate::secret_scan::contains_secret)
    {
        return Err(HIDDEN);
    }
    let text = std::str::from_utf8(&data).map_err(|_| "Binary or non-UTF-8 file.")?;
    Ok(log::sanitize(text))
}

#[derive(Default)]
pub(crate) struct Request {
    items: Vec<Item>,
    repos: Vec<(PathBuf, String, String)>,
}

impl Request {
    pub fn archive(
        root: &Path,
        overview: Option<&Overview>,
        workspace: Option<&str>,
        repo: Option<&str>,
    ) -> Self {
        let mut request = Self::default();
        if let Some(view) = overview {
            request.add(root, view, "Archive", |path| {
                workspace.is_none_or(|name| {
                    repo.map_or_else(
                        || archive_overview::area(path) == name,
                        |folder| archive_overview::in_repo(path, name, folder),
                    )
                })
            });
        } else {
            request.note(
                Direction::Unknown,
                "Archive",
                "Status unavailable",
                "Run Check for details.",
            );
        }
        request
    }
    pub fn code(&mut self, work: &config::Workspace, repo: Option<&str>, prefix: Option<&str>) {
        for entry in &work.repos {
            if repo.is_none_or(|name| name == entry.folder) {
                self.repos.push((
                    work.directory.join(&entry.folder),
                    entry.url.clone(),
                    prefix.map_or_else(
                        || entry.folder.clone(),
                        |ws| format!("{ws}/{}", entry.folder),
                    ),
                ));
            }
        }
    }
    fn note(&mut self, direction: Direction, source: &str, title: &str, description: &str) {
        self.items.push(Item {
            direction,
            source: source.into(),
            title: title.into(),
            description: description.into(),
            file: None,
        });
    }
    fn add(&mut self, root: &Path, view: &Overview, source: &str, include: impl Fn(&str) -> bool) {
        let code = source != "Archive";
        let mut add = |file: &File, direction: Direction, description: &str| {
            if !include(&file.path) {
                return;
            }
            let mark = match file.change {
                archive_overview::Change::Added => "A",
                archive_overview::Change::Modified => "M",
                archive_overview::Change::Deleted => "D",
                archive_overview::Change::Unmerged => "U",
            };
            self.items.push(Item {
                direction,
                source: source.into(),
                title: format!(
                    "{mark}  {}",
                    log::sanitize(&file.path).replace(['\n', '\t'], " ")
                ),
                description: description.into(),
                file: Some((root.to_owned(), file.path.clone(), file.untracked)),
            });
        };
        if let Some(branch) = &view.branch {
            for file in &branch.incoming {
                add(
                    file,
                    Direction::Incoming,
                    &format!(
                        "From {} · last fetch {}",
                        log::sanitize(&branch.name),
                        view.fetched.as_deref().unwrap_or("unknown")
                    ),
                );
            }
            for file in &branch.outgoing {
                add(
                    file,
                    Direction::Outgoing,
                    if code {
                        "Local commits · Sync never pushes project code."
                    } else {
                        "Saved commits · sending updates the whole archive branch."
                    },
                );
            }
        }
        for file in view.local.values().flatten() {
            add(
                file,
                Direction::Local,
                if code {
                    "Working tree · Sync leaves local edits in place."
                } else {
                    "Not saved yet · review before committing."
                },
            );
        }
    }
    pub fn load(mut self, cancelled: impl Fn() -> bool) -> Vec<Item> {
        for (root, url, name) in std::mem::take(&mut self.repos) {
            if cancelled() {
                return Vec::new();
            }
            let source = format!("Code · {name}");
            match checkout::validate(&root, &url) {
                Ok(Some(checkout::Problem::DifferentOrigin(origin))) => {
                    let current = checkout::display_url(&origin);
                    let registered = checkout::display_url(&url);
                    self.note(Direction::Blocked,&source,"Git remote mismatch",
                        &format!("Current origin\n{current}\nRegistered origin\n{registered}\nSync cannot update this checkout safely. Run Check to review a repair."));
                }
                Ok(None) if !root.join(".git").exists() => self.note(
                    Direction::Unknown,
                    &source,
                    "Not cloned",
                    "Preview Sync to see the clone destination.",
                ),
                Ok(None) => match Overview::load(&root, true) {
                    Ok(view) => {
                        self.add(&root, &view, &source, |_| true);
                        if view.branch.is_none() {
                            self.note(
                                Direction::Unknown,
                                &source,
                                "No upstream",
                                "Cannot compare this branch with a remote.",
                            )
                        }
                    }
                    Err(_) => self.note(
                        Direction::Unknown,
                        &source,
                        "Status unavailable",
                        "Run Check for this repository.",
                    ),
                },
                _ => self.note(
                    Direction::Blocked,
                    &source,
                    "Checkout needs attention",
                    "Run Check to verify this checkout before syncing.",
                ),
            }
        }
        self.items
            .sort_by_key(|item| (item.direction, item.source == "Archive"));
        self.items
    }
}

pub(crate) fn print(
    root: &Path,
    name: &str,
    repo: &str,
    config: &config::Config,
    memory: bool,
    patch: bool,
    style: &Style,
) -> Result<()> {
    let work = config::Workspace::read(
        &root.join("workspaces").join(name),
        name,
        config,
        &config::workspace_paths()?,
    )?;
    if !work.repos.iter().any(|entry| entry.folder == repo) {
        return Err(Error::usage(
            "diff",
            format!("Unknown repository: {repo} in {name}"),
        ));
    }
    let overview = Overview::load(root, memory)?;
    let mut request = Request::archive(root, Some(&overview), Some(name), Some(repo));
    request.code(&work, Some(repo), None);
    let items = request.load(|| false);
    println!(" {name}/{repo} · last known references");
    if items.is_empty() {
        println!(" No file changes found.");
    }
    for item in items {
        println!(
            " {}\n   {}\n   {}",
            item.heading(style),
            item.title,
            item.description
        );
        if patch && let Some((root, path, untracked)) = &item.file {
            println!(
                "{}",
                read_patch(root, path, *untracked, item.direction).unwrap_or_else(str::to_owned)
            );
        }
    }
    Ok(())
}
