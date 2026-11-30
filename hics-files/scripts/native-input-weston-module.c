/* Controlled fixture only, Weston 15.0.1 ABI; never load into a user compositor.
 * Backend declarations below verified against upstream 15.0.1 libweston/backend.h:
 * https://github.com/wayland-mirror/weston/blob/15.0.1/libweston/backend.h
 * Upstream tests/weston-test.c uses the same notify_* input path. This is a custom
 * fixture module, not the upstream Weston test plugin and not physical hardware.
 */
#include <libweston/libweston.h>
#include <libweston/linalg.h>
#include <linux/input-event-codes.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

void notify_motion_absolute(struct weston_seat *, const struct timespec *, struct weston_coord_global);
void notify_button(struct weston_seat *, const struct timespec *, int32_t, enum wl_pointer_button_state);
void notify_pointer_frame(struct weston_seat *);
struct fixture {
    struct weston_compositor *compositor;
    struct wl_event_source *source, *frame_timeout;
    struct wl_listener destroy, frame, output_destroy;
    struct weston_output *pending_output;
    struct sockaddr_un pending_peer;
    socklen_t pending_length;
    int fd;
    char path[108];
};
static void finish_frame(struct fixture *f, const char *reply) {
    if (!f->pending_output) return;
    wl_list_remove(&f->frame.link);
    wl_list_remove(&f->output_destroy.link);
    wl_event_source_remove(f->frame_timeout);
    f->frame_timeout = NULL;
    f->pending_output = NULL;
    sendto(f->fd, reply, strlen(reply), 0, (void *)&f->pending_peer, f->pending_length);
}
static void frame_ready(struct wl_listener *listener, void *data) {
    (void)data;
    struct fixture *f = wl_container_of(listener, f, frame);
    finish_frame(f, f->compositor->view_list_needs_rebuild ?
                 "ERROR scene changed during frame\n" : "OK frame\n");
}
static void output_destroyed(struct wl_listener *listener, void *data) {
    (void)data;
    struct fixture *f = wl_container_of(listener, f, output_destroy);
    finish_frame(f, "ERROR output disabled before frame\n");
}
static int frame_expired(void *data) {
    finish_frame(data, "ERROR frame timeout\n");
    return 0;
}
static int command(int fd, uint32_t mask, void *data) {
    (void)mask;
    struct fixture *f = data;
    char buffer[128];
    struct sockaddr_un peer;
    socklen_t length = sizeof(peer);
    ssize_t count = recvfrom(fd, buffer, sizeof(buffer)-1, 0, (void *)&peer, &length);
    if (count < 0) return 0;
    buffer[count] = 0;
    struct weston_seat *seat = NULL, *candidate;
    wl_list_for_each(candidate, &f->compositor->seat_list, link) {
        if (weston_seat_get_pointer(candidate)) { seat = candidate; break; }
    }
    const char *reply = "ERROR invalid command or no pointer seat\n";
    char diagnostic[1024];
    double x, y; int state, pid; char extra;
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    if (!strcmp(buffer, "frame")) {
        struct weston_output *output, *selected = NULL;
        unsigned outputs = 0;
        wl_list_for_each(output, &f->compositor->output_list, link) {
            selected = output;
            ++outputs;
        }
        if (f->pending_output) reply = "ERROR frame already pending\n";
        else if (outputs != 1) reply = "ERROR frame requires one enabled output\n";
        else {
            f->frame_timeout = wl_event_loop_add_timer(
                wl_display_get_event_loop(f->compositor->wl_display), frame_expired, f);
            if (!f->frame_timeout) reply = "ERROR cannot create frame timeout\n";
            else if (wl_event_source_timer_update(f->frame_timeout, 2000) < 0) {
                wl_event_source_remove(f->frame_timeout);
                f->frame_timeout = NULL;
                reply = "ERROR cannot arm frame timeout\n";
            } else {
                f->pending_peer = peer;
                f->pending_length = length;
                f->pending_output = selected;
                f->frame.notify = frame_ready;
                f->output_destroy.notify = output_destroyed;
                /* Weston 15.0.1 pixman-renderer.c:677 emits this after
                 * repaint_surfaces, hence after compositor.c scene rebuild.
                 * post_latch_signal occurs before that rebuild. */
                wl_signal_add(&selected->frame_signal, &f->frame);
                wl_signal_add(&selected->destroy_signal, &f->output_destroy);
                weston_compositor_damage_all(f->compositor);
                return 0;
            }
        }
    } else if (seat && sscanf(buffer, "move %d %lf %lf %c", &pid, &x, &y, &extra) == 3 && pid > 0 && isfinite(x) && isfinite(y)) {
        struct weston_view *view, *matched = NULL;
        unsigned matches = 0;
        wl_list_for_each(view, &f->compositor->view_list, link) {
            if (!view->surface->resource || !weston_surface_is_mapped(view->surface)) continue;
            pid_t client_pid; uid_t uid; gid_t gid;
            wl_client_get_credentials(wl_resource_get_client(view->surface->resource), &client_pid, &uid, &gid);
            if (client_pid == pid && x >= 0 && y >= 0 && x < view->surface->width && y < view->surface->height) { matched = view; ++matches; }
        }
        if (matches == 1) {
            struct weston_coord_surface local = weston_coord_surface(x, y, matched->surface);
            struct weston_coord_global position = weston_coord_surface_to_global(matched, local);
            notify_motion_absolute(seat, &time, position);
            notify_pointer_frame(seat);
            reply = "OK move\n";
        } else {
            int used = snprintf(diagnostic, sizeof(diagnostic),
                "ERROR surface PID not uniquely mapped matches=%u rebuild=%d pid=%d",
                matches, f->compositor->view_list_needs_rebuild, pid);
            unsigned details = 0;
            wl_list_for_each(view, &f->compositor->view_list, link) {
                if (!view->surface->resource) continue;
                pid_t client_pid; uid_t uid; gid_t gid;
                wl_client_get_credentials(wl_resource_get_client(view->surface->resource), &client_pid, &uid, &gid);
                if (client_pid != pid || details++ >= 8) continue;
                const char *role = weston_surface_get_role(view->surface);
                if (used < (int)sizeof(diagnostic) - 2) {
                    int n = snprintf(diagnostic + used, sizeof(diagnostic) - used,
                        " [id=%u role=%.64s size=%dx%d mapped=%d]",
                        wl_resource_get_id(view->surface->resource), role ? role : "none",
                        view->surface->width, view->surface->height,
                        weston_surface_is_mapped(view->surface));
                    used += n;
                }
            }
            size_t end = strnlen(diagnostic, sizeof(diagnostic) - 2);
            diagnostic[end] = '\n'; diagnostic[end + 1] = 0;
            reply = diagnostic;
        }
    } else if (seat && sscanf(buffer, "button %d %c", &state, &extra) == 1 && (state == 0 || state == 1)) {
        notify_button(seat, &time, BTN_LEFT, state ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED);
        notify_pointer_frame(seat);
        reply = "OK button\n";
    }
    wl_display_flush_clients(f->compositor->wl_display);
    sendto(fd, reply, strlen(reply), 0, (void *)&peer, length);
    return 0;
}
static void destroy(struct wl_listener *listener, void *data) {
    (void)data;
    struct fixture *f = wl_container_of(listener, f, destroy);
    finish_frame(f, "ERROR compositor destroyed before frame\n");
    wl_event_source_remove(f->source);
    close(f->fd); unlink(f->path); wl_list_remove(&f->destroy.link); free(f);
}
__attribute__((visibility("default"))) int wet_module_init(struct weston_compositor *compositor, int *argc, char *argv[]) {
    (void)argc; (void)argv;
    const char *path = getenv("HICS_FM_NATIVE_INPUT_SOCKET");
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    if (!path || !runtime || strncmp(path, "/var/tmp/dpfm/", 14) || strncmp(path, runtime, strlen(runtime)) || path[strlen(runtime)] != '/' || strlen(path) >= 108) return -1;
    struct fixture *f = calloc(1, sizeof(*f));
    if (!f) return -1;
    f->compositor = compositor;
    strcpy(f->path, path);
    f->fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    struct sockaddr_un address = { .sun_family = AF_UNIX };
    strcpy(address.sun_path, path);
    if (f->fd < 0 || bind(f->fd, (void *)&address, sizeof(address)) < 0) { if (f->fd >= 0) close(f->fd); free(f); return -1; }
    f->source = wl_event_loop_add_fd(wl_display_get_event_loop(compositor->wl_display), f->fd, WL_EVENT_READABLE, command, f);
    if (!f->source) { close(f->fd); unlink(path); free(f); return -1; }
    f->destroy.notify = destroy;
    wl_signal_add(&compositor->destroy_signal, &f->destroy);
    return 0;
}
