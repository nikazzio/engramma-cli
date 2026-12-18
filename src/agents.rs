use crate::{Result, config::AgentProfile, storage};
use std::{env, fs, os::unix::fs::PermissionsExt, path::Path};

const KNOWN: &[&str] = &["claude", "codex", "copilot"];

pub(crate) fn installed(program: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| {
        fs::metadata(dir.join(program))
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    })
}

pub(crate) fn report(dir: &Path, profile: &AgentProfile) -> Result<()> {
    let implicit_codex = if profile.selected.is_none() && installed("codex") {
        let requirements = storage::read_optional(&dir.join("global/requires.txt"))?;
        requirements.lines().any(|line| {
            let entry = line.split_once('#').map_or(line, |(entry, _)| entry);
            entry.split_whitespace().next() == Some("codex")
        })
    } else {
        false
    };
    for &agent in KNOWN {
        let active = profile.selected.as_ref().map_or_else(
            || agent == "claude" || (agent == "codex" && implicit_codex),
            |selected| selected.split(',').any(|name| name == agent),
        );
        let status = if active {
            if installed(agent) {
                "active"
            } else {
                "active · program to install"
            }
        } else {
            "disabled"
        };
        println!("  {agent:<8} {status}");
    }
    if profile.claude_memory {
        println!("  Claude memory: synced for managed workspaces");
    } else {
        println!("  Claude memory: sync disabled");
    }
    println!("  Codex memory: not synced");
    println!("  Copilot memory: managed by GitHub");
    println!(
        "  Change the selection with eng setup --agents claude,codex,copilot --claude-memory off"
    );
    Ok(())
}
