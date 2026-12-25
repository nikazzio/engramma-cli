use crate::{
    Error, Result, archive_config, config, destination,
    git::Repository,
    style::{Style, shell_path},
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    env, fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

macro_rules! template {
    ($($path:literal),+ $(,)?) => {
        &[$(($path, include_bytes!(concat!("../examples/archive/", $path)))),+]
    };
}

const TEMPLATE: &[(&str, &[u8])] = template![
    "engramma.toml",
    "shared/agents-defaults.txt",
    "shared/claude/CLAUDE.md",
    "shared/claude/settings.json",
    "shared/integrations.txt",
    "shared/links.txt",
    "shared/mise/config.toml",
    "shared/requires.txt",
    "workspaces/demo/.claude/CLAUDE.md",
    "workspaces/demo/AGENTS.md",
    "workspaces/demo/mise.toml",
    "workspaces/demo/repos.txt",
];

#[derive(PartialEq)]
enum Destination {
    Absent,
    Empty { device: u64, inode: u64 },
}

fn inspect(path: &Path) -> io::Result<Destination> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Destination::Absent),
        Ok(metadata) if metadata.is_dir() && fs::read_dir(path)?.next().is_none() => {
            Ok(Destination::Empty {
                device: metadata.dev(),
                inode: metadata.ino(),
            })
        }
        Ok(_) => Err(io::Error::other(
            "destination already exists and is not empty",
        )),
        Err(error) => Err(error),
    }
}

fn populate(dir: &Path) -> io::Result<()> {
    for (name, bytes) in TEMPLATE {
        let file = dir.join(name);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(file, bytes)?;
    }
    Ok(())
}

pub(crate) fn run(args: &[&str], style: &Style) -> Result<()> {
    let mut dry = false;
    let mut argument = None;
    for &arg in args {
        match arg {
            "-n" | "--dry-run" => dry = true,
            "--" => return Err(Error::usage("init", "Unexpected --")),
            flag if flag.starts_with('-') => {
                return Err(Error::usage(
                    "init",
                    format!("eng init does not accept options: {flag}"),
                ));
            }
            _ if argument.is_none() => argument = Some(arg),
            _ => return Err(Error::usage("init", "Usage: eng init [directory]")),
        }
    }
    let path = argument
        .filter(|arg| !arg.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config::home().join("engramma-data"));
    let dir = destination::resolve(&path)?;
    let show_path = |path: &Path| style.file(&config::short(path));
    let fail = |message: String| Error::fail(format!(" {} {message}", style.error("✗")));
    let expected = inspect(&dir).map_err(|_| {
        fail(format!(
            "{} exists and is not empty: leaving it alone",
            show_path(&dir)
        ))
    })?;
    archive_config::check(&dir, style)?;
    let config_file = archive_config::path();
    if dry {
        println!(
            " {} would create the archive in {} and save the path in {}",
            style.cyan("◇"),
            show_path(&dir),
            show_path(&config_file)
        );
        return Ok(());
    }
    let parent = dir
        .parent()
        .ok_or_else(|| fail(format!("cannot create {}", show_path(&dir))))?;
    fs::create_dir_all(parent).map_err(|_| fail(format!("cannot create {}", show_path(parent))))?;
    let staging = tempfile::Builder::new()
        .prefix(".engramma-init-")
        .tempdir_in(parent)
        .map_err(|_| fail("cannot prepare the archive".into()))?;
    let git = Repository::new(staging.path());
    if populate(staging.path()).is_err()
        || git.run(&["init", "-q", "-b", "main"]).is_err()
        || git.run(&["add", "-A"]).is_err()
    {
        return Err(fail("archive preparation failed".into()));
    }
    if git.run(&["commit", "-q", "-m", "initial archive"]).is_err() {
        return Err(fail(format!(
            "first commit failed {}",
            style.dim("(set git user.name and user.email: I do not change them)")
        )));
    }
    let cannot_create = || fail(format!("cannot create {}", show_path(&dir)));
    if inspect(&dir).map_err(|_| cannot_create())? != expected {
        return Err(cannot_create());
    }
    if expected == Destination::Absent {
        renameat_with(CWD, staging.path(), CWD, &dir, RenameFlags::NOREPLACE)
            .map_err(|_| cannot_create())?;
    } else {
        fs::rename(staging.path(), &dir).map_err(|_| cannot_create())?;
    }
    println!(
        " {} archive created in {}",
        style.ok(style.ok_icon()),
        show_path(&dir)
    );
    let path = shell_path(&dir);
    let executable = env::current_exe()
        .map(|path| shell_path(&path))
        .unwrap_or_else(|_| "eng".into());
    let setup = format!("{executable} setup");
    if let Err(error) = archive_config::remember(&dir, style) {
        if !error.message.is_empty() {
            eprintln!("{}", error.message);
        }
        return Err(fail(format!(
            "archive created, path not saved. To link it: {setup} {path}"
        )));
    }
    println!(
        " {} path saved in {}",
        style.ok(style.ok_icon()),
        show_path(&config_file)
    );
    println!(
        "   {}",
        style.dim("then, with an empty private repository:")
    );
    println!(
        "   {}",
        style.command(&format!(
            "git -C {path} remote add origin git@github.com:ACCOUNT/PRIVATE-ARCHIVE.git"
        ))
    );
    println!(
        "   {}",
        style.command(&format!("git -C {path} push -u origin main"))
    );
    println!("   {} {}", style.dim("finally:"), style.command(&setup));
    Ok(())
}
