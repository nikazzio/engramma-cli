use crate::{
    Result, config,
    mise::Mise,
    program, storage,
    workspace_checks::{Audit, Mode, Status},
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use toml_edit::{DocumentMut, Item};

const NAME: &str = "code-review-graph";

fn shim(path: &Path) -> bool {
    path == config::home().join(".local/share/mise/shims/code-review-graph")
        || config::variable("XDG_DATA_HOME")
            .is_some_and(|root| path == Path::new(&root).join("mise/shims").join(NAME))
        || config::variable("MISE_DATA_DIR")
            .is_some_and(|root| path == Path::new(&root).join("shims").join(NAME))
}

fn direct(found: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = found.filter(|p| p.is_absolute() && !shim(p)) {
        return Some(path);
    }
    let mise = Mise::load()?;
    let output = Command::new("timeout")
        .current_dir(config::home())
        .arg("5")
        .arg(mise.executable())
        .args(["which", NAME])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let path = PathBuf::from(std::str::from_utf8(&output.stdout).ok()?.trim());
    (output.status.success() && path.is_absolute() && !shim(&path) && program::executable(&path))
        .then_some(path)
}

// Return a command only when Codex needs a new registration.
pub(super) fn registration(
    audit: &mut Audit,
    file: &Path,
    found: Option<PathBuf>,
) -> Result<Option<PathBuf>> {
    let snapshot = storage::Snapshot::read(file)?;
    let Ok(mut doc) = snapshot.text()?.unwrap_or_default().parse::<DocumentMut>() else {
        audit.notice(
            None,
            Status::Problem,
            "Cannot inspect code-review-graph: invalid Codex TOML",
        );
        return Ok(None);
    };
    let Some(server) = doc
        .get_mut("mcp_servers")
        .and_then(|servers| servers.get_mut(NAME))
    else {
        let path = direct(found);
        if path.is_none() {
            audit.notice(
                None,
                Status::Problem,
                "Cannot locate a direct code-review-graph executable for Codex",
            );
        }
        return Ok(path);
    };
    if server.get("enabled").and_then(Item::as_bool) == Some(false) || server.get("url").is_some() {
        audit.notice(
            None,
            Status::Info,
            "Codex code-review-graph is disabled or remote; skipping local startup",
        );
        return Ok(None);
    }
    let Some(command) = server.get("command").and_then(Item::as_str) else {
        audit.notice(
            None,
            Status::Problem,
            "Codex code-review-graph is missing its command",
        );
        return Ok(None);
    };
    let path = Path::new(command);
    if shim(path) || command == NAME {
        let Some(resolved) = direct(found) else {
            audit.notice(None, Status::Problem, "Cannot resolve code-review-graph outside mise shims; check the global installation");
            return Ok(None);
        };
        match audit.mode {
            Mode::Check => audit.notice(None, Status::Problem, "Codex code-review-graph can depend on project mise trust; run eng setup to register the direct executable"),
            Mode::Dry => audit.notice(None, Status::Planned, "Would register the direct code-review-graph executable in Codex"),
            Mode::Apply => {
                let Some(command) = resolved.to_str() else {
                    audit.notice(None, Status::Problem, "Cannot encode code-review-graph path in Codex TOML");
                    return Ok(None);
                };
                let mut replacement = toml_edit::Value::from(command);
                *replacement.decor_mut() = server["command"].as_value().unwrap().decor().clone();
                server["command"] = Item::Value(replacement);
                if snapshot.publish(doc.to_string().as_bytes()).is_ok() {
                    audit.notice(None, Status::Done, "Registered the direct code-review-graph executable in Codex");
                } else {
                    audit.notice(None, Status::Problem, "Cannot safely update code-review-graph in Codex");
                }
            }
        }
    } else if audit.mode == Mode::Check {
        let args = server.get("args").and_then(Item::as_array).and_then(|a| {
            a.iter()
                .map(toml_edit::Value::as_str)
                .collect::<Option<Vec<_>>>()
        });
        if path.is_absolute() && !program::executable(path) {
            audit.notice(
                None,
                Status::Problem,
                "Codex code-review-graph executable is missing or not executable",
            );
        } else if !path.is_absolute()
            && program::find(command, std::env::var_os("PATH").as_deref()).is_none()
        {
            audit.notice(
                None,
                Status::Problem,
                "Codex code-review-graph command is unavailable",
            );
        } else if direct(found).as_deref() != Some(path) {
            audit.notice(
                None,
                Status::Warning,
                "Custom Codex code-review-graph command; startup not checked",
            );
        } else if let Some(args) = args.filter(|a| a.first() == Some(&"serve")) {
            let seconds = server
                .get("startup_timeout_sec")
                .and_then(Item::as_integer)
                .unwrap_or(10)
                .clamp(1, 30) as u64;
            match probe(path, &args, Duration::from_secs(seconds)) {
                Ok(()) => audit.notice(
                    None,
                    Status::Fine,
                    "Codex code-review-graph MCP initialized",
                ),
                Err(reason) => audit.notice(
                    None,
                    Status::Problem,
                    format!("Codex code-review-graph MCP: {reason}"),
                ),
            }
        } else {
            audit.notice(
                None,
                Status::Problem,
                "Codex code-review-graph requires a serve command",
            );
        }
    } else {
        audit.notice(
            None,
            Status::Fine,
            "MCP code-review-graph registered in Codex",
        );
    }
    Ok(None)
}

fn probe(path: &Path, args: &[&str], timeout: Duration) -> std::result::Result<(), &'static str> {
    let dir = tempfile::tempdir().map_err(|_| "cannot prepare temporary directory")?;
    let mut child = Command::new(path)
        .args(args)
        .current_dir(dir.path())
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "cannot start server")?;
    let result = initialize(&mut child, timeout);
    if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.wait();
    result
}

fn initialize(child: &mut Child, timeout: Duration) -> std::result::Result<(), &'static str> {
    let input = child.stdin.as_mut().unwrap();
    let output = child.stdout.as_mut().unwrap();
    let request = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},
        "clientInfo":{"name":"engramma","version":env!("CARGO_PKG_VERSION")}
    }});
    writeln!(input, "{request}").map_err(|_| "cannot send initialize request")?;
    let deadline = Instant::now() + timeout;
    let mut pending = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let wait = Timespec::try_from(remaining).unwrap();
        let mut fds = [PollFd::new(output, PollFlags::IN)];
        if remaining.is_zero()
            || poll(&mut fds, Some(&wait)).map_err(|_| "cannot poll server")? == 0
        {
            return Err("initialize timed out");
        }
        let n = output
            .read(&mut buffer)
            .map_err(|_| "cannot read server response")?;
        if n == 0 {
            return Err("server exited before initialization");
        }
        pending.extend_from_slice(&buffer[..n]);
        if pending.len() > 1024 * 1024 {
            return Err("initialize response too large");
        }
        while let Some(end) = pending.iter().position(|b| *b == b'\n') {
            let msg: Value =
                serde_json::from_slice(&pending[..end]).map_err(|_| "invalid JSON response")?;
            pending.drain(..=end);
            if msg["jsonrpc"] != "2.0" {
                return Err("invalid JSON-RPC response");
            }
            if msg.get("id").is_none() && msg["method"].is_string() {
                continue;
            }
            let result = &msg["result"];
            if msg["id"] != 1
                || msg.get("error").is_some()
                || result["protocolVersion"] != request["params"]["protocolVersion"]
                || !result["capabilities"].is_object()
                || !result["serverInfo"]["name"].is_string()
                || !result["serverInfo"]["version"].is_string()
            {
                return Err("invalid initialize response");
            }
            return writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .map_err(|_| "server exited during initialization");
        }
    }
}
