use crate::{Result, config::AgentProfile, manifest, program};
use std::{env, path::Path};

const KNOWN: &[&str] = &["claude", "codex", "copilot"];

pub(crate) fn installed(program: &str) -> bool {
    program::find(program, env::var_os("PATH").as_deref()).is_some()
}

pub(crate) fn implicit_codex(dir: &Path, profile: &AgentProfile) -> Result<bool> {
    Ok(profile.selected.is_none()
        && installed("codex")
        && manifest::Archive::load(dir)?.requires("codex"))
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
        println!("   Claude memory: synced for managed workspaces");
    } else {
        println!("   Claude memory: sync disabled");
    }
    println!("   Codex memory: not synced · Copilot memory: managed by GitHub");
    println!("   change: eng setup --agents claude,codex,copilot --claude-memory off");
    Ok(())
}
