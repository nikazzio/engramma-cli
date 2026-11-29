#!/usr/bin/env bash
set -euo pipefail

version="$(cat VERSION)"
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
