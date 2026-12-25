use crate::{
    links,
    workspace_checks::{Audit, Mode, Status},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub(crate) struct Observation {
    pub(crate) scope: String,
    pub(crate) file: PathBuf,
    pub(crate) status: &'static str,
    pub(crate) reason: &'static str,
}

fn entries(root: &Path) -> BTreeMap<PathBuf, bool> {
    fn walk(base: &Path, path: &Path, files: &mut BTreeMap<PathBuf, bool>) {
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let item = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(base, &item, files);
            } else if let Ok(relative) = item.strip_prefix(base) {
                files.insert(relative.to_owned(), kind.is_file());
            }
        }
    }
    let mut files = BTreeMap::new();
    if root.is_dir() && !root.is_symlink() {
        walk(root, root, &mut files);
    }
    files
}

pub(crate) fn scope(
    audit: &mut Audit,
    archive: &Path,
    archived: &Path,
    project: &Path,
    key: &str,
    enabled: bool,
) {
    let dir = crate::config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
    let local = crate::project_destinations::memory_link(&dir, project);
    let managed = fs::read_link(&local).is_ok_and(|target| target == archived);
    let foreign = local.is_symlink() && !managed;
    let here = entries(&local);
    let there = entries(archived);
    let label = if key == "_workspace" {
        "workspace memory".into()
    } else {
        format!("memory of {key}")
    };
    let conflict = here.iter().any(|(name, regular)| {
        *regular
            && there.get(name) == Some(&true)
            && !links::same_bytes(&local.join(name), &archived.join(name))
    });
    let special = here.values().chain(there.values()).any(|regular| !regular);
    let had_issue = audit.items.len();
    if enabled {
        if special {
            audit.notice(
                None,
                Status::Problem,
                format!("{label}: items of unsupported type"),
            );
        } else if foreign {
            audit.notice(
                None,
                Status::Problem,
                format!("{label}: directory linked elsewhere"),
            );
        } else if archived.is_dir() || !here.is_empty() || managed {
            audit.link(archive, archived, &local, None, &label, true);
        }
    }
    let failed = audit.items[had_issue..]
        .iter()
        .any(|item| item.status == Status::Problem);
    let linked = fs::read_link(&local).is_ok_and(|target| target == archived);
    let scope = format!("{}/{}", audit.name, key);
    let files = here.keys().chain(there.keys()).collect::<BTreeSet<_>>();
    if files.is_empty() && enabled && !foreign && !failed {
        audit.memory.push(Observation {
            status: "identical",
            scope: scope.clone(),
            file: Default::default(),
            reason: "no memory found",
        });
    }
    for file in files {
        let local_file = local.join(file);
        let archived_file = archived.join(file);
        let (status, reason) = if !enabled {
            ("excluded", "memory sync is off")
        } else if here.get(file) == Some(&false) || there.get(file) == Some(&false) {
            ("excluded", "unsupported file type")
        } else if here.contains_key(file)
            && there.contains_key(file)
            && !links::same_bytes(&local_file, &archived_file)
        {
            ("conflict", "local and archive versions differ")
        } else if here.contains_key(file) && there.contains_key(file) {
            ("identical", "")
        } else if here.contains_key(file)
            && archived_file.is_file()
            && links::same_bytes(&local_file, &archived_file)
        {
            (
                "copied",
                if failed {
                    "link failed; see the workspace diagnosis"
                } else {
                    ""
                },
            )
        } else if here.contains_key(file) && (failed || conflict || special) {
            (
                "blocked",
                if conflict {
                    "another file in conflict in the same scope"
                } else {
                    "link failed; see the workspace diagnosis"
                },
            )
        } else if here.contains_key(file) && audit.mode != Mode::Apply {
            ("to copy", "")
        } else if here.contains_key(file) {
            ("blocked", "file changed during acquisition")
        } else if managed {
            ("already linked", "")
        } else if linked {
            ("available", "")
        } else if conflict || foreign || special {
            ("blocked", "another file in conflict in the same scope")
        } else {
            ("to link", "")
        };
        audit.memory.push(Observation {
            scope: scope.clone(),
            file: file.clone(),
            status,
            reason,
        });
    }
}

pub(crate) fn unregistered(audit: &mut Audit, memory: &Path, registered: &BTreeSet<&str>) {
    for entry in crate::workspace_checks::files(memory) {
        let name = entry.file_name().unwrap_or_default();
        let name = name.to_string_lossy();
        if registered.contains(name.as_ref()) {
            continue;
        }
        if !entry.is_dir() || entry.is_symlink() {
            audit.memory.push(Observation {
                scope: audit.name.clone(),
                file: PathBuf::from(name.as_ref()),
                status: "excluded",
                reason: "item outside a declared scope",
            });
        } else {
            for file in entries(&entry).into_keys() {
                audit.memory.push(Observation {
                    scope: format!("{}/{name}", audit.name),
                    file,
                    status: "excluded",
                    reason: "scope not declared in the workspace",
                });
            }
        }
    }
}
