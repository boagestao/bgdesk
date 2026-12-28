#!/usr/bin/env bash
# The update origin is compiled in, and Docker only sees variables passed to it.
# Fail before upload if the packaged library would ask another server for updates.
set -euo pipefail

deb="$1"
origin="${BGDESK_UPDATE_ORIGIN:?BGDESK_UPDATE_ORIGIN is required}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

dpkg-deb -x "$deb" "$work"
library="$(find "$work" -type f -name libbgdesk.so -print -quit)"
[[ -n "$library" ]] || { echo "libbgdesk.so not found in $deb" >&2; exit 1; }
grep -aqF -- "$origin" "$library" || {
  echo "$deb was not built for the update origin $origin" >&2
  exit 1
}
echo "$deb checks for updates at $origin"
