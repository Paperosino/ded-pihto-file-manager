// Test-only FUSE server. Backing storage is a new private fixture.
#define FUSE_USE_VERSION 31
#include <errno.h>
#include <fcntl.h>
#include <fuse3/fuse.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int root;
static const char *component(const char *path) {
  if (!strcmp(path, "/"))
    return ".";
  if (!strcmp(path, "/cancel") || !strcmp(path, "/timeout") ||
      !strcmp(path, "/before") || !strcmp(path, "/success") ||
      !strcmp(path, "/sync-error"))
    return path + 1;
  return NULL;
}
static int attributes(const char *path, struct stat *st,
                      struct fuse_file_info *fi) {
  (void)fi;
  const char *name = component(path);
  if (!name)
    return -ENOENT;
  return fstatat(root, name, st, AT_SYMLINK_NOFOLLOW) ? -errno : 0;
}
static int create_folder(const char *path, mode_t mode) {
  const char *name = component(path);
  if (!name || !strcmp(name, "."))
    return -EINVAL;
  char proc[80], args[512] = {0};
  snprintf(proc, sizeof(proc), "/proc/%d/cmdline", fuse_get_context()->pid);
  int fd = open(proc, O_RDONLY);
  if (fd < 0)
    return -errno;
  ssize_t n = read(fd, args, sizeof(args) - 1);
  close(fd);
  size_t pos = strlen(args) + 1;
  if (n <= 0 || pos >= (size_t)n || strcmp(args + pos, "--hics-mounted-mkdir"))
    return -EPERM;
  if (mkdirat(root, name, mode))
    return -errno;
  if (!strcmp(name, "cancel") || !strcmp(name, "timeout")) {
    char release[64];
    snprintf(release, sizeof(release), "release-%s", name);
    for (int i = 0; faccessat(root, release, F_OK, 0); ++i) {
      if (i >= 1000)
        return -ETIMEDOUT;
      usleep(10000);
    }
  }
  return 0;
}
static int sync_folder(const char *path, int datasync,
                       struct fuse_file_info *fi) {
  (void)datasync;
  (void)fi;
  return !strcmp(path, "/sync-error") ? -EIO : 0;
}
int main(int argc, char **argv) {
  root = open("backing", O_RDONLY | O_DIRECTORY | O_NOFOLLOW);
  if (root < 0)
    return 1;
  const struct fuse_operations ops = {
      .getattr = attributes, .mkdir = create_folder, .fsyncdir = sync_folder};
  return fuse_main(argc, argv, &ops, NULL);
}
