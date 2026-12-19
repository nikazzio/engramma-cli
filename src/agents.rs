use crate::{Result, config::AgentProfile, program, storage};
use std::{env, path::Path};

const KNOWN: &[&str] = &["claude", "codex", "copilot"];

pub(crate) fn installed(program: &str) -> bool {
    program::find(program, env::var_os("PATH").as_deref()).is_some()
}

pub(crate) fn implicit_codex(dir: &Path, profile: &AgentProfile) -> Result<bool> {
    Ok(if profile.selected.is_none() && installed("codex") {
        let requirements = storage::read_optional(&dir.join("global/requires.txt"))?;
        requirements.lines().any(|line| {
            let entry = line.split_once('#').map_or(line, |(entry, _)| entry);
            entry.split_whitespace().next() == Some("codex")
        })
    } else {
        false
    })
}

pub(crate) fn report(
    dir: &Path,
    profile: &AgentProfile,
    style: &crate::style::Style,
) -> Result<()> {
    let implicit_codex = implicit_codex(dir, profile)?;
    crate::report::command_title("agents", "", style);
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
        let mark = if active {
            style.ok(style.present())
        } else {
            style.dim(style.absent())
        };
        println!(
            "   {mark} {} {}",
            style.text(&format!("{agent:<8}")),
            style.dim(status)
        );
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
