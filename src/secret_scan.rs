use crate::{Error, Result, git::Repository};
use regex::bytes::Regex;
use std::{
    env,
    ffi::OsStr,
    io::{BufRead, BufReader},
    os::unix::ffi::OsStrExt,
    process::Stdio,
    sync::LazyLock,
};

const SIGNATURE: &str = concat!(
    r"(?-u:-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY(?: BLOCK)?-----",
    r"|\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})\b",
    r"|\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
    r"|\b(?:sk|rk)_live_[0-9A-Za-z]{24,}\b",
    r"|\b(?:gl(?:pat|oas|dt|rt|cbt)-[A-Za-z0-9_-]{20,}|AIza[0-9A-Za-z_-]{35}",
    r"|sk-(?:proj-|ant-(?:api[0-9]+-)?|svcacct-)?[A-Za-z0-9_-]{30,}",
    r"|xox[baprs]-[A-Za-z0-9-]{15,}",
    r"|eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})(?:[^A-Za-z0-9_-]|$)",
    r"|(?i:\bAuthorization\s*:\s*Bearer\s+[A-Za-z0-9._~+/=-]{20,}))",
);

static TOKENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(SIGNATURE).expect("constant token pattern"));
static DATABASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?-u:\b(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|rediss?|amqps?)://",
        r"[^/\s:@]*:([^\s@/<>\[\]{}]{8,})@[^\s/]+)"
    ))
    .expect("constant database URI pattern")
});
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?-u:^(?:\$[A-Za-z_][A-Za-z0-9_]*$|(?:password|changeme|secret|example|your[_-]|placeholder)\b))"
).expect("constant placeholder pattern")
});

pub(crate) fn contains_secret(line: &[u8]) -> bool {
    TOKENS.is_match(line)
        || DATABASE
            .captures_iter(line)
            .any(|fields| !PLACEHOLDER.is_match(&fields[1]))
}

fn scan_blob(git: &Repository<'_>, blob: &str) -> Result<bool> {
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
            found = found || contains_secret(&line);
        }
    })();
    drop(reader);
    let status = child.wait()?;
    if !status.success() {
        return Err(Error::fail("Cannot read a staged archive file"));
    }
    Ok(read?)
}

/// Starts the line that names a refused file.
pub(crate) const FOUND: &str = "Possible secret in";

pub(crate) fn staged(git: &Repository<'_>) -> Result<()> {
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
        if scan_blob(git, blob)? {
            blocked = true;
            let name = OsStr::from_bytes(file);
            eprintln!(
                "{FOUND} {name:?}. Remove it before saving. For a verified false positive, retry with ENGRAMMA_ALLOW_SECRET_BLOB={blob}."
            );
        }
    }
    if blocked {
        Err(Error::fail(""))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::contains_secret;

    #[test]
    fn detects_private_keys_and_provider_tokens() {
        let examples: &[&[&[u8]]] = &[
            &[b"-----BEGIN ", b"PRIVATE KEY-----"],
            &[b"-----BEGIN ", b"OPENSSH PRIVATE KEY-----"],
            &[b"-----BEGIN ", b"PGP PRIVATE KEY BLOCK-----"],
            &[
                b"token=", b"ghp_", b"A1b2C3", b"A1b2C3", b"A1b2C3", b"A1b2C3", b"A1b2C3",
                b"A1b2C3",
            ],
            &[
                b"token=",
                b"github_pat_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
                b"a1B2_",
            ],
            &[
                b"token=", b"glpat-", b"Ab12_-", b"Ab12_-", b"Ab12_-", b"Ab12_-",
            ],
            &[
                b"token=", b"glrt-", b"Xy98_-", b"Xy98_-", b"Xy98_-", b"Xy98_-",
            ],
            &[b"aws=", b"AKIA", b"0123456789ABCDEF"],
            &[b"aws=", b"ASIA", b"FEDCBA9876543210"],
            &[b"gcp=", b"AIza", b"0123456789abcdefABCDEF_-0123456789a"],
            &[
                b"openai=",
                b"sk-",
                b"proj-",
                b"AbCdEf0123456789_-",
                b"AbCdEf0123456789_-",
            ],
            &[
                b"anthropic=",
                b"sk-",
                b"ant-api03-",
                b"AbCdEf0123456789_-",
                b"AbCdEf0123456789_-",
            ],
            &[b"stripe=", b"sk_", b"live_", b"0123456789abcdefghijklmn"],
            &[b"stripe=", b"rk_", b"live_", b"0123456789abcdefghijklmn"],
            &[b"slack=", b"xoxb-", b"1234567890-abcdef12345"],
            &[
                b"postgres://",
                b"appuser:",
                b"s3cr3tP4ssw0rd@db.example.test:5432/app",
            ],
            &[
                b"mongodb+srv://",
                b"svc:",
                b"r3alT0k3n99@cluster.example.test/prod",
            ],
            &[
                b"redis://",
                b"default:",
                b"k9m2p5q8w1z4@cache.example.test:6379/0",
            ],
            &[
                b"eyJhbGciOiJIUzI1NiJ9.",
                b"eyJzdWIiOiJ1c2VyLTEyMyJ9.",
                b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            ],
            &[b"Authorization: Bearer ", b"t0k3nValueWithMoreThan20Chars"],
            &[
                b"gcp=\"",
                b"AIza",
                b"0123456789abcdefABCDEF_-0123456789",
                b"-\"",
            ],
            &[
                b"token=\"",
                b"glpat-",
                b"Ab12_",
                b"Ab12_",
                b"Ab12_",
                b"Ab12-",
                b"\"",
            ],
            &[b"redis://", b":", b"k9m2p5q8w1z4@cache.example.test:6379/0"],
            &[
                b"postgresql://",
                b"app:",
                b"pa$$w0rd123@db.example.test/app",
            ],
        ];
        for (index, pieces) in examples.iter().enumerate() {
            assert!(contains_secret(&pieces.concat()), "case {index}");
        }
    }

    #[test]
    fn ignores_common_non_secrets_and_placeholders() {
        let examples: &[&[&[u8]]] = &[
            &[b"commit 62cf087f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d"],
            &[b"https://github.com/example/project"],
            &[b"pk_", b"live_", b"0123456789abcdefghijklmn"],
            &[b"sk_", b"test_", b"0123456789abcdefghijklmn"],
            &[b"postgres://appuser:password@localhost:5432/app"],
            &[b"postgres://appuser:changeme@localhost:5432/app"],
            &[b"postgres://appuser:${DB_PASSWORD}@db.example.test:5432/app"],
            &[b"mysql://appuser:<password>@db.example.test:3306/app"],
            &[b"postgres://appuser:$DB_PASSWORD@db.example.test:5432/app"],
            &[b"redis://:${REDIS_PASSWORD}@cache.example.test:6379/0"],
            &[b"Authorization: Bearer <your-token-here>"],
            &[b"Authorization: Bearer ${API_TOKEN}"],
            &[b"Authorization: Bearer short"],
            &[b"sk-short-value"],
            &[b"-----BEGIN PUBLIC KEY-----"],
            &[b"Ordinary workspace note about API authentication."],
        ];
        for (index, pieces) in examples.iter().enumerate() {
            assert!(!contains_secret(&pieces.concat()), "case {index}");
        }
    }
}
