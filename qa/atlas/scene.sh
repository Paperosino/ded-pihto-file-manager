#!/usr/bin/env bash
set -euo pipefail
bash "$(dirname "$0")/run.sh" "$1"
bash "$(dirname "$0")/items.sh" "$1"
