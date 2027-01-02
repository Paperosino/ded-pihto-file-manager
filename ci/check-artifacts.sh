#!/usr/bin/env bash
# Never send matching lines, names or credential values to CI output.
set -eu
exec python3 -B "$(dirname "$0")/check_artifacts.py" "$@"
