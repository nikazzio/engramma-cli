use crate::{
    Result, archive_push, config,
    config::ProjectRepository,
    program,
    workspace_checks::{Audit, Mode, Status},
};
use regex::bytes::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::Path,
    process::{Command, Output, Stdio},
};

#[derive(Default)]
pub(crate) struct SshProbes(BTreeMap<String, Option<String>>);

pub(crate) fn ssh_host(url: &str) -> Option<&str> {
    let (address, _) = url.split_once(':')?;
    let (user, host) = address.split_once('@')?;
    (!user.is_empty() && !host.is_empty() && !address.contains('/')).then_some(address)
}

impl SshProbes {
    pub(crate) fn run<'a>(repos: impl Iterator<Item = &'a ProjectRepository>) -> Self {
        let hosts = repos
            .filter_map(|repo| ssh_host(&repo.url))
            .collect::<BTreeSet<_>>();
        if hosts.is_empty() {
            return Self::default();
        }
        let socket = archive_push::agent_socket();
        let outcomes = std::thread::scope(|scope| {
            let jobs = hosts
                .into_iter()
                .map(|host| {
                    let socket = &socket;
                    (
                        host,
                        scope.spawn(move || {
                            let mut ssh = Command::new("timeout");
                            ssh.args([
                                "15",
                                "ssh",
                                "-T",
                                "-o",
                                "BatchMode=yes",
                                "-o",
                                "ConnectTimeout=10",
                                "--",
                                host,
                            ])
                            .stdin(Stdio::null())
                            .stdout(Stdio::piped())
                            .stderr(Stdio::piped());
                            if let Some(socket) = socket {
                                ssh.env("SSH_AUTH_SOCK", socket);
                            }
                            match ssh.output() {
                                Ok(output)
                                    if output
                                        .status
                                        .code()
                                        .is_some_and(|code| !matches!(code, 124 | 255)) =>
                                {
                                    None
                                }
                                Ok(output) => {
                                    let raw = if output.stderr.is_empty() {
                                        &output.stdout
                                    } else {
                                        &output.stderr
                                    };
                                    let line = String::from_utf8_lossy(raw)
                                        .lines()
                                        .last()
                                        .unwrap_or("")
                                        .trim_end()
                                        .to_owned();
                                    Some(if line.is_empty() {
                                        "no response".into()
                                    } else {
                                        line
                                    })
                                }
                                Err(_) => Some("no response".into()),
                            }
                        }),
                    )
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|(host, job)| {
                    (
                        host.to_owned(),
                        job.join().unwrap_or_else(|_| Some("no response".into())),
                    )
                })
                .collect()
        });
        Self(outcomes)
    }

    pub(crate) fn accepted(&self, url: &str) -> bool {
        ssh_host(url)
            .and_then(|host| self.0.get(host))
            .is_none_or(Option::is_none)
    }

    pub(crate) fn report(&self, audit: &mut Audit, repos: &[ProjectRepository]) {
        let hosts = repos
            .iter()
            .filter_map(|repo| ssh_host(&repo.url))
            .collect::<BTreeSet<_>>();
        for address in hosts {
            let Some(outcome) = self.0.get(address) else {
                continue;
            };
            let host = address.split_once('@').map_or(address, |(_, host)| host);
            if let Some(error) = outcome
                && audit.mode == Mode::Check
                && !error.contains("ermission denied")
            {
                audit.private(
                    None,
                    Status::Warning,
                    format!("ssh {host} cannot be reached ({error}): its repos were not compared"),
                    Some(format!(
                        "ssh {host} cannot be reached: its repos were not compared"
                    )),
                );
            } else if let Some(error) = outcome {
                audit.private_problem(
                    format!("ssh {host} not authenticated ({error}): clone and fetch of its repos skipped"),
                    format!("ssh {host} not authenticated: clone and fetch of its repos skipped"),
                );
            } else {
                audit.notice(None, Status::Fine, format!("ssh {host} authenticated"));
            }
        }
    }
}

fn major(value: &[u8]) -> Option<&str> {
    let count = value
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    (count != 0)
        .then(|| std::str::from_utf8(&value[..count]).ok())
        .flatten()
}

struct NodeProbeFailure {
    reason: String,
    detail: String,
}

fn node_version(
    runner: &str,
    result: io::Result<Output>,
) -> std::result::Result<String, NodeProbeFailure> {
    let output = result.map_err(|error| NodeProbeFailure {
        reason: format!("cannot start {runner} ({error})"),
        detail: String::new(),
    })?;
    if output.status.success() {
        return output
            .stdout
            .trim_ascii()
            .strip_prefix(b"v")
            .and_then(major)
            .map(str::to_owned)
            .ok_or_else(|| NodeProbeFailure {
                reason: format!("{runner} returned no recognizable Node version"),
                detail: String::new(),
            });
    }

    let detail = [&output.stderr, &output.stdout]
        .into_iter()
        .find_map(|bytes| {
            String::from_utf8_lossy(bytes)
                .lines()
                .find(|line| !line.trim().is_empty())
                .map(|line| {
                    line.trim()
                        .chars()
                        .filter(|ch| !ch.is_control())
                        .take(240)
                        .collect()
                })
        })
        .unwrap_or_default();
    Err(NodeProbeFailure {
        reason: format!("{runner} failed ({})", output.status),
        detail,
    })
}

pub(crate) fn node(audit: &mut Audit, repos: &[ProjectRepository]) -> Result<()> {
    let mise = config::variable("ENGRAMMA_NO_MISE")
        .is_none()
        .then(|| program::find("mise", env::var_os("PATH").as_deref()))
        .flatten();
    let mut required = Vec::new();
    for repo in repos {
        let path = audit.directory.join(&repo.folder);
        let file = path.join(".nvmrc");
        if !file.is_file() {
            continue;
        }
        let content = fs::read(file)?;
        if let Some(version) = content.split(|&byte| byte == b'\n').find_map(|line| {
            let line = line.trim_ascii_start();
            major(line.strip_prefix(b"v").unwrap_or(line))
        }) {
            required.push((repo.folder.as_str(), path, version.to_owned()));
        }
    }
    let runner = if mise.is_some() {
        "mise exec -- node --version"
    } else {
        "node --version"
    };
    let versions = std::thread::scope(|scope| {
        let jobs = required
            .iter()
            .map(|(_, path, _)| {
                let mise = mise.as_deref();
                scope.spawn(move || {
                    let mut command = if let Some(mise) = mise {
                        let mut command = Command::new(mise);
                        command.args(["exec", "--", "node"]);
                        command
                    } else {
                        Command::new("node")
                    };
                    command
                        .arg("--version")
                        .current_dir(path)
                        .env("MISE_OFFLINE", "1")
                        .env("MISE_AUTO_INSTALL", "0")
                        .env("MISE_EXEC_AUTO_INSTALL", "0")
                        .env("NO_COLOR", "1")
                        .output()
                })
            })
            .collect::<Vec<_>>();
        jobs.into_iter()
            .map(|job| {
                job.join()
                    .map_err(|_| NodeProbeFailure {
                        reason: "the Node check did not complete".into(),
                        detail: String::new(),
                    })
                    .and_then(|output| node_version(runner, output))
            })
            .collect::<Vec<_>>()
    });
    for ((name, path, required), installed) in required.into_iter().zip(versions) {
        let path = crate::style::shell_path(&path);
        let hint = match installed {
            Ok(version) if version == required => {
                audit.notice(
                    None,
                    Status::Fine,
                    format!("{name}: Node {version} required and available in the project"),
                );
                continue;
            }
            Ok(version) => {
                audit.notice(
                    None,
                    Status::Warning,
                    format!("{name} requires Node {required}, but the project has Node {version}"),
                );
                if mise.is_some() {
                    format!(
                        "check the Node version configured for {name}: cd {path} && mise ls node"
                    )
                } else {
                    format!(
                        "activate Node {required} for {name} and check with cd {path} && node --version"
                    )
                }
            }
            Err(NodeProbeFailure { reason, detail }) => {
                let message = format!("{name} requires Node {required}; {reason}");
                if detail.is_empty() {
                    audit.notice(None, Status::Warning, message);
                } else {
                    audit.private(
                        None,
                        Status::Warning,
                        format!("{message}: {detail}"),
                        Some(message),
                    );
                }
                if mise.is_some() {
                    format!(
                        "check the Node configuration and installed versions: cd {path} && mise ls node"
                    )
                } else {
                    format!(
                        "check that Node {required} is available in this project's PATH: cd {path} && node --version"
                    )
                }
            }
        };
        audit.suggest(hint);
    }
    Ok(())
}

pub(crate) fn compose(audit: &mut Audit, notes: &Path, name: &str, repo: &Path) -> Result<()> {
    let directory = notes.join("repo-files").join(name);
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let names = Regex::new(r"^(?:docker-)?compose.*\.y.*ml$")
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let variables = Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(:?[-?=+][^}]*)?\}")
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let mut required = BTreeSet::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() || !names.is_match(entry.file_name().as_encoded_bytes()) {
            continue;
        }
        for item in variables.captures_iter(&fs::read(entry.path())?) {
            // The reference filters the entire expression, including the message.
            if !item[0].iter().any(|byte| b"-=+".contains(byte)) {
                required.insert(String::from_utf8_lossy(&item[1]).into_owned());
            }
        }
    }
    if required.is_empty() {
        return Ok(());
    }
    let env = repo.join(".env");
    let values = fs::read(&env).unwrap_or_default();
    for line in values.split(|&byte| byte == b'\n') {
        let line = line.trim_ascii_start();
        let line = line
            .strip_prefix(b"export")
            .filter(|line| line.first().is_some_and(u8::is_ascii_whitespace))
            .map_or(line, |line| line.trim_ascii_start());
        if let Some(separator) = line.iter().position(|&byte| byte == b'=')
            && separator + 1 < line.len()
            && let Ok(key) = std::str::from_utf8(&line[..separator])
        {
            required.remove(key);
        }
    }
    if !required.is_empty() {
        let vars = required.into_iter().collect::<Vec<_>>().join(" ");
        let message = if env.is_file() {
            format!(".env: missing or empty variables {vars} (required by repo-files/{name})")
        } else {
            format!(
                ".env missing, needs {vars} (required by repo-files/{name}, recreate it by hand)"
            )
        };
        audit.notice(Some(name), Status::Problem, message);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::process::ExitStatusExt, process::ExitStatus};

    #[test]
    fn node_probe_reports_failure_even_with_version_on_stdout() {
        let failure = node_version(
            "mise exec -- node --version",
            Ok(Output {
                status: ExitStatus::from_raw(1 << 8),
                stdout: b"v22.1.0\n".to_vec(),
                stderr: b"\nmise ERROR Node 22 is not installed\n".to_vec(),
            }),
        )
        .unwrap_err();
        assert!(failure.reason.contains("exit status: 1"));
        assert_eq!(failure.detail, "mise ERROR Node 22 is not installed");
    }
}
