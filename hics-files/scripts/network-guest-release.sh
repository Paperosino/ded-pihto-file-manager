#!/usr/bin/env bash
# QEMU must boot the same installed release whose modules we copy. The
# running host can be older after an update. Never guess the newest release.
network_guest_release() {
    local release=${HICS_FM_TEST_GUEST_RELEASE:-$(uname -r)}
    if [[ ! $release =~ ^[0-9][a-zA-Z0-9._+-]*$ ||
          ! -r /lib/modules/$release/vmlinuz || ! -r /lib/modules/$release/modules.dep ]]; then
        echo 'Select an installed guest kernel with HICS_FM_TEST_GUEST_RELEASE.' >&2
        return 1
    fi
    printf '%s\n' "$release"
}
