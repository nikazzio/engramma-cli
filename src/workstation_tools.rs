use crate::{
    Result, config,
    mise::Mise,
    program,
    style::{shell_path, shell_quote},
    terminal_prompt,
    workspace_checks::{Audit, Mode, Status},
};
pub(crate) const OTHER_COMMANDS: &str = "other commands";
use std::{
    collections::BTreeSet,
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) fn ensure_mise(audit: &mut Audit, interactive: bool) -> Result<Option<Mise>> {
    if let Some(mise) = Mise::load() {
        return Ok(Some(mise));
    }
    let install = "curl https://mise.run | sh";
    if audit.mode == Mode::Apply && interactive
        && matches!(terminal_prompt::read("mise is not installed. Would you like to install it now with its official installer (curl https://mise.run | sh)? [Y/n]")?.as_str(), "" | "y" | "yes")
    {
        let fetched = Command::new("curl").args(["-fsSL", "--max-time", "120", "https://mise.run"]).output()?;
        if fetched.status.success() {
            use std::io::Write;
            let mut child = Command::new("timeout").args(["300", "sh"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
            if let Some(mut stdin) = child.stdin.take() { stdin.write_all(&fetched.stdout)?; }
            let result = child.wait_with_output()?;
            if result.status.success() && let Some(mise) = Mise::load() {
                audit.notice(None, Status::Done, "mise installed");
                return Ok(Some(mise));
            }
        }
    }
    audit.notice(
        None,
        Status::Problem,
        "mise not installed: it is needed for the programs and versions of each workspace",
    );
    audit.suggest(install);
    Ok(None)
}

pub(crate) fn report(
    audit: &mut Audit,
    requirements: &str,
    mise: Option<&Mise>,
    explicit: bool,
    interactive: bool,
) -> Result<()> {
    let path = env::var_os("PATH");
    let mut seen = BTreeSet::new();
    let mut missing: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in requirements.lines() {
        let (entry, hint) = line.split_once('#').unwrap_or((line, ""));
        let hint = hint.trim();
        let mut fields = entry.split_whitespace();
        let Some(name) = fields.next().filter(|name| seen.insert(*name)) else {
            continue;
        };
        if explicit && matches!(name, "claude" | "codex" | "copilot") {
            continue;
        }
        let optional = fields.next() == Some("optional");
        let present = || {
            mise.map_or_else(
                || program::find(name, path.as_deref()).is_some(),
                |mise| mise.has_program(name),
            )
        };
        let suffix = if hint.is_empty() {
            String::new()
        } else {
            format!(" ({hint})")
        };
        if present() {
            audit.notice(None, Status::Fine, name);
            duplicates(audit, name, hint, mise)?;
        } else if optional {
            audit.private(
                None,
                Status::Fine,
                format!("{name} missing, optional{suffix}"),
                Some(format!("{name} missing, optional")),
            );
        } else {
            if interactive && audit.mode == Mode::Apply && offered(audit, name, hint)? && present()
            {
                audit.private(
                    None,
                    Status::Done,
                    format!("{name} installed with {hint}"),
                    Some(format!("{name} installed")),
                );
                continue;
            }
            audit.private_problem(
                format!("{name} not installed{suffix}"),
                format!("{name} not installed"),
            );
            if let Some((_, commands)) = missing.iter_mut().find(|(key, _)| *key == hint) {
                commands.push(name);
            } else {
                missing.push((hint, vec![name]));
            }
        }
    }
    if !missing.is_empty() {
        let start = audit.items.len();
        for (index, (hint, names)) in missing.into_iter().enumerate() {
            let remedy = if hint.is_empty() {
                format!(
                    "install {} (global/requires.txt does not say how)",
                    names.join(", ")
                )
            } else {
                format!("{hint} (install {})", names.join(", "))
            };
            audit.private(None, Status::Info, format!("{}. {remedy}", index + 1), None);
        }
        for item in &mut audit.items[start..] {
            item.section = Some(OTHER_COMMANDS);
        }
    }
    Ok(())
}

pub(crate) fn offered(audit: &mut Audit, name: &str, hint: &str) -> Result<bool> {
    let first = hint.split_whitespace().next();
    let path = env::var_os("PATH");
    if first.is_none_or(|command| program::find(command, path.as_deref()).is_none()) {
        return Ok(false);
    }
    if !matches!(
        terminal_prompt::read(&format!("{name} is missing: run {hint} ? [y/N]"))?.as_str(),
        "y" | "yes"
    ) {
        return Ok(false);
    }
    let output = Command::new("timeout")
        .args(["600", "bash", "-c", hint])
        .stdin(Stdio::null())
        .output()?;
    let diagnostic = [output.stdout, output.stderr].concat();
    if !diagnostic.is_empty() {
        audit.private(
            None,
            Status::Info,
            String::from_utf8_lossy(&diagnostic).trim().to_owned(),
            None,
        );
    }
    Ok(output.status.success())
}

fn duplicates(
    audit: &mut Audit,
    program_name: &str,
    hint: &str,
    mise: Option<&Mise>,
) -> Result<()> {
    let path = mise
        .and_then(Mise::path)
        .map(std::ffi::OsStr::to_owned)
        .or_else(|| env::var_os("PATH"));
    let Some(path) = path else {
        return Ok(());
    };
    let mut copies = Vec::new();
    let mut seen = BTreeSet::new();
    for name in std::iter::once(program_name).chain((program_name == "fd").then_some("fdfind")) {
        for dir in env::split_paths(&path) {
            let file = dir.join(name);
            if file.to_string_lossy().contains("/shims/") || !program::executable(&file) {
                continue;
            }
            if let Ok(actual) = file.canonicalize()
                && seen.insert(actual.clone())
            {
                copies.push(actual);
            }
        }
    }
    let Some(first) = copies.first().filter(|_| copies.len() > 1) else {
        return Ok(());
    };
    let keep = if hint.contains("mise") {
        copies
            .iter()
            .find(|copy| copy.to_string_lossy().contains("/mise/installs/"))
            .unwrap_or(first)
    } else {
        first
    };
    let first_expected = first == keep;
    audit.notice(
        None,
        if first_expected {
            Status::Warning
        } else {
            Status::Problem
        },
        format!(
            "{program_name}: {} installations found; the expected one is {}the first detected",
            copies.len(),
            if first_expected { "" } else { "not " }
        ),
    );
    for copy in &copies {
        let expected = copy == keep;
        audit.notice(
            None,
            Status::Info,
            format!(
                "{} {}",
                config::short(copy),
                if expected {
                    "expected copy"
                } else {
                    "other copy"
                }
            ),
        );
        if !expected {
            audit.notice(
                None,
                Status::Info,
                format!(
                    "optional, remove the extra copy of {program_name}: {}",
                    removal(copy)
                ),
            );
            for hint in credentials(program_name, copy)? {
                audit.private(None, Status::Info, hint, None);
            }
        }
    }
    Ok(())
}

fn removal(path: &Path) -> String {
    let text = path.to_string_lossy();
    if path.starts_with(config::home().join(".nvm")) {
        return "rm -rf ~/.nvm (all of nvm, with its node versions and packages)".into();
    }
    if let Some((prefix, package)) = text.split_once("/lib/node_modules/") {
        let components = package
            .split('/')
            .take(if package.starts_with('@') { 2 } else { 1 })
            .collect::<Vec<_>>()
            .join("/");
        return format!(
            "{}/bin/npm uninstall -g {components}",
            shell_path(Path::new(prefix))
        );
    }
    if let Some((_, package)) = text.split_once("/mise/installs/") {
        let package = package.split('/').next().unwrap_or_default();
        let package = package
            .strip_prefix("npm-")
            .map_or_else(|| package.to_owned(), |value| format!("npm:{value}"));
        return format!("mise unuse -g {package} && mise uninstall --all {package}");
    }
    if path.starts_with(config::home()) {
        return format!("rm {}", shell_path(path));
    }
    if ["/usr", "/bin", "/sbin", "/opt"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
    {
        let shortened = text.strip_prefix("/usr").map(PathBuf::from);
        for candidate in std::iter::once(path).chain(shortened.as_deref()) {
            let output = Command::new("dpkg")
                .arg("-S")
                .arg(candidate)
                .stderr(Stdio::null())
                .output();
            if let Ok(result) = output
                && result.status.success()
                && let Some((package, _)) = String::from_utf8_lossy(&result.stdout).split_once(':')
            {
                return format!("sudo apt remove {package}");
            }
        }
    }
    format!(
        "remove {} with the tool that installed it",
        shell_path(path)
    )
}

fn credentials(program: &str, path: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args([
            "config",
            "--global",
            "--get-regexp",
            r"^credential\..*helper$",
        ])
        .stderr(Stdio::null())
        .output()?;
    let path = path.to_string_lossy();
    let command = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    Ok(String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| {
        let (key, value) = line.split_once(' ')?;
        (value.contains(path.as_ref())).then(|| format!(
            "git config --global --replace-all {} {} {} (the credential helper must point to the {program} that stays)",
            shell_quote(key), command(&value.replace(path.as_ref(), program)), command(&path),
        ))
    }).collect())
}
