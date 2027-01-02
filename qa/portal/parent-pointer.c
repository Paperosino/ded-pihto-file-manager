// Private labwc only. Click the full-screen caller before it requests the portal.
#include "pointer.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
static struct zwlr_virtual_pointer_manager_v1 *manager;
static void global(void *data, struct wl_registry *reg, uint32_t id, const char *name, uint32_t v) {
    if (!strcmp(name, zwlr_virtual_pointer_manager_v1_interface.name))
        manager = wl_registry_bind(reg, id, &zwlr_virtual_pointer_manager_v1_interface, 1);
}
static void removed(void *data, struct wl_registry *reg, uint32_t id) {}
int main(int argc, char **argv) {
    if (argc != 2 || !getenv("PROVIDER_OUT") || !getenv("XDG_RUNTIME_DIR")) return 1;
    struct wl_display *d = wl_display_connect(NULL);
    if (!d) return 2;
    struct wl_registry *reg = wl_display_get_registry(d);
    const struct wl_registry_listener listener = {global, removed};
    wl_registry_add_listener(reg, &listener, NULL);
    if (wl_display_roundtrip(d) < 0 || !manager) return 3;
    struct zwlr_virtual_pointer_v1 *p =
        zwlr_virtual_pointer_manager_v1_create_virtual_pointer(manager, NULL);
    zwlr_virtual_pointer_v1_motion_absolute(p, 1, !strcmp(argv[1], "left") ? 1 : 3, 1, 4, 2);
    zwlr_virtual_pointer_v1_frame(p);
    for (int down = 1; down >= 0; --down) {
        zwlr_virtual_pointer_v1_button(p, 3-down, 0x110, down);
        zwlr_virtual_pointer_v1_frame(p);
    }
    zwlr_virtual_pointer_v1_destroy(p);
    int status = wl_display_roundtrip(d);
    wl_display_disconnect(d);
    return status < 0;
}
