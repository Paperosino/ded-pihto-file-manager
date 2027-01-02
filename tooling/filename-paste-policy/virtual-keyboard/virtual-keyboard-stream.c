/* Adapted from horse-in-coat-shell tests/fixtures/virtual-keyboard-stream.c.
 * SPDX-License-Identifier: GPL-3.0-only
 * Source repository license is preserved in COPYING.
 */
#define _GNU_SOURCE
#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>
#include <sys/vfs.h>
#include <linux/magic.h>
#include <fcntl.h>
#include <errno.h>
#include <stdint.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include "virtual-keyboard.h"

static struct wl_seat *seat;
static struct zwp_virtual_keyboard_manager_v1 *manager;
static void global(void *data, struct wl_registry *registry, uint32_t name,
                   const char *interface, uint32_t version) {
    (void)data; (void)version;
    if (!strcmp(interface, "wl_seat"))
        seat = wl_registry_bind(registry, name, &wl_seat_interface, 1);
    if (!strcmp(interface, "zwp_virtual_keyboard_manager_v1"))
        manager = wl_registry_bind(registry, name, &zwp_virtual_keyboard_manager_v1_interface, 1);
}
static void removed(void *data, struct wl_registry *registry, uint32_t name) {
    (void)data; (void)registry; (void)name;
}

static int disk_keymap(const char *text, size_t size) {
    const char *directory = getenv("TMPDIR");
    struct statfs filesystem;
    char *path = NULL;
    int fd = -1;
    /* No default /tmp or anonymous memory file: all fixture storage is on disk. */
    if (!directory || strcmp(directory, "/var/tmp/dpfm/tmp")) {
        errno = EINVAL; return -1;
    }
    if (statfs(directory, &filesystem) < 0) return -1;
    if (filesystem.f_type == TMPFS_MAGIC || filesystem.f_type == RAMFS_MAGIC) {
        errno = ENOTSUP; return -1;
    }
    if (asprintf(&path, "%s/hics-test-keymap-XXXXXX", directory) < 0) return -1;
    fd = mkostemp(path, O_CLOEXEC);
    if (fd < 0) { free(path); return -1; }
    /* Recheck the actual file, then immediately remove only our owned name. */
    int status = fstatfs(fd, &filesystem);
    int saved = errno;
    if (unlink(path) < 0) {
        saved = errno; free(path); close(fd); errno = saved; return -1;
    }
    free(path);
    if (status < 0 || filesystem.f_type == TMPFS_MAGIC || filesystem.f_type == RAMFS_MAGIC) {
        close(fd); errno = status < 0 ? saved : ENOTSUP; return -1;
    }
    size_t offset = 0;
    while (offset < size) {
        ssize_t count = write(fd, text + offset, size - offset);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) {
            saved = count < 0 ? errno : EIO;
            close(fd); errno = saved; return -1;
        }
        offset += (size_t)count;
    }
    if (lseek(fd, 0, SEEK_SET) < 0) {
        saved = errno; close(fd); errno = saved; return -1;
    }
    return fd;
}

int main(void) {
    int result = 1, fd = -1;
    struct wl_display *display = wl_display_connect(NULL);
    struct wl_registry *registry = NULL;
    struct xkb_context *context = NULL;
    struct xkb_keymap *map = NULL;
    struct xkb_state *keys = NULL;
    struct zwp_virtual_keyboard_v1 *keyboard = NULL;
    char *text = NULL;
    if (!display) { fputs("cannot connect to fixture display\n", stderr); goto done; }
    registry = wl_display_get_registry(display);
    const struct wl_registry_listener listener = {global, removed};
    if (!registry || wl_registry_add_listener(registry, &listener, NULL) < 0 ||
        wl_display_roundtrip(display) < 0) goto done;
    if (!seat || !manager) { fputs("virtual keyboard protocol/seat unavailable\n", stderr); goto done; }
    context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
    if (!context) goto done;
    struct xkb_rule_names names = {.layout = "us"};
    map = xkb_keymap_new_from_names(context, &names, XKB_KEYMAP_COMPILE_NO_FLAGS);
    if (!map) goto done;
    keys = xkb_state_new(map);
    if (!keys) goto done;
    text = xkb_keymap_get_as_string(map, XKB_KEYMAP_FORMAT_TEXT_V1);
    if (!text || strlen(text) >= UINT32_MAX) goto done;
    const size_t size = strlen(text) + 1;
    fd = disk_keymap(text, size);
    if (fd < 0) { perror("disk keymap"); goto done; }
    keyboard = zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(manager, seat);
    if (!keyboard) goto done;
    zwp_virtual_keyboard_v1_keymap(keyboard, 1, fd, (uint32_t)size);
    if (wl_display_roundtrip(display) < 0) goto done;
    close(fd); fd = -1;
    puts("ready"); fflush(stdout);
    char command[128], extra;
    uint32_t key, state, time = 0;
    while (fgets(command, sizeof(command), stdin)) {
        if (sscanf(command, "key %u %u %c", &key, &state, &extra) != 2 || state > 1) {
            fputs("invalid key command\n", stderr); goto done;
        }
        zwp_virtual_keyboard_v1_key(keyboard, ++time, key, state);
        // virtual-keyboard clients supply their own modifier state. XKB
        // keycodes start eight positions after the corresponding evdev codes.
        if (xkb_state_update_key(keys, key + 8, state ? XKB_KEY_DOWN : XKB_KEY_UP)) {
            zwp_virtual_keyboard_v1_modifiers(keyboard,
                xkb_state_serialize_mods(keys, XKB_STATE_MODS_DEPRESSED),
                xkb_state_serialize_mods(keys, XKB_STATE_MODS_LATCHED),
                xkb_state_serialize_mods(keys, XKB_STATE_MODS_LOCKED),
                xkb_state_serialize_layout(keys, XKB_STATE_LAYOUT_EFFECTIVE));
        }
        if (wl_display_roundtrip(display) < 0) goto done;
        puts("ok"); fflush(stdout);
    }
    result = ferror(stdin) ? 1 : 0;
done:
    if (keyboard) zwp_virtual_keyboard_v1_destroy(keyboard);
    if (fd >= 0) close(fd);
    free(text);
    if (keys) xkb_state_unref(keys);
    if (map) xkb_keymap_unref(map);
    if (context) xkb_context_unref(context);
    if (seat) wl_seat_destroy(seat);
    if (manager) zwp_virtual_keyboard_manager_v1_destroy(manager);
    if (registry) wl_registry_destroy(registry);
    if (display) { wl_display_flush(display); wl_display_disconnect(display); }
    return result;
}
