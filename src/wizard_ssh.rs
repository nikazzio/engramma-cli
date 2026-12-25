use crate::{Result, archive_push, config, storage, wizard::Prompt};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
};

pub(crate) struct Host<'a> {
    name: &'a str,
    port: Option<&'a str>,
}

pub(crate) fn host(address: &str) -> Option<Host<'_>> {
    if let Some(address) = address.strip_prefix("ssh://") {
        let (authority, _) = address.split_once('/')?;
        let authority = authority.rsplit('@').next()?;
        let (name, port) = authority
            .split_once(':')
            .map_or((authority, None), |(name, port)| (name, Some(port)));
        if !name.is_empty()
            && !name.starts_with('-')
            && port.is_none_or(|port| {
                !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
            })
        {
            return Some(Host { name, port });
        }
    } else if let Some(address) = crate::workspace_environment::ssh_host(address) {
        let (_, name) = address.split_once('@')?;
        if !name.starts_with('-') {
            return Some(Host { name, port: None });
        }
    }
    None
}

pub(crate) struct Agent {
    process: Child,
    socket: OsString,
    _run: tempfile::TempDir,
}

impl Agent {
    fn start() -> std::io::Result<Self> {
        let run = tempfile::Builder::new().prefix("engramma-ssh-").tempdir()?;
        let socket = run.path().join("socket");
        let process = Command::new("ssh-agent")
            .args(["-D", "-a"])
            .arg(&socket)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let agent = Self {
            process,
            socket: socket.into_os_string(),
            _run: run,
        };
        for _ in 0..50 {
            if fs::metadata(&agent.socket).is_ok_and(|meta| meta.file_type().is_socket()) {
                return Ok(agent);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(std::io::Error::other("SSH agent did not open its socket"))
    }

    pub(crate) fn socket(&self) -> &OsStr {
        &self.socket
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub(crate) fn prepare(prompt: &mut Prompt, host: Host<'_>) -> Result<Option<Option<Agent>>> {
    println!("   SSH changes you approve now take effect immediately, even if you cancel setup.");
    let dir = config::home().join(".ssh");
    let keys = || {
        crate::workspace_checks::files(&dir)
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| name.starts_with("id_") && name.ends_with(".pub"))
            })
            .collect::<Vec<_>>()
    };
    let mut public = keys();
    if public.is_empty() {
        println!("   No SSH key in ~/.ssh: the private archive is cloned over SSH.");
        let Some(answer) =
            prompt.ask("Create one now with ssh-keygen -t ed25519? [Y/n, q cancel]")?
        else {
            return Ok(None);
        };
        if matches!(answer.to_ascii_lowercase().as_str(), "" | "y" | "yes") {
            private_dir(&dir)?;
            let email = Command::new("git")
                .args(["config", "--get", "user.email"])
                .output()
                .ok()
                .filter(|answer| answer.status.success())
                .map_or_else(
                    || "engramma".into(),
                    |answer| {
                        String::from_utf8_lossy(&answer.stdout)
                            .trim_end()
                            .to_owned()
                    },
                );
            let file = dir.join("id_ed25519");
            let created = file.symlink_metadata().is_err()
                && Command::new("ssh-keygen")
                    .args(["-t", "ed25519", "-f"])
                    .arg(file)
                    .args(["-C", &email])
                    .status()?
                    .success();
            prompt.check()?;
            if !created {
                println!("   ssh-keygen did not create the key.");
            }
            public = keys();
        }
    }

    let mut agent = None;
    if !public.is_empty() && archive_push::agent_socket().is_none() {
        println!(
            "   The SSH agent holds no key: a key protected by a passphrase cannot be used without it."
        );
        let Some(answer) =
            prompt.ask("Load your key now (ssh-add asks for its passphrase)? [Y/n, q cancel]")?
        else {
            return Ok(None);
        };
        if matches!(answer.to_ascii_lowercase().as_str(), "" | "y" | "yes") {
            let mut add = Command::new("ssh-add");
            if !add_agent_available() {
                agent = Agent::start().ok();
                if let Some(agent) = &agent {
                    add.env("SSH_AUTH_SOCK", agent.socket());
                }
            }
            let added = add.status().is_ok_and(|status| status.success());
            prompt.check()?;
            if !added {
                println!("   ssh-add did not load the key.");
            }
        }
    }
    if !trust(prompt, &host, &dir)? {
        return Ok(None);
    }
    if !public.is_empty() {
        println!(
            "   If the key is new, register it in the SSH keys page of your account on {}:",
            host.name
        );
        for key in public {
            if let Ok(contents) = fs::read_to_string(key) {
                println!("      {}", contents.trim_end());
            }
        }
    }
    Ok(Some(agent))
}

fn private_dir(dir: &Path) -> std::io::Result<()> {
    if !dir.is_dir() {
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700).recursive(true).create(dir)?;
    }
    Ok(())
}

fn add_agent_available() -> bool {
    Command::new("ssh-add")
        .arg("-l")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .and_then(|status| status.code())
        .is_some_and(|code| matches!(code, 0 | 1))
}

fn trust(prompt: &mut Prompt, host: &Host<'_>, dir: &Path) -> Result<bool> {
    let display = host.port.map_or_else(
        || host.name.to_owned(),
        |port| format!("[{}]:{port}", host.name),
    );
    if Command::new("ssh-keygen")
        .args(["-F", &display])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
    {
        return Ok(true);
    }
    let mut scan = Command::new("ssh-keyscan");
    scan.args(["-T", "10"]).stderr(Stdio::null());
    if let Some(port) = host.port {
        scan.args(["-p", port]);
    }
    let Ok(result) = scan.arg(host.name).output() else {
        return Ok(true);
    };
    if result.stdout.is_empty() {
        return Ok(true);
    }
    let mut calculate = Command::new("ssh-keygen")
        .args(["-lf", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = calculate.stdin.take() {
        stdin.write_all(&result.stdout)?;
    }
    let fingerprints = calculate.wait_with_output()?;
    if !fingerprints.status.success() {
        return Ok(true);
    }
    println!(
        "   SSH has never connected to {} from this computer. Its keys:",
        host.name
    );
    for line in String::from_utf8_lossy(&fingerprints.stdout).lines() {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() >= 3 {
            println!("      {} {}", fields[1], fields.last().unwrap_or(&""));
        }
    }
    println!(
        "   Compare them with the published fingerprints in the documentation of {}.",
        host.name
    );
    let Some(answer) = prompt.ask(&format!(
        "Do they match? Trust {} and add it to ~/.ssh/known_hosts? [y/N, q cancel]",
        host.name
    ))?
    else {
        return Ok(false);
    };
    if matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
        private_dir(dir)?;
        let _guard = storage::lock(fs::File::open(dir)?, 5)?;
        let file = dir.join("known_hosts");
        let snapshot = storage::Snapshot::read(&file)?;
        let mut data = snapshot.bytes().unwrap_or_default().to_vec();
        if !data.is_empty() && !data.ends_with(b"\n") {
            data.push(b'\n');
        }
        data.extend_from_slice(&result.stdout);
        if !data.ends_with(b"\n") {
            data.push(b'\n');
        }
        snapshot.publish(&data)?;
        println!("   {} added to ~/.ssh/known_hosts.", host.name);
    }
    Ok(true)
}
