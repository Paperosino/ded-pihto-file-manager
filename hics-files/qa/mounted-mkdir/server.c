// Test-only FUSE server. Backing storage is a new private fixture.
#define _GNU_SOURCE
#define FUSE_USE_VERSION 31
#include <errno.h>
#include <sys/xattr.h>
#include <fcntl.h>
#include <fuse3/fuse.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int root;
static const struct { const char *path, *flag; } stalled[] = {
    {"/query-cancel.hicsquery", "--hics-mounted-open"},
    {"/query-timeout.hicsquery", "--hics-mounted-open"},
    {"/open-cancel", "--hics-mounted-activate"},
    {"/choose-timeout", "--hics-mounted-chooser"},
    {"/pin-cancel", "--hics-mounted-document"},
    {"/source-timeout", "--hics-mounted-stat"},
    {"/parent-cancel", "--hics-mounted-stat"},
    {"/grant-cancel", "--hics-mounted-grant-size"},
    {NULL, NULL}
};
static int deposit(const char *path) {
  return !strcmp(path, "put-before") || !strcmp(path, "put-success") ||
         !strcmp(path, "put-cancel") || !strcmp(path, "put-timeout");
}
static int description(const char *name) {
  return !strcmp(name, "Trash/info/put-success.trashinfo") ||
         !strcmp(name, "Trash/info/put-cancel.trashinfo") ||
         !strcmp(name, "Trash/info/put-timeout.trashinfo");
}
static int worker(const char *flag);
static int direct_name(const char *name) {
  return !strcmp(name,"direct-ok") || !strcmp(name,"direct-deny") ||
         !strcmp(name,"direct-full") || !strcmp(name,"direct-late") ||
         !strcmp(name,"direct-occupied");
}
static int capacity(const char *path,struct statvfs *st) {
  (void)path;
  if (fstatvfs(root,st)) return -errno;
  if (!faccessat(root,"capacity-limited",F_OK,0)) {
    st->f_blocks=65536;
    st->f_frsize=st->f_bsize=4096;
    st->f_bavail=st->f_bfree=2;
  }
  return 0;
}
static int length_change(const char *path,off_t size,struct fuse_file_info *fi) {
  (void)fi;
  if (!direct_name(path+1) || worker("--hics-mounted-copy")) return -EPERM;
  int fd=openat(root,path+1,O_WRONLY|O_NOFOLLOW);
  if(fd<0) return -errno;
  int result=ftruncate(fd,size)?-errno:0;
  close(fd);
  return result;
}
static const char *component(const char *path) {
  if (!strcmp(path,"/readacl-cancel") || !strcmp(path,"/readacl-timeout")) return path+1;
  if (!strcmp(path,"/fields-cancel") || !strcmp(path,"/fields-timeout")) return path+1;
  if (!strcmp(path,"/inspect-cancel") || !strcmp(path,"/inspect-timeout")) return path+1;
  if (!strcmp(path, "/size-root") || !strcmp(path, "/size-child")) return path+1;
  for (int i = 0; stalled[i].path; ++i)
    if (!strcmp(path, stalled[i].path))
      return path + 1;
  if (direct_name(path+1)) return path+1;
  if (deposit(path+1) || description(path+1) ||
      (!strncmp(path, "/Trash/files/", 13) && deposit(path+13)))
    return path+1;
  if (!strcmp(path,"/restored") || !strcmp(path, "/Trash") || !strcmp(path, "/Trash/files") ||
      !strcmp(path, "/Trash/info") || !strcmp(path, "/Trash/files/receipt") ||
      !strcmp(path, "/Trash/info/receipt.trashinfo")) return path + 1;
  if (!strcmp(path, "/"))
    return ".";
  if (!strncmp(path, "/copy-", 6)) {
    const char *suffix = path + 6;
    if (!strcmp(suffix, "ok") || !strcmp(suffix, "cancel") ||
        !strcmp(suffix, "timeout") || !strcmp(suffix, "pause") ||
        !strcmp(suffix, "swap") || !strcmp(suffix, "batch") ||
        !strcmp(suffix, "conflict") || !strcmp(suffix, "grant"))
      return path + 1;
  }
  if (!strcmp(path, "/meta-source")) return path + 1;
  if (!strncmp(path, "/meta-", 6) || !strncmp(path, "/mode-", 6) || !strncmp(path, "/acls-", 6)) {
    const char *suffix = path + 6;
    if (!strcmp(suffix, "ok") || !strcmp(suffix, "stale") ||
        !strcmp(suffix, "swap") || !strcmp(suffix, "cancel") ||
        !strcmp(suffix, "readback"))
      return path + 1;
  }
  if (!strncmp(path, "/hard-", 6) || !strncmp(path, "/soft-", 6)) {
    const char *suffix = path + 6;
    if (!strcmp(suffix, "ok") || !strcmp(suffix, "source") ||
        !strcmp(suffix, "cancel") || !strcmp(suffix, "timeout") ||
        !strcmp(suffix, "success") || !strcmp(suffix, "swap") ||
        !strcmp(suffix, "before") || !strcmp(suffix, "occupied") ||
        !strcmp(suffix, "sync-error"))
      return path + 1;
  }
  if (!strncmp(path, "/tree-", 6) || !strncmp(path, "/sync-", 6)) {
    const char *suffix = path + 6;
    if (!strcmp(suffix, "ok") || !strcmp(suffix, "swap") ||
        !strcmp(suffix, "cancel") || !strcmp(suffix, "timeout"))
      return path + 1;
  }
  if (!strncmp(path, "/del-", 5) || !strncmp(path, "/dir-", 5)) {
    const char *suffix = path + 5;
    if (!strcmp(suffix, "success") || !strcmp(suffix, "cancel") ||
        !strcmp(suffix, "timeout") || !strcmp(suffix, "before") ||
        !strcmp(suffix, "swap") || !strcmp(suffix, "late"))
      return path + 1;
  }
  if (!strncmp(path, "/src-", 5) || !strncmp(path, "/dst-", 5)) {
    const char *suffix = path + 5;
    if (!strcmp(suffix, "success") || !strcmp(suffix, "cancel") ||
        !strcmp(suffix, "timeout") || !strcmp(suffix, "before") ||
        !strcmp(suffix, "swap") || !strcmp(suffix, "occupied"))
      return path + 1;
  }
  if (!strncmp(path, "/file-", 6) &&
      (!strcmp(path + 6, "success") || !strcmp(path + 6, "cancel") ||
       !strcmp(path + 6, "timeout") || !strcmp(path + 6, "sync-error") ||
       !strcmp(path + 6, "parent-sync") || !strcmp(path + 6, "before")))
    return path + 1;
  if (!strcmp(path, "/cancel") || !strcmp(path, "/timeout") ||
      !strcmp(path, "/before") || !strcmp(path, "/success") ||
      !strcmp(path, "/sync-error"))
    return path + 1;
  return NULL;
}
static int directory_probe(const char *name, const char *flag);
static int attributes(const char *path, struct stat *st,
                      struct fuse_file_info *fi) {
  if (!strcmp(path, "/forbidden-scope")) {
    int fd = openat(root, "scope-lookup", O_CREAT | O_WRONLY | O_NOFOLLOW, 0600);
    if (fd < 0) return -errno;
    close(fd);
    return -EIO;
  }
  (void)fi;
  const char *name = component(path);
  if (!name)
    return -ENOENT;
  for (int i = 0; stalled[i].path; ++i) {
    if (strcmp(path, stalled[i].path))
      continue;
    if (!strcmp(path, "/grant-cancel") && faccessat(root, "grant-ready", F_OK, 0))
      break;
    int rc = directory_probe(name, stalled[i].flag);
    if (rc) return rc;
  }
  if (!strncmp(name,"readacl-",8) && !worker("--hics-mounted-read-acl")) {
    int rc = directory_probe(name,"--hics-mounted-read-acl");
    if (rc) return rc;
  }
  if (!strncmp(name,"fields-",7) && !worker("--hics-mounted-fields")) {
    int rc = directory_probe(name,"--hics-mounted-fields");
    if (rc) return rc;
  }
  if (!strncmp(name,"inspect-",8) && !worker("--hics-mounted-inspect")) {
    int rc = directory_probe(name,"--hics-mounted-inspect");
    if (rc) return rc;
  }
  if (!strcmp(name,"size-root") && !worker("--hics-mounted-tree-root")) {
    int rc = directory_probe(name,"--hics-mounted-tree-root");
    if (rc) return rc;
  }
  if (!strcmp(name, "put-before") && !faccessat(root,"arm-put-before",F_OK,0)) {
    int rc = directory_probe(name, "--hics-mounted-trash-put");
    if (rc) return rc;
  }
  if (!strncmp(name, "tree-", 5) && !faccessat(root, "armed", F_OK, 0)) {
    int rc = directory_probe(name, "--hics-mounted-check-tree");
    if (rc)
      return rc;
  }
  return fstatat(root, name, st, AT_SYMLINK_NOFOLLOW) ? -errno : 0;
}
static int worker(const char *flag) {
  char proc[80], args[512] = {0};
  snprintf(proc, sizeof(proc), "/proc/%d/cmdline", fuse_get_context()->pid);
  int fd = open(proc, O_RDONLY);
  if (fd < 0)
    return -errno;
  ssize_t n = read(fd, args, sizeof(args) - 1);
  close(fd);
  size_t pos = strlen(args) + 1;
  if (n <= 0 || pos >= (size_t)n ||
      strcmp(args + pos, flag))
    return -EPERM;
  return 0;
}
static int acknowledge(const char *name, const char *scenario) {
  if (!strcmp(scenario, "cancel") || !strcmp(scenario, "timeout")) {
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
static int change_mode(const char *path, mode_t mode, struct fuse_file_info *fi) {
  (void)fi;
  const char *name = component(path);
  if (name && direct_name(name) && !worker("--hics-mounted-copy"))
    return fchmodat(root,name,mode,0) ? -errno : 0;
  if (!name || (!strncmp(name, "meta-", 5)
                    ? worker("--hics-mounted-directory-metadata")
                    : (strncmp(name, "mode-", 5) || worker("--hics-mounted-chmod"))))
    return -EPERM;
  if (fchmodat(root, name, mode, 0))
    return -errno;
  return acknowledge(name, name + 5);
}
static int read_acl(const char *path, const char *key, char *data, size_t size) {
  const char *name = component(path);
  if (!name || strncmp(name, "acls-", 5) || strcmp(key, "system.posix_acl_access"))
    return -ENODATA;
  int fd = openat(root, name, O_RDONLY | O_NOFOLLOW);
  if (fd < 0)
    return -errno;
  struct stat st;
  int fail = !strcmp(name, "acls-readback") && !fstat(fd, &st) && (st.st_mode & 0040);
  int n = fail ? -EIO : (int)fgetxattr(fd, key, data, size);
  int result = !fail && n < 0 ? -errno : n;
  close(fd);
  return result;
}
static int write_acl(const char *path, const char *key, const char *data, size_t size, int flags) {
  const char *name = component(path);
  if (!name || strncmp(name, "acls-", 5) || strcmp(key, "system.posix_acl_access") ||
      worker("--hics-mounted-acl"))
    return -EPERM;
  int fd = openat(root, name, O_RDONLY | O_NOFOLLOW);
  if (fd < 0)
    return -errno;
  int result = fsetxattr(fd, key, data, size, flags) ? -errno : 0;
  close(fd);
  return result ? result : acknowledge(name, name + 5);
}
static int directory_probe(const char *name, const char *flag) {
  int rc = worker(flag);
  if (rc)
    return rc;
  char marker[64];
  snprintf(marker, sizeof(marker), "entered-%s", name);
  int fd = openat(root, marker, O_CREAT | O_WRONLY | O_NOFOLLOW, 0600);
  if (fd < 0)
    return -errno;
  close(fd);
  return acknowledge(name, !strcmp(name + 5, "ok") ? "ok" : "cancel");
}
static int tree_open(const char *path, struct fuse_file_info *fi) {
  (void)fi;
  if (!strcmp(path,"/size-child"))
    return directory_probe("size-child","--hics-mounted-tree-child");
  return 0;
}
static int panel_read(const char *path, void *buf, fuse_fill_dir_t fill,
                      off_t offset, struct fuse_file_info *fi,
                      enum fuse_readdir_flags flags) {
  (void)fi;
  (void)flags;
  int info = !strcmp(path, "/Trash/info");
  if (!info && strcmp(path, "/Trash/files")) return -ENOENT;
  if (offset) return 0;
  if (info && !faccessat(root,"arm-panel-list",F_OK,0)) {
    int rc = directory_probe("panel-list","--hics-mounted-trash-list");
    if (rc) return rc;
  }
  if (!info && !faccessat(root,"arm-panel-size",F_OK,0)) {
    int rc = directory_probe("panel-size","--hics-mounted-trash-size");
    if (rc) return rc;
  }
  const char *entry = info ? "receipt.trashinfo" : "receipt";
  if (!faccessat(root,info ? "Trash/info/receipt.trashinfo" : "Trash/files/receipt",F_OK,0))
    fill(buf,entry,NULL,0,0);
  return 0;
}
static int read_source(const char *path, char *data, size_t count,
                       off_t offset, struct fuse_file_info *fi) {
  (void)fi;
  const char *name = component(path);
  if (!name) return -EIO;
  if (!strcmp(name, "Trash/info/receipt.trashinfo")) {
    if (worker("--hics-mounted-trash-receipt") && worker("--hics-mounted-restore") &&
        worker("--hics-mounted-purge") && worker("--hics-mounted-trash-list")) return -EPERM;
    if (!offset && !faccessat(root,"arm-restore-cancel",F_OK,0)) {
      int rc = directory_probe("restore-cancel","--hics-mounted-restore");
      if (rc) return rc;
    }
    if (!offset && !faccessat(root, "arm-receipt-cancel", F_OK, 0)) {
      int rc = directory_probe("receipt-cancel", "--hics-mounted-trash-receipt");
      if (rc) return rc;
    }
    if (!offset && !faccessat(root, "arm-receipt-timeout", F_OK, 0)) {
      int rc = directory_probe("receipt-timeout", "--hics-mounted-trash-receipt");
      if (rc) return rc;
    }
  } else if (strncmp(name, "copy-", 5)) return -EIO;
  else if (!offset) {
    int rc = directory_probe(name, "--hics-mounted-copy");
    if (rc) return rc;
  }
  int fd = openat(root, name, O_RDONLY | O_NOFOLLOW);
  if (fd < 0) return -errno;
  int n = (int)pread(fd, data, count, offset);
  int result = n < 0 ? -errno : n;
  close(fd);
  return result;
}
static int remove_entry(const char *path, int directory) {
  const char *name = component(path);
  if (!name || strncmp(name, directory ? "dir-" : "del-", 4))
    return -EINVAL;
  int rc = worker(directory ? "--hics-mounted-rmdir" : "--hics-mounted-unlink");
  if (rc)
    return rc;
  if (unlinkat(root, name, directory ? AT_REMOVEDIR : 0))
    return -errno;
  return acknowledge(name, name + 4);
}
static int remove_folder(const char *path) { return remove_entry(path, 1); }
static int remove_file(const char *path) {
  int payload = !strcmp(path, "/Trash/files/receipt");
  if (!payload && strcmp(path, "/Trash/info/receipt.trashinfo"))
    return remove_entry(path, 0);
  if (worker("--hics-mounted-purge") && (payload || worker("--hics-mounted-restore")))
    return -EPERM;
  if (!payload && !faccessat(root, "fail-info", F_OK, 0)) return -EIO;
  if (unlinkat(root, path + 1, 0)) return -errno;
  if (payload && !faccessat(root, "arm-purge-lost", F_OK, 0))
    return directory_probe("purge-lost", "--hics-mounted-purge");
  return 0;
}
static int read_link(const char *path, char *bytes, size_t size) {
  const char *name = component(path);
  if (!name || strncmp(name, "soft-", 5) || !size)
    return -EINVAL;
  ssize_t n = readlinkat(root, name, bytes, size - 1);
  if (n < 0)
    return -errno;
  bytes[n] = 0;
  return 0;
}
static int publish_link(const char *value, const char *path, int hard) {
  const char *name = component(path);
  if (!name || strncmp(name, hard ? "hard-" : "soft-", 5))
    return -EINVAL;
  int rc = worker(hard ? "--hics-mounted-hardlink" : "--hics-mounted-symlink");
  if (rc)
    return rc;
  if (hard) {
    if (strcmp(value, "/hard-source"))
      return -EINVAL;
    if (linkat(root, "hard-source", root, name, 0))
      return -errno;
  } else if (symlinkat(value, root, name))
    return -errno;
  return acknowledge(name, name + 5);
}
static int hardlink_file(const char *value, const char *path) {
  return publish_link(value, path, 1);
}
static int symlink_file(const char *value, const char *path) {
  return publish_link(value, path, 0);
}
static int move_entry(const char *from, const char *to, unsigned flags) {
  const char *src = component(from), *dst = component(to);
  if (src && dst && deposit(src) && !strncmp(dst,"Trash/files/",12) &&
      !strcmp(src,dst+12) && flags == RENAME_NOREPLACE && !worker("--hics-mounted-trash-put")) {
    if (renameat2(root, src, root, dst, flags)) return -errno;
    return acknowledge(src,src+4);
  }
  if (!strcmp(from, "/Trash/files/receipt") && !strcmp(to, "/restored") &&
      flags == RENAME_NOREPLACE && !worker("--hics-mounted-restore"))
    return renameat2(root, src, root, dst, flags) ? -errno : 0;
  if (!src || !dst || strncmp(src, "src-", 4) || strncmp(dst, "dst-", 4) ||
      strcmp(src + 4, dst + 4) || flags != RENAME_NOREPLACE)
    return -EINVAL;
  int rc = worker("--hics-mounted-rename");
  if (rc)
    return rc;
  if (renameat2(root, src, root, dst, flags))
    return -errno;
  return acknowledge(dst, dst + 4);
}
static int publish(const char *path, mode_t mode, struct fuse_file_info *fi) {
  const char *name = component(path);
  if (!name || !strcmp(name, "."))
    return -EINVAL;
  if (fi && ((description(name) && !worker("--hics-mounted-trash-put")) ||
             (direct_name(name) && !worker("--hics-mounted-copy")))) {
    int fd = openat(root,name,O_CREAT|O_EXCL|O_WRONLY|O_NOFOLLOW,mode);
    if (fd < 0) return -errno;
    close(fd);
    return 0;
  }
  int rc = worker(fi ? "--hics-mounted-create-file" : "--hics-mounted-mkdir");
  if (rc)
    return rc;
  if (fi) {
    if (strncmp(name, "file-", 5))
      return -EINVAL;
    int file =
        openat(root, name, O_CREAT | O_EXCL | O_WRONLY | O_NOFOLLOW, mode);
    if (file < 0)
      return -errno;
    close(file);
  } else if (mkdirat(root, name, mode))
    return -errno;
  const char *scenario = fi ? name + 5 : name;
  return acknowledge(name, scenario);
}
static int write_info(const char *path, const char *data, size_t count,
                      off_t offset, struct fuse_file_info *fi) {
  (void)fi;
  if (direct_name(path+1)) {
    if (worker("--hics-mounted-copy")) return -EPERM;
    if (!strcmp(path,"/direct-full")) return -ENOSPC;
    if (!strcmp(path,"/direct-late")) {
      int rc=directory_probe(path+1,"--hics-mounted-copy");
      if (rc) return rc;
    }
  } else if (!description(path+1) || worker("--hics-mounted-trash-put")) return -EPERM;
  int fd=openat(root,path+1,O_WRONLY|O_NOFOLLOW);
  if (fd<0) return -errno;
  int n=(int)pwrite(fd,data,count,offset);
  int result=n<0?-errno:n;
  close(fd);
  return result;
}
static int create_folder(const char *path, mode_t mode) {
  return publish(path, mode, NULL);
}
static int sync_folder(const char *path, int datasync,
                       struct fuse_file_info *fi) {
  (void)datasync;
  if (!strcmp(path, "/meta-readback")) return -EIO;
  if (!strcmp(path, "/") && !faccessat(root, "refuse-link-sync", F_OK, 0))
    return -EIO;
  if (!strncmp(path, "/sync-", 6) && strcmp(path, "/sync-error") && component(path))
    return directory_probe(path + 1, "--hics-mounted-sync-directory");
  (void)fi;
  // The final scenario fails only after file fsync and the subsequent
  // parent fsync have both reached the server, in that order.
  if (!strcmp(path, "/file-parent-sync")) {
    int fd = openat(root, "file-synced", O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (fd < 0)
      return -errno;
    close(fd);
  }
  if (!strcmp(path, "/") && !faccessat(root, "file-synced", F_OK, 0)) {
    int fd =
        openat(root, "parent-sync-refused", O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (fd < 0)
      return -errno;
    close(fd);
    return -EIO;
  }
  return (!strcmp(path, "/sync-error") || !strcmp(path, "/file-sync-error"))
             ? -EIO
             : 0;
}
static void *configure(struct fuse_conn_info *connection, struct fuse_config *config) {
  connection->want |= connection->capable & FUSE_CAP_POSIX_ACL;
  config->use_ino = 1;
  return NULL;
}
int main(int argc, char **argv) {
  root = open("backing", O_RDONLY | O_DIRECTORY | O_NOFOLLOW);
  if (root < 0)
    return 1;
  const struct fuse_operations ops = {.init = configure,
                                      .getattr = attributes,
                                      .read = read_source,
                                      .write = write_info,
                                      .statfs = capacity,
                                      .truncate = length_change,
                                      .opendir = tree_open,
                                      .readdir = panel_read,
                                      .chmod = change_mode,
                                      .getxattr = read_acl,
                                      .setxattr = write_acl,
                                      .rename = move_entry,
                                      .link = hardlink_file,
                                      .symlink = symlink_file,
                                      .readlink = read_link,
                                      .unlink = remove_file,
                                      .rmdir = remove_folder,
                                      .mkdir = create_folder,
                                      .create = publish,
                                      .fsync = sync_folder,
                                      .fsyncdir = sync_folder};
  return fuse_main(argc, argv, &ops, NULL);
}
