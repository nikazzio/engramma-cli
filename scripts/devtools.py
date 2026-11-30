#!/usr/bin/env python3
"""Install checksum-pinned development tools inside this checkout only."""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def install(name, entry, target, binary_download=False):
    result = subprocess.run(
        ["curl", "--fail", "--silent", "--show-error", "--location", "--retry", "2", entry["url"]],
        check=True, stdout=subprocess.PIPE,
    )
    archive = result.stdout
    if hashlib.sha256(archive).hexdigest() != entry["sha256"]:
        raise ValueError(f"Invalid checksum: {name}")
    if binary_download:
        binary = archive
    else:
        with tarfile.open(fileobj=io.BytesIO(archive), mode="r:*") as package:
            members = [m for m in package.getmembers() if m.isfile() and Path(m.name).name == name]
            if len(members) != 1:
                raise ValueError(f"Executable ambiguous or missing: {name}")
            with package.extractfile(members[0]) as source:
                binary = source.read()
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=target, delete=False) as handle:
        temporary = Path(handle.name)
        try:
            handle.write(binary)
            handle.flush()
            os.fchmod(handle.fileno(), 0o755)
            os.replace(temporary, target / name)
        finally:
            temporary.unlink(missing_ok=True)
    print(f"{name}: installed and verified")


def main():
    lock = json.loads((ROOT / "tools.lock.json").read_text())
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["install"])
    parser.add_argument("tools", nargs="*", choices=sorted(lock))
    args = parser.parse_args()
    machine = {"x86_64": "x64", "aarch64": "arm64"}.get(platform.machine())
    if platform.system() != "Linux" or machine is None:
        parser.error("The pinned tools support Linux/WSL x64 and arm64")
    # Optional tools, such as the demo recorder, are installed only when named.
    for name in args.tools or [tool for tool in lock if not lock[tool].get("optional")]:
        tool = lock[name]
        install(name, tool["platforms"][f"linux-{machine}"], ROOT / ".tools/bin", tool.get("binary", False))


if __name__ == "__main__":
    main()
