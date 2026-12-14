// Read-only single-file bridge. The parent owns the remote handle and all credentials.
// Stdin/stdout carry little-endian replies/requests on the same Linux machine.
#define _GNU_SOURCE
#define FUSE_USE_VERSION 35
#include <fuse3/fuse.h>
#include <fuse3/fuse_lowlevel.h>
#include <poll.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <signal.h>
#include <time.h>

enum { IO_MS = 20000, LOOKUP_MS = 4500, BLOCK = 32768 };
#ifdef BRIDGE_TEST_SHORT_IDLE
enum { IDLE_MS = 500 };
#else
enum { IDLE_MS = 600000 };
#endif
_Static_assert(IO_MS == 20000 && LOOKUP_MS < 5000, "network deadline");
static const char *leaf;
static int failed;
static int64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static int receive(void *buffer, size_t n, int64_t end) {
    char *out = buffer;
    while (n) {
        struct pollfd fd = {STDIN_FILENO, POLLIN, 0};
        int64_t left = end - now_ms();
        if (left <= 0 || poll(&fd, 1, (int)left) <= 0) return -1;
        ssize_t count = read(fd.fd, out, n);
        if (count <= 0) return -1;
        out += count;
        n -= (size_t)count;
    }
    return 0;
}
static int64_t query(uint64_t offset, uint64_t length, char *out, int64_t end) {
    uint64_t request[] = {offset, length};
    int64_t result;
    if (failed || write(1, request, sizeof request) != sizeof request ||
        receive(&result, sizeof result, end) ||
        (length && result > 0 && ((uint64_t)result > length || receive(out, (size_t)result, end)))) {
        // A late reply cannot be attributed safely to the next request.
        failed = 1;
        return -1;
    }
    return result;
}
static void *ready(struct fuse_conn_info *info, struct fuse_config *cfg) {
    (void)info;
    cfg->attr_timeout = cfg->entry_timeout = cfg->negative_timeout = 1;
    cfg->direct_io = 1;
    cfg->kernel_cache = cfg->auto_cache = 0;
    cfg->remember = 0;
    if (write(1,"R",1) != 1) failed = 1;
    return NULL;
}
static int matches(const char *path) {
    return path && path[0] == '/' && !strcmp(path+1,leaf);
}
static int attributes(const char *path, struct stat *st, struct fuse_file_info *fi) {
    (void)fi;
    memset(st,0,sizeof *st);
    st->st_uid = getuid();
    st->st_gid = getgid();
    if (!strcmp(path,"/")) {
        st->st_mode = S_IFDIR | 0700;
        st->st_nlink = 2;
        return 0;
    }
    if (!matches(path)) return -ENOENT;
    int64_t size = query(0,0,NULL,now_ms()+LOOKUP_MS);
    if (size < 0) return -ENOENT;
    st->st_mode = S_IFREG | 0400;
    st->st_nlink = 1;
    st->st_size = size;
    return 0;
}
static int entries(const char *path, void *buf, fuse_fill_dir_t add, off_t off,
                   struct fuse_file_info *fi, enum fuse_readdir_flags flags) {
    (void)fi; (void)flags;
    if (strcmp(path,"/") || off < 0) return -ENOENT;
    const char *names[] = {".","..",leaf};
    for (; off < 3; off++) if (add(buf,names[off],NULL,off+1,0)) break;
    return 0;
}
static int open_file(const char *path, struct fuse_file_info *fi) {
    if (!matches(path)) return -ENOENT;
    return (fi->flags & O_ACCMODE) == O_RDONLY ? 0 : -EROFS;
}
static int fetch(const char *path, char *out, size_t n, off_t off, struct fuse_file_info *fi) {
    (void)fi;
    if (!matches(path) || off < 0) return -EINVAL;
    int64_t end = now_ms()+IO_MS;
    size_t done = 0;
    while (done < n) {
        size_t chunk = n-done < BLOCK ? n-done : BLOCK;
        int64_t got = query((uint64_t)off+done,chunk,out+done,end);
        if (got < 0) return -EIO;
        done += (size_t)got;
        if ((size_t)got < chunk) break;
    }
    return (int)done;
}
static const struct fuse_operations ops = {
    .init = ready, .getattr = attributes, .readdir = entries, .open = open_file, .read = fetch
};
int main(int argc, char **argv) {
    if (argc != 2 || argv[1][0] != '/') return 2;
    char name[257] = {0};
    uint8_t len;
    int64_t end = now_ms()+LOOKUP_MS;
    if (receive(&len,1,end) || !len || receive(name,len,end) || strlen(name)!=len ||
        strchr(name,'/') || !strcmp(name,".") || !strcmp(name,"..")) return 2;
    leaf = name;
    signal(SIGPIPE,SIG_IGN);
    char *args[] = {argv[0], "-o",
        "ro,nosuid,nodev,noexec,default_permissions,auto_unmount,subtype=hics-fm,fsname=hics-fm", NULL};
    struct fuse_args options = FUSE_ARGS_INIT(3,args);
    struct fuse *fs = fuse_new(&options,&ops,sizeof ops,NULL);
    fuse_opt_free_args(&options);
    if (!fs) return 3;
    if (fuse_mount(fs,argv[1])) { fuse_destroy(fs); return 4; }
    struct fuse_session *session = fuse_get_session(fs);
    struct pollfd fds[] = {{fuse_session_fd(session),POLLIN,0},{0,POLLIN,0}};
    struct fuse_buf buf = {0};
    while (!failed && !fuse_session_exited(session)) {
        int rc = poll(fds,2,IDLE_MS);
        if (rc < 0 && errno == EINTR) continue;
        if (rc <= 0 || fds[1].revents || !(fds[0].revents & POLLIN)) break;
        int n = fuse_session_receive_buf(session,&buf);
        if (n == -EINTR) continue;
        if (n <= 0) break;
        fuse_session_process_buf(session,&buf);
    }
    free(buf.mem);
    fuse_unmount(fs);
    fuse_destroy(fs);
    return failed ? 5 : 0;
}
