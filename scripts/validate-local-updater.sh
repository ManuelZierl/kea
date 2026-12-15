#!/bin/sh
# Replacements and launches use only synthetic fixtures in temporary directories.
set -eu

repo_root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
cd "$repo_root"
cargo test --offline --locked -p kea-app --lib update::tests::

if [ "$#" -gt 0 ]; then
    if [ "$#" -ne 2 ]; then
        echo "usage: $0 [DOWNLOAD_DIRECTORY RELEASE_TAG]" >&2
        exit 2
    fi
    python3 scripts/verify-release-assets.py "$1" "$2"
fi

echo "local updater validation passed (offline; disposable fixtures only)"
