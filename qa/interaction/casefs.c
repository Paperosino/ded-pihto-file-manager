// One case-preserving, case-insensitive name over a private disk-backed inode.
// Never use a requested FUSE path as a backing path.
#define FUSE_USE_VERSION 35
#include <errno.h>
#include <fcntl.h>
#include <fuse3/fuse.h>
#include <linux/fs.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int data_fd, dir_fd;
static char current[257] = "/Sample";
static int attrs(const char *path, struct stat *st, struct fuse_file_info *fi) {
  (void)fi;
  if (!strcmp(path, "/"))
    return fstat(dir_fd, st) ? -errno : 0;
  if (strcasecmp(path, current))
    return -ENOENT;
  return fstat(data_fd, st) ? -errno : 0;
}
static int entries(const char *path, void *buf, fuse_fill_dir_t fill, off_t off,
                   struct fuse_file_info *fi, enum fuse_readdir_flags flags) {
  (void)off;
  (void)fi;
  (void)flags;
  if (strcmp(path, "/"))
    return -ENOENT;
  fill(buf, ".", NULL, 0, 0);
  fill(buf, "..", NULL, 0, 0);
  fill(buf, current + 1, NULL, 0, 0);
  return 0;
}
static int read_bytes(const char *path, char *buf, size_t size, off_t off,
                      struct fuse_file_info *fi) {
  (void)fi;
  if (strcasecmp(path, current))
    return -ENOENT;
  ssize_t n = pread(data_fd, buf, size, off);
  return n < 0 ? -errno : (int)n;
}
static int change(const char *from, const char *to, unsigned flags) {
  if (strcasecmp(from, current))
    return -ENOENT;
  if (flags != RENAME_NOREPLACE)
    return -EPERM;
  if (!strcasecmp(to, current))
    return -EEXIST;
  if (strlen(to) >= sizeof current || strchr(to + 1, '/'))
    return -EINVAL;
  fprintf(stderr, "stage %s => %s\n", from, to);
  strcpy(current, to);
  return 0;
}
static int sync_dir(const char *path, int sync, struct fuse_file_info *fi) {
  (void)path;
  (void)sync;
  (void)fi;
  return fsync(dir_fd) ? -errno : 0;
}
static void *setup(struct fuse_conn_info *connection,
                   struct fuse_config *config) {
  (void)connection;
  config->use_ino = 1;
  config->entry_timeout = 0;
  config->attr_timeout = 0;
  return NULL;
}
int main(int argc, char **argv) {
  dir_fd = open(".", O_DIRECTORY | O_RDONLY);
  data_fd = open("payload", O_RDONLY | O_NOFOLLOW);
  if (dir_fd < 0 || data_fd < 0)
    return 1;
  struct fuse_operations ops = {.init = setup,
                                .getattr = attrs,
                                .readdir = entries,
                                .read = read_bytes,
                                .rename = change,
                                .fsyncdir = sync_dir};
  return fuse_main(argc, argv, &ops, NULL);
}
