#!/usr/bin/env bash
# Identifies the set of native libraries compiled by vcpkg; each file name is its ABI hash.
set -euo pipefail
for dir in "$HOME/.cache/vcpkg/archives" "$HOME/AppData/Local/vcpkg/archives"; do
  [[ ! -d "$dir" ]] || find "$dir" -name '*.zip' -exec basename {} \;
done | sort | git hash-object --stdin
