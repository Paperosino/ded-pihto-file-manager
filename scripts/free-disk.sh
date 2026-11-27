#!/bin/sh
# Frees the build cache and the scratch directories that filled the disk.
set -e
rm -rf /tmp/agent2-clippy /tmp/trash_old_scratch /tmp/agent2-proof /tmp/agent1-evidence
rm -rf /home/paperos/Prog/ded-pihto-file-manager/.backend-local-sandbox
rm -rf /home/paperos/Prog/ded-pihto-file-manager/hics-files/target
echo "freed:"; df -h /