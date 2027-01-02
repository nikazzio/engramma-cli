use crate::{Error, Result, config, program};
use serde_json::Value;
use std::{
    env,
    ffi::{OsStr, OsString},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) struct Mise {
    executable: PathBuf,
    path: Option<OsString>,
}

pub(crate) struct Tool {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) installed: bool,
}

fn locate(path: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(value) = env::var_os("ENGRAMMA_MISE").filter(|p| !p.is_empty()) {
        let file = PathBuf::from(value);
        return program::executable(&file).then_some(file);
    }
    program::find("mise", path).or_else(|| {
        let file = config::home().join(".local/bin/mise");
        program::executable(&file).then_some(file)
    })
}

impl Mise {
    pub(crate) fn load() -> Option<Self> {
        let mut path = env::var_os("PATH");
        let executable = locate(path.as_deref())?;
        if config::variable("ENGRAMMA_NO_MISE").is_none()
            && let Ok(output) = Command::new(executable)
                .current_dir(config::home())
                .args(["env", "-s", "bash"])
                .stderr(Stdio::null())
                .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            let mise_path = text
                .lines()
                .filter_map(|line| line.strip_prefix("export PATH='")?.strip_suffix('\''))
                .collect::<Vec<_>>()
                .join("\n");
            if !mise_path.is_empty() {
                path = Some(mise_path.into());
            }
        }
        Some(Self {
            executable: locate(path.as_deref())?,
            path,
        })
    }

    fn command(&self, dir: &Path) -> Command {
        let mut command = Command::new(&self.executable);
        command.current_dir(dir);
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
        command
    }

    pub(crate) fn executable(&self) -> &Path {
        &self.executable
    }

    pub(crate) fn path(&self) -> Option<&OsStr> {
        self.path.as_deref()
    }

    pub(crate) fn has_program(&self, name: &str) -> bool {
        program::find(name, self.path.as_deref()).is_some()
    }

    pub(crate) fn list(&self, config: &Path, dir: &Path) -> Result<Vec<Tool>> {
        let _timer = crate::timing::phase("mise list");
        let config = config.canonicalize()?;
        // Ctrl+C ends a download, not the reading of what is installed.
        let output = self
            .command(dir)
            .process_group(0)
            .args(["ls", "--current", "--json"])
            .output()?;
        if !output.status.success() {
            return Err(Error::fail(crate::programs::reason(&output.stderr)));
        }
        let value: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| Error::fail(error.to_string()))?;
        let entries = value
            .as_object()
            .ok_or_else(|| Error::fail("Invalid mise tool list"))?;
        let mut names: Vec<_> = entries.keys().collect();
        names.sort_unstable();
        let mut tools = Vec::new();
        for name in names {
            let versions = entries
                .get(name)
                .and_then(Value::as_array)
                .ok_or_else(|| Error::fail("Invalid mise versions"))?;
            for entry in versions {
                let source = entry
                    .get("source")
                    .and_then(|source| source.get("path"))
                    .and_then(Value::as_str);
                if !source.is_some_and(|path| {
                    crate::destination::resolve(&dir.join(path)).ok().as_ref() == Some(&config)
                }) {
                    continue;
                }
                let requested = entry
                    .get("requested_version")
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty());
                let version = requested
                    .or_else(|| entry.get("version").and_then(Value::as_str))
                    .unwrap_or_default();
                tools.push(Tool {
                    name: name.to_owned(),
                    version: version.to_owned(),
                    installed: entry.get("installed").and_then(Value::as_bool) == Some(true),
                });
            }
        }
        Ok(tools)
    }

    /// Runs in a session without a terminal, so mise cannot ask or draw over a
    /// screen and a signal ends all its downloads.
    pub(crate) fn install(
        &self,
        dir: &Path,
        versions: &[String],
    ) -> std::result::Result<(), String> {
        let _timer = crate::timing::phase("mise install");
        let mut command = Command::new("setsid");
        command
            .arg(&self.executable)
            .arg("install")
            .args(versions)
            .current_dir(dir);
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
        let output =
            crate::cancellation::output(&mut command).map_err(|error| error.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            Err(crate::programs::reason(
                &[output.stdout, output.stderr].concat(),
            ))
        }
    }
}
