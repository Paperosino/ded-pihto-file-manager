// A real FUSE readdir stays pending until the window confirms cancellation.
// Resolve marker files relative to the original directory even after
// daemonization.
#define FUSE_USE_VERSION 31
#include <errno.h>
#include <fcntl.h>
#include <fuse3/fuse.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int attributes(const char *path, struct stat *st,
                      struct fuse_file_info *fi) {
  (void)fi;
  memset(st, 0, sizeof(*st));
  st->st_uid = getuid();
  st->st_gid = getgid();
  st->st_nlink = 1;
  if (!strcmp(path, "/"))
    st->st_mode = S_IFDIR | 0555;
  else if (!strcmp(path, "/child.txt"))
    st->st_mode = S_IFREG | 0444;
  else
    return -ENOENT;
  return 0;
}

static int work;
static int marker(const char *name) {
  int fd = openat(work, name, O_CREAT | O_EXCL | O_WRONLY, 0600);
  return fd < 0 ? -errno : close(fd);
}

static int listing(const char *path, void *buf, fuse_fill_dir_t fill, off_t off,
                   struct fuse_file_info *fi, enum fuse_readdir_flags flags) {
  (void)fi;
  (void)flags;
  (void)off;
  if (strcmp(path, "/"))
    return -ENOENT;
  {
    char proc[80], args[512] = {0};
    snprintf(proc, sizeof(proc), "/proc/%d/cmdline", fuse_get_context()->pid);
    int fd = open(proc, O_RDONLY);
    if (fd < 0)
      return -errno;
    ssize_t n = read(fd, args, sizeof(args) - 1);
    close(fd);
    size_t pos = strlen(args) + 1;
    if (n <= 0 || pos >= (size_t)n ||
        strcmp(args + pos, "--hics-mounted-getdents")) {
      fprintf(stderr, "unexpected caller %s %s\n", proc, args);
      return -EIO;
    }
  }
  if (faccessat(work, "released", F_OK, 0)) {
    if (marker("blocked"))
      return -EIO;
    for (int i = 0; faccessat(work, "release", F_OK, 0); ++i) {
      if (i >= 1800)
        return -ETIMEDOUT;
      usleep(10000);
    }
    if (marker("released"))
      return -EIO;
  } else if (marker("retried") && errno != EEXIST) {
    return -EIO;
  }
  fill(buf, ".", NULL, 0, 0);
  fill(buf, "..", NULL, 0, 0);
  fill(buf, "child.txt", NULL, 0, 0);
  return 0;
}

int main(int argc, char **argv) {
  work = open(".", O_DIRECTORY | O_RDONLY);
  if (work < 0)
    return 1;
  const struct fuse_operations ops = {.getattr = attributes,
                                      .readdir = listing};
  return fuse_main(argc, argv, &ops, NULL);
}
