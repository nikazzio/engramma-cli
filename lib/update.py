"""Install a checksum-verified Engramma release, preserving local work."""

import ctypes
import fcntl
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import textwrap
from urllib.request import urlopen

REPO = "nikazzio/engramma-cli"
VERSION = re.compile(r"(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?")


# Colors and icons of the active theme, passed by eng; empty outside a terminal.
STYLE = {key: os.environ.get(f"ENGRAMMA_STYLE_{key.upper()}", "")
         for key in ("title", "muted", "ok", "done", "error", "reset")}
ICONS = {kind: os.environ.get(f"ENGRAMMA_ICON_{kind.upper()}", default)
         for kind, default in (("ok", "o"), ("done", "+"), ("err", "x"))}
BRAND = os.environ.get("ENGRAMMA_BRAND", "engramma")
ARROW = os.environ.get("ENGRAMMA_ICON_ARROW", "->")


def styled(kind, text):
    return f"{STYLE[kind]}{text}{STYLE['reset']}" if STYLE[kind] else text


def plain_entry(text):
    """A changelog line without commit links: issue numbers and closes stay."""
    text = re.sub(r"\s*\(\[[0-9a-f]{7,40}\]\([^)]*\)\)", "", text)
    text = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", text).strip()
    return re.sub(r", (closes .+)$", r" (\1)", text)


def release_notes(section, width):
    """Lines of one CHANGELOG section: version and date, groups, wrapped entries."""
    heading, *body = section.strip().splitlines()
    match = re.match(r"\[?([^\]\s]+)\]?(?:\([^)]*\))?\s*(?:\(([^)]*)\))?", heading)
    title = match.group(1) + (f" · {match.group(2)}" if match.group(2) else "")
    lines = ["", "  " + styled("title", title)]
    seen = set()
    for row in body:
        if row.startswith("### "):
            lines.append("    " + styled("title", row[4:].strip()))
            seen = set()
        elif row.startswith("* "):
            entry = plain_entry(row[2:])
            if entry not in seen:
                seen.add(entry)
                lines.extend(textwrap.wrap(entry, max(width, 40), initial_indent="      • ",
                                           subsequent_indent="        "))
        elif row.strip():
            lines.extend(textwrap.wrap(plain_entry(row), max(width, 40), initial_indent="    ",
                                       subsequent_indent="    "))
    return lines


def version_key(version):
    major, minor, patch, beta = VERSION.fullmatch(version).groups()
    return int(major), int(minor), int(patch), beta is None, int(beta or 0)


def release_versions():
    versions = []
    page = 1
    while True:
        url = f"https://api.github.com/repos/{REPO}/releases?per_page=100&page={page}"
        with urlopen(url, timeout=20) as response:
            releases = json.load(response)
        for release in releases:
            version = release["tag_name"].removeprefix("v")
            if not release["draft"] and VERSION.fullmatch(version):
                versions.append(version)
        if len(releases) < 100:
            return sorted(versions, key=version_key)
        page += 1


def unpack(version, directory):
    filename = f"engramma-{version}.tar.gz"
    base = f"https://github.com/{REPO}/releases/download/v{version}"
    with urlopen(f"{base}/SHA256SUMS", timeout=20) as response:
        manifest = response.read().decode("ascii").splitlines()
    digests = [line.split()[0] for line in manifest if re.fullmatch(r"[a-f0-9]{64}  " + re.escape(filename), line)]
    with tempfile.TemporaryFile() as package:
        with urlopen(f"{base}/{filename}", timeout=60) as response:
            shutil.copyfileobj(response, package)
        package.seek(0)
        digest = hashlib.sha256()
        for block in iter(lambda: package.read(65536), b""):
            digest.update(block)
        if digests != [digest.hexdigest()]:
            raise ValueError("Release checksum mismatch")
        package.seek(0)
        with tarfile.open(fileobj=package, mode="r:gz") as archive:
            for member in archive:
                path = PurePosixPath(member.name)
                if (not member.isfile() or path.parts[:1] != (f"engramma-{version}",)
                        or len(path.parts) < 2 or {"..", ".git"}.intersection(path.parts)):
                    raise ValueError("Unexpected release archive member")
                target = directory.joinpath(*path.parts[1:])
                target.parent.mkdir(parents=True, exist_ok=True)
                with target.open("xb") as output:
                    shutil.copyfileobj(archive.extractfile(member), output)
                target.chmod(0o755 if member.mode & 0o111 else 0o644)
    if (directory / "VERSION").read_text().strip() != version:
        raise ValueError("Unexpected package version")


def git(root, *args):
    return subprocess.check_output(["git", "-C", root, *args])


def update_clone(root, version, package):
    if (Path(os.fsdecode(git(root, "rev-parse", "--show-toplevel")).strip()) != root
            or git(root, "branch", "--show-current").strip() != b"main"
            or git(root, "status", "--porcelain", "--untracked-files=all").strip()):
        raise ValueError("Update requires a clean installation checkout on main")
    remote = os.fsdecode(git(root, "remote", "get-url", "origin")).strip().removesuffix(".git")
    if remote not in (f"git@github.com:{REPO}", f"https://github.com/{REPO}", f"ssh://git@github.com/{REPO}"):
        raise ValueError("Installation origin does not match the Engramma project")
    git(root, "fetch", "--no-tags", "origin", f"refs/tags/v{version}")
    commit = git(root, "rev-parse", "FETCH_HEAD^{commit}").decode().strip()
    # Compare distribution content and executable bits with the fetched commit.
    tree = {}
    for record in git(root, "ls-tree", "-rz", commit).split(b"\0"):
        if record:
            metadata, name = record.split(b"\t", 1)
            mode, _, oid = metadata.split()
            tree[os.fsdecode(name)] = (mode, oid)
    for file in package.rglob("*"):
        if file.is_file():
            mode = b"100755" if os.access(file, os.X_OK) else b"100644"
            if tree.get(file.relative_to(package).as_posix()) != (mode, git(root, "hash-object", "--no-filters", file).strip()):
                raise ValueError("Release tag differs from the verified package")
    git(root, "merge", "--ff-only", "--no-overwrite-ignore", commit)


def inventory(root):
    result = {}
    for path in root.rglob("*"):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError("The installation contains a link or special file")
        if path.is_file():
            result[path.relative_to(root)] = (hashlib.sha256(path.read_bytes()).digest(), path.stat().st_mode & 0o111)
    return result


def update(root):
    current = (root / "VERSION").read_text().strip()
    if not VERSION.fullmatch(current):
        raise ValueError("Unrecognized installation version")
    newer = [v for v in release_versions() if version_key(v) > version_key(current)]
    if not newer:
        print(f"{BRAND}  {styled('title', 'update')}  {styled('muted', current)}")
        print(f" {styled('ok', ICONS['ok'])} Engramma is up to date")
        return
    version = newer[-1]
    with tempfile.TemporaryDirectory(prefix=".engramma-download-", dir=root.parent) as temporary:
        package = Path(temporary) / "release"
        package.mkdir()
        unpack(version, package)
        notes = (package / "CHANGELOG.md").read_text()
        width = int(os.environ.get("ENGRAMMA_WIDTH") or 80)
        print(f"{BRAND}  {styled('title', 'update')}  {styled('muted', f'{current} {ARROW} {version}')}")
        for section in re.split(r"(?m)^## ", notes)[1:]:
            if any(re.match(r"\[?" + re.escape(v) + r"(?:[\s\]])", section) for v in newer):
                print("\n".join(release_notes(section, width)))
        print()
        backup = None
        if os.path.lexists(root / ".git"):
            update_clone(root, version, package)
        else:
            original = Path(temporary) / "original"
            original.mkdir()
            unpack(current, original)
            if inventory(root) != inventory(original):
                raise ValueError("The installed package has local changes")
            # Exchange directories atomically on Linux. Keep the old directory
            # outside TemporaryDirectory so interruption cannot delete it.
            backup = Path(tempfile.mkdtemp(prefix=f"engramma-{current}-", dir=root.parent)) / "program"
            package.rename(backup)
            exchange = ctypes.CDLL(None, use_errno=True).renameat2
            if exchange(-100, os.fsencode(root), -100, os.fsencode(backup), 2):
                raise OSError(ctypes.get_errno(), "Cannot switch installation directories")
    print(f" {styled('done', ICONS['done'])} Updated Engramma to {version}")
    if backup:
        print(styled("muted", f"   Previous installation kept in {str(backup).replace(str(Path.home()), '~', 1)}"))


if __name__ == "__main__":
    try:
        program = Path(sys.argv[1]).resolve()
        if len(sys.argv) > 2 and sys.argv[2]:
            archive = Path(sys.argv[2]).resolve()
            if archive == program or archive in program.parents or program in archive.parents:
                raise ValueError("Update requires a program directory separate from the archive")
        descriptor = os.open(program.parent, os.O_RDONLY)
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
            update(program)
        finally:
            os.close(descriptor)
    except (AttributeError, KeyError, OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError) as error:
        sys.exit(f" {styled('error', ICONS['err'])} Update stopped: {error}")
