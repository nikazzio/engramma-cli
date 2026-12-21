#!/usr/bin/env bash
set -euo pipefail

version="$(cat VERSION)"
python3 - "$version" <<'PYTHON'
import json
from pathlib import Path
import re
import sys

version = sys.argv[1]
manifest = Path("Cargo.toml").read_text().split("[package]", 1)[1].split("\n[", 1)[0]
lock = Path("Cargo.lock").read_text()
package_version = r'^version = "([^"]+)"$'
sources = {
    "Cargo.toml": re.findall(package_version, manifest, re.M),
    "Cargo.lock": re.findall(r'^name = "engramma"\n' + package_version, lock, re.M),
    ".release-please-manifest.json": [json.loads(Path(".release-please-manifest.json").read_text())["."]],
    "CHANGELOG.md": re.findall(r'^## \[([^]]+)\]', Path("CHANGELOG.md").read_text(), re.M)[:1],
}
for path, found in sources.items():
    if found != [version]:
        sys.exit(f"{path}: expected {version}, found {', '.join(found) or 'no version'}")
PYTHON

if [[ "${1:-}" == --versions-only ]]; then
	exit 0
fi
[[ "${RELEASE_TAG:-}" == "v$version" ]] || {
	echo "The tag must match v<VERSION>" >&2
	exit 1
}
[[ "$RELEASE_TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || exit 1
git rev-parse --verify "refs/tags/$RELEASE_TAG" >/dev/null
[[ "$(git rev-parse HEAD)" == "$(git rev-list -n 1 "$RELEASE_TAG")" ]] || {
	echo "The checkout does not match the requested tag" >&2
	exit 1
}
