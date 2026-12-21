use crate::{Error, Result, config};
use flate2::read::GzDecoder;
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::{
        ffi::OsStrExt,
        fs::{OpenOptionsExt, PermissionsExt},
    },
    path::{Component, Path},
    process::{Command, Stdio},
};

const REPO: &str = "nikazzio/engramma-cli";

pub(crate) fn target() -> Result<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("x86_64-unknown-linux-musl"),
        "aarch64" => Ok("aarch64-unknown-linux-musl"),
        arch => Err(Error::fail(format!("Unsupported architecture: {arch}"))),
    }
}

pub(crate) fn download(url: &str, seconds: u64) -> Result<Vec<u8>> {
    let output = curl(url, seconds).stderr(Stdio::inherit()).output()?;
    if !output.status.success() {
        return Err(Error::fail("Cannot download release data"));
    }
    Ok(output.stdout)
}

fn curl(url: &str, seconds: u64) -> Command {
    let mut command = Command::new("curl");
    command
        .args(["-fsSL", "--max-time", &seconds.to_string(), "--"])
        .arg(url);
    command
}

pub(crate) fn installed_version(root: &Path) -> Result<String> {
    Ok(fs::read_to_string(root.join("VERSION"))?.trim().to_owned())
}

pub(crate) fn unpack(version: &str, binary: bool, directory: &Path) -> Result<()> {
    let downloads = config::variable("ENGRAMMA_DOWNLOADS")
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases/download"));
    unpack_from(version, binary, directory, &downloads)
}

pub(crate) fn unpack_from(
    version: &str,
    binary: bool,
    directory: &Path,
    downloads: &str,
) -> Result<()> {
    let platform = if binary { Some(target()?) } else { None };
    let stem = platform.map_or_else(
        || format!("engramma-{version}"),
        |target| format!("engramma-{version}-{target}"),
    );
    let filename = format!("{stem}.tar.gz");
    let base = format!("{}/v{version}", downloads.trim_end_matches('/'));
    let checksums = download(&format!("{base}/SHA256SUMS"), 20)?;
    let checksum = checksum_for(&checksums, &filename)?;
    let file = tempfile::tempfile_in(directory)?;
    let data = curl(&format!("{base}/{filename}"), 60)
        .stdout(file.try_clone()?)
        .status()?;
    if !data.success() {
        return Err(Error::fail(format!("Cannot download {filename}")));
    }
    use std::io::{Seek, SeekFrom};
    let mut file = file;
    file.seek(SeekFrom::Start(0))?;
    if digest(&file)? != checksum {
        return Err(Error::fail("Release checksum mismatch"));
    }
    file.seek(SeekFrom::Start(0))?;
    extract(file, &stem, directory)?;
    if installed_version(directory)? != version {
        return Err(Error::fail("Unexpected package version"));
    }
    if binary && !crate::program::executable(&directory.join("bin/eng")) {
        return Err(Error::fail(
            "Release archive does not contain the executable",
        ));
    }
    Ok(())
}

pub(crate) fn digest(file: &File) -> io::Result<String> {
    let output = Command::new("sha256sum")
        .stdin(file.try_clone()?)
        .output()?;
    let text = std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(|line| line.split_whitespace().next())
        .filter(|value| {
            output.status.success()
                && value.len() == 64
                && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .ok_or_else(|| io::Error::other("cannot verify release file"))?;
    Ok(text.to_owned())
}

fn checksum_for(checksums: &[u8], filename: &str) -> Result<String> {
    let text =
        std::str::from_utf8(checksums).map_err(|_| Error::fail("Invalid release checksums"))?;
    let mut matches = text.lines().filter_map(|line| {
        let (hash, name) = line.split_once("  ")?;
        (name == filename
            && hash.len() == 64
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
        .then_some(hash)
    });
    let expected = matches
        .next()
        .filter(|_| matches.next().is_none())
        .ok_or_else(|| Error::fail("Release checksum mismatch"))?;
    Ok(expected.to_owned())
}

fn extract(file: File, stem: &str, directory: &Path) -> Result<()> {
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?;
        let mut components = path.components();
        let top = components.next();
        let relative = components.as_path();
        if !entry.header().entry_type().is_file()
            || top != Some(Component::Normal(stem.as_ref()))
            || relative.as_os_str().is_empty()
            || path
                .as_os_str()
                .as_bytes()
                .split(|&byte| byte == b'/')
                .any(|name| matches!(name, b".." | b".git"))
            || !relative
                .components()
                .all(|item| matches!(item, Component::Normal(_)))
        {
            return Err(Error::fail("Unexpected release archive member"));
        }
        let file = directory.join(relative);
        let parent = file
            .parent()
            .ok_or_else(|| Error::fail("Unexpected release archive member"))?;
        fs::create_dir_all(parent)?;
        let mode = if entry.header().mode()? & 0o111 != 0 {
            0o755
        } else {
            0o644
        };
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(&file)?;
        io::copy(&mut entry, &mut output)?;
        output.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}
