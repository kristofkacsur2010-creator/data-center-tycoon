#!/usr/bin/env bash
# Wrapper so the procedure in VERSIONING.md is one short command:
#   ./tools/bump_version.sh bugfix "Fixed server placement collision" [--commit]
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 tools/bump_version.py "$@"
