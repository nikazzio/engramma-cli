use crate::{Error, Result, git::Repository};
use regex::bytes::Regex;
use std::{
    env,
    ffi::OsStr,
    io::{BufRead, BufReader},
    os::unix::ffi::OsStrExt,
    process::Stdio,
};

const SIGNATURE: &str = concat!(
    r"(?-u:-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
    r"|\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,}",
    r"|AKIA[A-Z0-9]{16}|sk-(?:proj-|ant-)?[A-Za-z0-9_-]{30,}",
    r"|xox[baprs]-[A-Za-z0-9-]{15,})\b)",
);

fn scan_blob(git: &Repository<'_>, blob: &str, pattern: &Regex) -> Result<bool> {
    let mut child = git
        .command(&["cat-file", "blob", blob])
        .stdout(Stdio::piped())
        .spawn()?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.wait();
        return Err(Error::fail("Cannot read a staged archive file"));
    };
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    let read = (|| -> std::io::Result<bool> {
        let mut found = false;
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                return Ok(found);
            }
            found |= pattern.is_match(&line);
        }
    })();
    drop(reader);
    let status = child.wait()?;
    if !status.success() {
        return Err(Error::fail("Cannot read a staged archive file"));
    }
    Ok(read?)
}

pub(crate) fn staged(git: &Repository<'_>) -> Result<()> {
    let pattern = Regex::new(SIGNATURE).map_err(|error| Error::fail(error.to_string()))?;
    let changes = git.read(&[
        "diff",
        "--cached",
        "--raw",
        "-z",
        "--no-abbrev",
        "--no-renames",
        "--diff-filter=AMT",
    ])?;
    let changes = changes.strip_suffix(b"\0").unwrap_or(&changes);
    let mut records = changes.split(|&byte| byte == 0);
    let mut blocked = false;
    let allow = env::var_os("ENGRAMMA_ALLOW_SECRET_BLOB");
    while let Some(header) = records.next().filter(|header| !header.is_empty()) {
        let file = records
            .next()
            .ok_or_else(|| Error::fail("Invalid staged archive entry"))?;
        let mut fields = header.split(|&byte| byte == b' ');
        let kind = fields
            .nth(1)
            .ok_or_else(|| Error::fail("Invalid staged archive file mode"))?;
        if !matches!(kind, b"100644" | b"100755") {
            continue;
        }
        let blob = fields
            .nth(1)
            .and_then(|field| std::str::from_utf8(field).ok())
            .filter(|field| {
                matches!(field.len(), 40 | 64) && field.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .ok_or_else(|| Error::fail("Invalid staged archive object ID"))?;
        if allow.as_deref() == Some(OsStr::new(blob)) {
            continue;
        }
        if scan_blob(git, blob, &pattern)? {
            blocked = true;
            let name = OsStr::from_bytes(file);
            eprintln!(
                "Possible secret in {name:?}. Remove it before saving. For a verified false positive, retry with ENGRAMMA_ALLOW_SECRET_BLOB={blob}."
            );
        }
    }
    if blocked {
        Err(Error::fail(""))
    } else {
        Ok(())
    }
}
