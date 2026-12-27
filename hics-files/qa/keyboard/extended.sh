#!/usr/bin/env bash
# REQ-KBD-131 §8.2, additional workflows beyond the twenty in §15.
set -euo pipefail
umask 077
mkdir "$2"
for suite in grouping projections tabs search; do
    bash "qa/keyboard/$suite.sh" "$1" "$2/$suite"
done
