// Read-only, one-shot Git extension. No Git CLI, filters, hooks or shell
// commands.
#include <QByteArray>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <cstdio>
#include <git2.h>
#include <sys/resource.h>

namespace {
constexpr int limit = 1024 * 1024;

int output(const QJsonObject &value) {
  auto bytes = QJsonDocument(value).toJson(QJsonDocument::Compact);
  if (bytes.size() > limit)
    bytes = R"({"error":"limit"})";
  return std::fwrite(bytes.data(), 1, bytes.size(), stdout) ==
                 size_t(bytes.size())
             ? 0
             : 1;
}

// Do not pass an arbitrary pathspec to libgit2. Only render an entry from the
// current status list, matched by its exact byte name (including literal '*').
bool appendPatch(git_repository *repo, const QByteArray &name, bool staged,
                 git_tree *head, QJsonObject &result) {
  git_diff_options options = GIT_DIFF_OPTIONS_INIT;
  char *path = const_cast<char *>(name.constData());
  options.pathspec = {&path, 1};
  options.flags = GIT_DIFF_DISABLE_PATHSPEC_MATCH | GIT_DIFF_INCLUDE_UNTRACKED |
                  GIT_DIFF_SHOW_UNTRACKED_CONTENT;
  options.max_size = limit;
  git_diff *diff = nullptr;
  const int rc =
      staged ? git_diff_tree_to_index(&diff, repo, head, nullptr, &options)
             : git_diff_index_to_workdir(&diff, repo, nullptr, &options);
  if (rc < 0)
    return false;
  git_buf buffer = GIT_BUF_INIT;
  const bool ok = git_diff_to_buf(&buffer, diff, GIT_DIFF_FORMAT_PATCH) == 0;
  if (ok && buffer.size) {
    if (buffer.size > limit)
      result["error"] = "limit";
    else
      result[staged ? "staged" : "working"] =
          QString::fromUtf8(buffer.ptr, buffer.size);
  }
  git_buf_dispose(&buffer);
  git_diff_free(diff);
  return ok;
}

int inspect(git_repository *repo, const QByteArray &key) {
  git_reference *ref = nullptr;
  git_object *head = nullptr;
  const int rc = git_repository_head(&ref, repo);
  QString branch;
  if (rc == GIT_EUNBORNBRANCH) {
    if (git_reference_lookup(&ref, repo, "HEAD") < 0)
      return output({{"error", "head"}});
    branch = QString::fromUtf8(git_reference_symbolic_target(ref));
    if (branch.startsWith("refs/heads/"))
      branch.remove(0, 11);
  } else {
    if (rc < 0 || git_reference_peel(&head, ref, GIT_OBJECT_TREE) < 0)
      return output({{"error", "head"}});
    branch =
        git_repository_head_detached(repo) == 1
            ? QString::fromLatin1(git_oid_tostr_s(git_reference_target(ref)))
                  .left(12)
            : QString::fromUtf8(git_reference_shorthand(ref));
  }
  git_reference_free(ref);
  QJsonObject result{{"branch", branch},
                     {"root", QString::fromUtf8(git_repository_workdir(repo))}};
  git_status_options options = GIT_STATUS_OPTIONS_INIT;
  options.flags = GIT_STATUS_OPT_INCLUDE_IGNORED |
                  GIT_STATUS_OPT_INCLUDE_UNTRACKED |
                  GIT_STATUS_OPT_RECURSE_UNTRACKED_DIRS |
                  GIT_STATUS_OPT_EXCLUDE_SUBMODULES | GIT_STATUS_OPT_NO_REFRESH;
  git_status_list *list = nullptr;
  if (git_status_list_new(&list, repo, &options) < 0)
    return output({{"error", "status"}});
  QJsonArray rows;
  bool found = false;
  for (size_t i = 0; i < git_status_list_entrycount(list); i++) {
    const auto *entry = git_status_byindex(list, i);
    const auto *delta = entry->index_to_workdir ? entry->index_to_workdir
                                                : entry->head_to_index;
    if (!delta)
      continue;
    const QByteArray name(delta->new_file.path);
    const auto id = name.toBase64();
    const auto status = entry->status;
    const bool ignored = status & GIT_STATUS_IGNORED;
    if (!key.isEmpty()) {
      if (id != key || ignored || name.endsWith('/'))
        continue;
      found = true;
      if (!appendPatch(repo, name, true, reinterpret_cast<git_tree *>(head),
                       result) ||
          !appendPatch(repo, name, false, nullptr, result))
        result["error"] = "diff";
      break;
    }
    if (rows.size() >= 4096) {
      result["limited"] = true;
      break;
    }
    const QString kind =
        ignored                          ? "ignored"
        : status & GIT_STATUS_CONFLICTED ? "conflict"
        : status & (GIT_STATUS_WT_DELETED | GIT_STATUS_INDEX_DELETED)
            ? "deleted"
        : status & (GIT_STATUS_WT_NEW | GIT_STATUS_INDEX_NEW) ? "new"
                                                              : "modified";
    rows.append(QJsonObject{{"name", QString::fromUtf8(name)},
                            {"key", QString::fromLatin1(id)},
                            {"kind", kind},
                            {"preview", !ignored && !name.endsWith('/')}});
  }
  git_status_list_free(list);
  git_object_free(head);
  if (!key.isEmpty() && !found)
    return output({{"error", "stale"}});
  result["rows"] = rows;
  return output(result);
}
} // namespace
int main(int argc, char **argv) {
  if (argc != 3 || argv[1][0] != '/')
    return 2;
  const rlimit budget{512 * 1024 * 1024, 512 * 1024 * 1024};
  if (setrlimit(RLIMIT_AS, &budget) != 0 || git_libgit2_init() < 0)
    return 2;
  git_repository *repo = nullptr;
  const int rc = git_repository_open_ext(&repo, argv[1], 0, nullptr);
  const int code =
      rc < 0 || git_repository_is_bare(repo)
          ? output({{"error", rc == GIT_ENOTFOUND ? "missing" : "repository"}})
          : inspect(repo, argv[2]);
  git_repository_free(repo);
  git_libgit2_shutdown();
  return code;
}
