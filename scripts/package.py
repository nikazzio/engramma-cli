#!/usr/bin/env python3
"""Build deterministic source and executable distributions from tracked allowlists."""

import argparse
import gzip
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
DIRECTORIES = {"completions", "docs", "tests", "scripts", "plugins", "examples", ".github", "src"}
FILES = {".cargo/config.toml", "Cargo.lock", "Cargo.toml", "mise.toml", "README.md", "install.sh", "LICENSE", "VERSION", "CHANGELOG.md", "CONTRIBUTING.md", "SECURITY.md", "ROADMAP.md", "AGENTS.md", "Makefile", "tools.lock.json", "zensical.toml", ".shellcheckrc", ".editorconfig", ".gitattributes", ".gitignore", ".release-please-manifest.json", "release-please-config.json"}


TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl")
BINARY_FILES = {"VERSION", "CHANGELOG.md", "LICENSE", "completions/eng.bash", "completions/_eng", "scripts/demo.sh", "scripts/demo-env.sh"}


def main(argv=()):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS)
    parser.add_argument("--binary", type=Path)
    args = parser.parse_args(argv)
    if bool(args.target) != bool(args.binary):
        parser.error("--target and --binary must be used together")
    version = (ROOT / "VERSION").read_text().strip()
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?", version):
        raise ValueError("Invalid VERSION")
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode().split("\0")
    paths = {}
    for name in sorted(filter(None, tracked)):
        relative = Path(name)
        selected = (name in BINARY_FILES or relative.parts[0] == "plugins") if args.binary else (
            relative.parts[0] in DIRECTORIES or name in FILES
        )
        if selected:
            path = ROOT / relative
            if path.resolve() != path or not path.is_file():
                raise ValueError(f"Non-regular file in the distribution: {relative}")
            paths[name] = path
    if not paths:
        raise ValueError("No tracked files to distribute")
    if args.binary:
        if args.binary.is_symlink() or not args.binary.is_file() or not os.access(args.binary, os.X_OK):
            raise ValueError("The release executable must be a regular executable file")
        paths["bin/eng"] = args.binary
    output = ROOT / "dist"
    output.mkdir(exist_ok=True)
    stem = f"engramma-{version}" + (f"-{args.target}" if args.target else "")
    filename = stem + ".tar.gz"
    temporary = output / (filename + ".tmp")
    try:
        with temporary.open("wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as compressed:
            with tarfile.open(mode="w", fileobj=compressed, format=tarfile.PAX_FORMAT) as archive:
                for name, path in sorted(paths.items()):
                    member = archive.gettarinfo(str(path), arcname=f"{stem}/{name}")
                    member.uid = member.gid = member.mtime = 0
                    member.uname = member.gname = ""
                    member.mode = 0o755 if os.access(path, os.X_OK) else 0o644
                    with path.open("rb") as handle:
                        archive.addfile(member, handle)
        temporary.replace(output / filename)
    finally:
        temporary.unlink(missing_ok=True)
    assets = [output / f"engramma-{version}.tar.gz"]
    assets.extend(output / f"engramma-{version}-{target}.tar.gz" for target in TARGETS)
    checksums = []
    for asset in sorted(assets):
        if asset.is_file():
            digest = hashlib.sha256()
            with asset.open("rb") as package:
                for block in iter(lambda: package.read(65536), b""):
                    digest.update(block)
            checksums.append(f"{digest.hexdigest()}  {asset.name}\n")
    (output / "SHA256SUMS").write_text("".join(checksums))
    print(f"Created dist/{filename} and dist/SHA256SUMS")


if __name__ == "__main__":
    import sys
    main(sys.argv[1:])
