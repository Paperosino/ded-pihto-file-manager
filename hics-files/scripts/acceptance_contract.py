"""Portable receipt validation. No subprocess supplied by a matrix is ever executed."""
import ast
from functools import lru_cache
import hashlib
import json
from pathlib import Path
import re
import subprocess

RECEIPTS = "docs/implementation/acceptance"
MATRIX = "docs/implementation/audits/criteria"
HEX = re.compile(r"[0-9a-f]{64}")
OWNER = {"REQ-META-049", "REQ-META-077", "REQ-META-079"}
GUI = re.compile(r"\b(gui|qml|ui|pointer|dialog|viewport|toolbar)\b|интерфейс|мышью|диалог|кнопк|видим.*отч[её]т", re.I)
COMMON = ("requirements", "format", "clippy", "workspace", "build")
STATIC = ("fields", "hierarchy", "contrast", "motion", "translations")
SCENES = ("capture", "audit", "product", "frames")
ACL = ("pointer", "revisions")
ANIMATION = ("normal", "reduced")
PROBE = re.compile(r"gui:[A-Z][A-Z_]*|rust:hics-fm-[a-z0-9-]+:[a-zA-Z0-9_]+(?:::[a-zA-Z0-9_]+)*|copy-order|mime-lazy|contrast|motion|script:[a-z0-9-]+")


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False,
                                     separators=(",", ":")).encode()).hexdigest()


def required_ids(current, base):
    old, new = base.matrices(), current.matrices()
    prior_receipts = base.matrices(RECEIPTS)
    receipts = current.matrices(RECEIPTS)
    for name in prior_receipts - receipts:
        if current.rows.get(name[:-5],{}).get("status")=="met":
            raise ValueError(f"{name}: removed acceptance receipt")
    result = []
    for key, row in current.rows.items():
        if row["status"] != "met":
            continue
        def claim(r):
            return {k:v for k,v in r.items() if k != "line"}
        filename=key+".json"
        if filename in receipts and (filename not in prior_receipts or
                current.read(f"{RECEIPTS}/{filename}") != base.read(f"{RECEIPTS}/{filename}")):
            result.append(key)
        elif claim(row) != claim(base.rows.get(key, {})):
            result.append(key)
        elif key+".json" in new:
            path = f"{MATRIX}/{key}.json"
            if key+".json" not in old or current.read(path) != base.read(path):
                result.append(key)
    return sorted(result)


def sources(snapshot, root):
    """Match working contents to the exact index/commit, including new nonignored files."""
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root)
    def relevant(name):
        return not name.startswith("docs/") or name.startswith("docs/implementation/visual-reviews/")
    records = {}
    if snapshot.ref is None:
        for raw in git("ls-files", "-z", "--cached", "--others", "--exclude-standard").split(b"\0"):
            name = raw.decode()
            if not name or not relevant(name):
                continue
            path = root/name
            if path.is_symlink():
                raise ValueError(f"unverified symlink {name}")
            if not path.exists():
                continue
            content = path.read_bytes()
            header = f"blob {len(content)}\0".encode()
            algo = "sha256" if len(snapshot.object_format) == 64 else "sha1"
            records[name] = [100755 if path.stat().st_mode & 0o100 else 100644,
                             hashlib.new(algo, header+content).hexdigest()]
    else:
        entries = git("ls-files", "--stage", "-z") if snapshot.ref == "" else git("ls-tree", "-r", "-z", snapshot.ref, "--", ".")
        for record in entries.split(b"\0"):
            if not record:
                continue
            meta, raw = record.split(b"\t", 1)
            name = raw.decode()
            if not relevant(name):
                continue
            mode, second, third = meta.decode().split()
            if mode not in ("100644", "100755") or (snapshot.ref == "" and third != "0"):
                raise ValueError(f"unsupported index entry {name}")
            records[name] = [int(mode),second if snapshot.ref == "" else third]
    # Earlier receipts predate the freeze. Once introduced, the actual policy
    # inputs (including the workflow outside this workspace) invalidate reuse.
    if "tests/golden/hics-fm-api.txt" in records:
        workflows = set()
        if "scripts/ci_reports.py" in records:
            folder = "../.github/workflows"
            if snapshot.ref is None:
                workflows = {str(path.relative_to(root)) for path in (root/folder).glob("*.y*ml")}
            else:
                listing = (git("ls-files", "-z", "--", folder) if snapshot.ref == ""
                           else git("ls-tree", "-r", "--name-only", "-z", snapshot.ref, "--", folder))
                workflows = {name.decode() for name in listing.split(b"\0") if name.endswith((b".yaml", b".yml"))}
        motion = set()
        if "crates/hics-fm-qt/motion_build.rs" in records:
            paths = ["../motion/"+name for name in
                     ("src", "include", "cmake", "tokens-v1.json", "CMakeLists.txt")]
            if snapshot.ref is None:
                listing = git("ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *paths)
            elif snapshot.ref == "":
                listing = git("ls-files", "-z", "--", *paths)
            else:
                listing = git("ls-tree", "-r", "--name-only", "-z", snapshot.ref, "--", *paths)
            motion = {name.decode() for name in listing.split(b"\0") if name}
        for path in (*sorted(motion), *sorted(workflows), "docs/qa/required-platforms.json", "docs/qa/contract-review.json",
                     "docs/qa/defects/contract-floor.md", "docs/spec/00-vision.md",
                     "docs/spec/14-keyboard.md", "docs/spec/22-testing-qa.md", "docs/spec/26-risks.md", "../.github/workflows/files-contracts.yml",
                     *(["docs/qa/coverage.py","docs/qa/feature-steps.txt","docs/known-differences.md",
                         "docs/spec/01-competitive-analysis.md"] if "scripts/quality_routes.py" in records else []),
                     *(["../.github/workflows/files-quality.yml"] if "scripts/check-listing-nightly.py" in records else [])):
            if snapshot.ref is None:
                file = root/path
                if file.is_symlink():
                    raise ValueError(f"unverified symlink {path}")
                if file.is_file():
                    records[path] = [100644,git("hash-object","--",path).decode().strip()]
            else:
                entry = (git("ls-files", "--stage", "--", path) if snapshot.ref == ""
                         else git("ls-tree", snapshot.ref, "--", path))
                if entry:
                    mode, second, third = entry.split(b"\t",1)[0].decode().split()
                    if mode != "100644" or (snapshot.ref == "" and third != "0"):
                        raise ValueError(f"unsupported contract input {path}")
                    records[path] = [100644,second if snapshot.ref == "" else third]
    return records


def inputs(snapshot, root):
    if not hasattr(snapshot, "_acceptance"):
        snapshot.object_format = subprocess.check_output(["git","rev-parse","HEAD"], cwd=root).strip()
        snapshot._acceptance = sources(snapshot,root)
    return snapshot._acceptance


def changes(current,base,root):
    now, old = inputs(current,root), inputs(base,root)
    return sorted(k for k in now.keys() | old.keys() if now.get(k)!=old.get(k))


def probes(key, matrix, strict=True):
    result = set()
    for i, item in enumerate(matrix["criteria"],1):
        if item["verdict"] != "PASS":
            continue
        names = item.get("probes", [])
        if not isinstance(names,list) or any(not isinstance(n,str) or not PROBE.fullmatch(n) for n in names):
            raise ValueError(f"{key} criterion {i}: invalid probes")
        if strict and not names:
            raise ValueError(f"{key} criterion {i}: add probes to PASS before acceptance")
        context = " ".join(item.get(k,"") for k in ("condition","route","check"))
        if strict and GUI.search(context) and not any(n.startswith("gui:") for n in names):
            raise ValueError(f"{key} criterion {i}: GUI evidence needs a product scenario")
        result.update(names)
    return result


# Shared floor for the chapter 22 §7.3 cancellation matrix. A changed
# criterion must not silently drop a family, transfer mode or late commit.
CANCELLATION = (
    "rust:hics-fm-backend-local:copy::tests::cancel_tests::staged_cancellation_stops_at_each_boundary_without_leaks",
    "rust:hics-fm-backend-local:copy::tests::cancel_tests::direct_cancellation_reports_visible_prefix_at_each_boundary",
    "rust:hics-fm-backend-local:copy::tests::transfer_tests::cancellation_inside_range_sendfile_and_buffered_transfer_stops_before_next_chunk",
    "rust:hics-fm-backend-local:tests::guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards",
    "rust:hics-fm-backend-local:tests::guarded_unlink_and_rmdir_honour_cancellation_without_touching_referents",
    "rust:hics-fm-backend-local:tests::cancelled_listing_never_sends_another_batch_or_false_completion",
    "rust:hics-fm-backend-local:copy_stream::tests::stream::cancelled_finish_never_starts_the_verifier",
    "rust:hics-fm-backend-local:copy_stream::tests::stream::cancellation_inside_finish_rejects_late_verified_identity",
    "rust:hics-fm-ops:explicit_cancel_after_publication_keeps_one_durable_commit",
    "rust:hics-fm-qt:copy_job::preflight::tests::preflight_pause_before_target_can_cancel_without_issuing_any_request",
    "script:long-cancel",
    "rust:hics-fm-backend-local:copy::tests::cancellation_is_acknowledged_within_one_second_at_every_copy_checkpoint",
)

# Matrices are part of signed-off evidence. Resolve their stable probe IDs
# to the Rust module layout of the build being checked, never from a receipt.
_STREAM = "rust:hics-fm-backend-local:copy_stream::"
_PREFLIGHT = "rust:hics-fm-qt:copy_job::"
_MOVES = (
    (_STREAM, "stream_tests::", "tests::stream::", (
        "cancelled_finish_never_starts_the_verifier",
        "cancellation_inside_finish_rejects_late_verified_identity",
        "stream_destination_refuses_direct_mode_without_creating_a_target",
    )),
    (_PREFLIGHT, "tests::", "preflight::tests::", (
        "preflight_pause_before_target_can_cancel_without_issuing_any_request",
        "preflight_pause_finishes_inflight_stat_but_does_not_construct_next_request",
    )),
)


@lru_cache(maxsize=8)
def historical_floor(source):
    # Read only literal strings. Never import or execute a historical script.
    for node in ast.parse(source).body:
        if isinstance(node, ast.Assign) and any(
                isinstance(t, ast.Name) and t.id == "CANCELLATION" for t in node.targets):
            return frozenset(ast.literal_eval(node.value))
    return frozenset()


def resolve_stages(stages, floor=()):
    mapping = {}
    for prefix, before, after, tests in _MOVES:
        legacy = any(prefix + before + test in floor for test in tests)
        for test in tests:
            old, new = prefix + before + test, prefix + after + test
            mapping[new if legacy else old] = old if legacy else new
    return list(dict.fromkeys(mapping.get(stage, stage) for stage in stages))


def security_inventory():
    path = Path(__file__).resolve().parents[1] / "qa/security/privilege-map.json"
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("privileged") != []:
        raise ValueError("privileged tests require a separately reviewed CI job")
    items = data.get("unprivileged")
    if not isinstance(items, list) or not items or not all(
        isinstance(p, str) and p.startswith(("gui:", "rust:", "script:"))
        and PROBE.fullmatch(p) for p in items
    ) or len(items) != len(set(items)):
        raise ValueError("invalid or duplicate security probes")
    return set(items)


def plan(key, matrix, paths, strict=True):
    names=probes(key,matrix,strict)
    # Historical matrices shared a path whose implementation was replaced twice.
    if key in {"REQ-ENG-034", "REQ-ENG-038"}:
        names.add("script:governance-" + key[-3:])
    if key == "REQ-ENG-012":
        names.add("script:governance")
    if key in {"REQ-ENG-065", "REQ-UX-003"}:
        from cancel_admission import mandatory
        names.update(mandatory(key))
    if key == "REQ-ENG-065":
        from cancellation_contract import stages as cancellation_stages
        names.update(cancellation_stages(CANCELLATION))
    names.update({
        "REQ-SEARCH-045": (
            "rust:hics-fm-search:durable::tests::boundaries::newly_inherited_ignore_restricts_both_slots",
            "rust:hics-fm-search:durable::tests::boundaries::ancestor_policy_wakes_background_without_child_event",
            "rust:hics-fm-search:durable::tests::boundaries::disabled_patterns_do_not_suppress_marker",
        ),
        "REQ-SEARCH-034": (
            "rust:hics-fm-search:durable::tests::boundaries::missing_policy_history_cannot_resume",
            "rust:hics-fm-search:tests::resume_after_process_death",
        ),
        "REQ-SEARCH-031": (
            "rust:hics-fm-search:durable::tests::boundaries::renamed_subtree_keeps_only_new_paths",
        ),
        "REQ-SEARCH-029": (
            "rust:hics-fm-search:scope::tests::stamps_use_pinned_parent_and_reject_redirects",
            "rust:hics-fm-search:durable::tests::boundaries::swapped_directory_cannot_receive_watches",
            "rust:hics-fm-search:durable::tests::boundaries::replacement_is_a_rebuild_even_with_same_children",
            "rust:hics-fm-search:tests::incremental_refresh_tracks_real_events",
        ),
        "REQ-SEARCH-084": (
            "rust:hics-fm-search:scope::tests::pending_and_error_require_same_directory",
            "rust:hics-fm-search:recovery::tests::disk_fault_stops_root_and_recovers",
        ),
        "REQ-SEARCH-047": (
            "rust:hics-fm-search:durable::tests::boundaries::initially_hidden_subtree_returns_when_marker_removed",
            "rust:hics-fm-search:durable::tests::boundaries::removed_marker_wakes_worker_without_watching_private_tree",
            "rust:hics-fm-search:durable::tests::boundaries::disabled_patterns_do_not_suppress_marker",
            "rust:hics-fm-search:scope::tests::late_marker_invalidates_answer",
            "rust:hics-fm-search:execution::tests::marker_restricts_existing_index_and_nested_search_even_when_dangling",
        ),
        "REQ-VIEW-093": ("script:group-views", "gui:DISPLAY_LIGHT", "gui:DISPLAY_DARK"),
        "REQ-VIEW-094": ("script:group-views", "gui:DISPLAY_LIGHT", "gui:DISPLAY_DARK"),
        "REQ-VIEW-082": ("script:sort-locales",),
        "REQ-VIEW-084": ("script:sort-locales",),
        "REQ-VIEW-110": ("gui:BRANCH","rust:hics-fm-search:execution::tests::branch_depth_bytes_exclusions_and_cancellation"),
        "REQ-SEARCH-022": ("rust:hics-fm-search:execution::tests::gitignore_policy_reopens_in_isolated_home",),
        "REQ-SEARCH-023": ("gui:LIMIT",),
        "REQ-SEARCH-024": ("gui:DENIED",),
        "REQ-SEARCH-067": ("gui:SEARCH",),
        "REQ-SEARCH-068": ("gui:SEARCH","gui:BRANCH"),
        "REQ-SEARCH-072": ("gui:SEARCH",),
        "REQ-SEARCH-025": (
            "rust:hics-fm-search:durable::tests::boundaries::intermediate_redirect_cannot_authorize_refresh",
            "rust:hics-fm-search:scope::tests::ancestors_cannot_redirect_metadata",
            "rust:hics-fm-search:execution::tests::marker_cycles_and_cancelled_traversal",
        ),
        "REQ-SEARCH-021": (
            "rust:hics-fm-search:execution::tests::nested_mount_and_symlink_are_excluded",
        ),
        "REQ-SEARCH-020": (
            "rust:hics-fm-search:scope::tests::cancellation_precedes_root_io",
            "rust:hics-fm-search:execution::tests::cancel_disk_walk",
        ),
        "REQ-VFS-032": (
            "rust:hics-fm-search:scope::tests::stamps_use_pinned_parent_and_reject_redirects",
            "rust:hics-fm-search:durable::tests::boundaries::intermediate_redirect_cannot_authorize_refresh",
            "rust:hics-fm-search:durable::tests::boundaries::replacement_is_a_rebuild_even_with_same_children",
            "rust:hics-fm-search:scope::tests::pinned_rows_never_switch_directory",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::record_identity_follows_open_file",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::pinned_parent_survives_info_redirect",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::redirected_files_refused_before_mutation",
        ),
        "REQ-VFS-033": (
            "rust:hics-fm-search:scope::tests::stamps_use_pinned_parent_and_reject_redirects",
            "rust:hics-fm-search:durable::tests::boundaries::intermediate_redirect_cannot_authorize_refresh",
            "rust:hics-fm-search:scope::tests::bounded_retry_preserves_other_errors",
            "rust:hics-fm-search:scope::tests::ancestors_cannot_redirect_metadata",
            "rust:hics-fm-backend-local:volume::tests::scratch_stays_in_pinned_directory",
            "rust:hics-fm-backend-local:ensure_layout_refuses_a_symlinked_files_directory",
        ),
        "REQ-SEC-020": (
            "rust:hics-fm-search:scope::tests::stamps_use_pinned_parent_and_reject_redirects",
            "rust:hics-fm-search:durable::tests::boundaries::swapped_directory_cannot_receive_watches",
            "rust:hics-fm-search:durable::tests::boundaries::replacement_is_a_rebuild_even_with_same_children",
            "rust:hics-fm-search:scope::tests::pinned_rows_never_switch_directory",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::changed_record_blocks_mutations",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::linked_record_survives_cleanup",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::recorded_parent_follows_descriptor_not_old_name",
        ),
        "REQ-SEC-021": (
            "rust:hics-fm-search:scope::tests::stamps_use_pinned_parent_and_reject_redirects",
            "rust:hics-fm-search:durable::tests::boundaries::intermediate_redirect_cannot_authorize_refresh",
            "rust:hics-fm-search:scope::tests::ancestors_cannot_redirect_metadata",
            "rust:hics-fm-search:scope::tests::bounded_retry_preserves_other_errors",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::pinned_parent_survives_info_redirect",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::redirected_files_refused_before_mutation",
            "rust:hics-fm-backend-local:ensure_layout_refuses_a_symlinked_files_directory",
        ),
        "REQ-SEC-022": (
            "rust:hics-fm-search:scope::tests::explicit_alias_and_saved_root_differ",
            "rust:hics-fm-search:scope::tests::magic_and_virtual_roots_are_refused",
            "rust:hics-fm-search:scope::tests::pinned_rows_never_switch_directory",
            "rust:hics-fm-search:scope::tests::saved_catalog_requires_same_directory",
            "rust:hics-fm-search:scope::tests::pending_and_error_require_same_directory",
            "rust:hics-fm-search:scope::tests::non_utf8_selection_round_trips",
            "script:root-policy",
            "rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::recorded_parent_follows_descriptor_not_old_name",
        ),
        "REQ-OBS-292": (
            "script:vfs-guidance",
            "rust:hics-fm-vfs:diagnostics::tests::all_error_variants_mapped",
            "rust:hics-fm-vfs:diagnostics::tests::error_source_chain_preserved",
        ),
        "REQ-VFS-103": (
            "script:vfs-guidance",
            "rust:hics-fm-vfs:diagnostics::tests::all_error_variants_mapped",
            "rust:hics-fm-vfs:diagnostics::tests::error_source_chain_preserved",
        ),
        "REQ-ENG-040": (
            "script:vfs-guidance",
            "rust:hics-fm-vfs:diagnostics::tests::all_error_variants_mapped",
            "rust:hics-fm-vfs:diagnostics::tests::error_source_chain_preserved",
        ),
        "REQ-TEST-056": (
            "rust:hics-fm-vfs:c17_c19_c42_quota_and_readonly_preserve_content",
        ),
        "REQ-OPS-954": (
            "rust:hics-fm-backend-local:copy::tests::capacity_failure_stops_at_first_rejected_offset",
            "rust:hics-fm-backend-local:copy::tests::direct_name_replacement_reports_publication_and_keeps_replacement",
        ),
        "REQ-OPS-944": (
            "rust:hics-fm-backend-local:copy_stream::tests::stream::stream_destination_refuses_direct_mode_without_creating_a_target",
        ),
        "REQ-META-045": (
            "rust:hics-fm-vfs:diagnostics::tests::error_source_chain_preserved",
            "script:vfs-guidance",
        ),
        "REQ-ENG-039": (
            "rust:hics-fm-vfs:diagnostics::tests::capacity_context_preserves_source_and_publication",
            "rust:hics-fm-backend-local:copy::tests::capacity_failure_stops_at_first_rejected_offset",
        ),
        "REQ-ENG-037": (
            "rust:hics-fm-vfs:diagnostics::tests::capacity_context_preserves_source_and_publication",
            "rust:hics-fm-vfs:diagnostics::tests::error_source_chain_preserved",
        ),
        "REQ-VFS-086": (
            "rust:hics-fm-vfs:diagnostics::tests::capacity_context_preserves_source_and_publication",
            "rust:hics-fm-vfs:diagnostics::tests::error_source_chain_preserved",
            "rust:hics-fm-backend-local:copy::tests::capacity_failure_stops_at_first_rejected_offset",
            "rust:hics-fm-backend-local:watch::tests::exhausted_instance_budget_selects_real_polling_and_errno_policy_is_explicit",
            "script:vfs-guidance",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::missing_info_and_symlink_are_distinct",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::listing_refuses_regular_info_directory",
        ),
        "REQ-META-046": (
            "rust:hics-fm-backend-local:permission_edit::tests::protected_mode",
        ),
        "REQ-META-048": (
            "rust:hics-fm-backend-local:permission_edit::tests::protected_mode",
            "script:vfs-guidance",
        ),
        "REQ-META-055": (
            "rust:hics-fm-backend-local:acl_edit::tests::protected_acl",
        ),
        "REQ-META-056": (
            "rust:hics-fm-backend-local:acl_edit::tests::protected_acl",
        ),
        "REQ-META-081": (
            "rust:hics-fm-backend-local:tests::protected::rename_protected_source",
        ),
        "REQ-META-097": (
            "rust:hics-fm-qt:copy_job::tests::recursive_batch_links_keep_both_and_saved_report",
        ),
        "REQ-META-098": (
            "rust:hics-fm-qt:copy_job::tests::hardlink_groups_and_cancellation_do_not_publish_unintended_copies",
        ),
        "REQ-OPS-025": (
            "rust:hics-fm-qt:copy_job::link_batch::tests::explicit_links_share_bytes_preserve_conflicts_and_undo_only_new_names",
        ),
        "REQ-OPS-027": (
            "rust:hics-fm-qt:copy_job::preflight::tests::space_confirmation_precedes_mutations_and_read_only_cannot_be_overridden",
        ),
        "REQ-OPS-100": (
            "gui:CONFLICT_DECISIONS",
            "rust:hics-fm-qt:copy_job::conflicts::tests::comparison_previews_without_mutations_and_preserves_links",
        ),
        "REQ-OPS-101": (
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::hundred_conflicts_preserve_originals_and_undo_mixed_batch",
            "gui:CONFLICT_DECISIONS",
        ),
        "REQ-OPS-102": (
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::pair_override_numbers_past_newcomer_and_skips_directory",
            "gui:CONFLICT_DECISIONS",
        ),
        "REQ-OPS-103": (
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::pair_override_numbers_past_newcomer_and_skips_directory",
        ),
        "REQ-OPS-104": (
            "gui:CONFLICT_DECISIONS",
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::malformed_policy_cannot_enable_keep_both",
        ),
        "REQ-SEL-090": ("script:portal-paste","script:file-transfer","gui:DROP_COPY",
                        "rust:hics-fm-backend-local:portal_copy_uses_only_the_granted_inode"),
        "REQ-SEL-094": ("script:portal-paste","script:file-transfer","script:chooser","gui:DROP_COPY"),
        "REQ-INT-043": ("script:automount-option","script:automount-bus","gui:PREFERENCES",
                        "rust:hics-fm-qt:preferences::tests::auto_mount_is_opt_in_and_survives_restart",
                        "rust:hics-fm-qt:mount_signals::tests::bus_event",
                        "rust:hics-fm-storage:automount::tests::removable_media_only"),
        "REQ-SRC-083": ("script:smart-folder","gui:PLACES","gui:SEARCH","gui:VIEWS",
                        "rust:hics-fm-search:backend::tests::sidebar_search_follows_visible_definition_only",
                        "rust:hics-fm-qt:places::tests::saved_places_are_lazy_and_isolated"),
        "REQ-API-022": ("script:portal-provider","script:portal-install","script:provider-contract","gui:PICKER"),
        "REQ-INT-191": ("script:portal-provider","gui:PICKER","script:portal-frontend","script:flatpak","script:chooser","gui:PROPERTIES"),
        "REQ-OPS-145": ("script:group-selection","gui:MOVE","gui:MKDIR","gui:PALETTE",
                        "rust:hics-fm-ops:folder_with_selection_undo_and_conflicts",
                        "rust:hics-fm-ops:folder_with_selection_rollback_and_cancellation",
                        "rust:hics-fm-ops:folder_with_selection_preserves_foreign_file_during_rollback"),
        "REQ-SRC-102": ("script:pin-favorite","gui:PLACES","gui:ARCHIVE_FOLDER","gui:STORAGE",
                        "rust:hics-fm-qt:places::tests::favorite_routes_preserve_archive_and_remote_bytes"),
        "REQ-INT-125": ("script:capture-policy",),
        "REQ-ARC-041": ("script:qml-exports",),
        "REQ-TEST-027": ("script:core-examples",),
        "REQ-INT-123": ("script:tab-transfer","gui:TAB_DRAG","gui:TAB_COMMANDS"),
        "REQ-OPS-146": ("script:template-create","script:template-swap","script:template-conflict","gui:MKDIR","gui:PALETTE",
                        "rust:hics-fm-qt:model::templates::tests::template_catalog_filters_and_freezes_both_identities",
                        "rust:hics-fm-qt:model::templates::tests::template_root_obeys_xdg_without_shell_or_home_fallback"),
        "REQ-SRC-902": ("script:places-source","gui:PLACES","gui:DROP_PLACE"),
        "REQ-INT-005": ("script:portal-trash","script:flatpak","script:drop-routing","gui:TRASH"),
        "REQ-INT-001": ("script:chooser","script:flatpak","gui:PROPERTIES"),
        "REQ-INT-192": ("script:file-transfer","script:chooser","script:portal-paste","gui:PROPERTIES"),
        "REQ-INT-004": ("script:chooser","script:open-portal","gui:PALETTE",
                        "rust:hics-fm-backend-local:external_grant_is_read_only_and_pinned"),
        "REQ-UX-027": ("script:native-install","gui:VIEWS"),
        "REQ-NAV-108": ("gui:FILE_MANAGER","gui:STORAGE","rust:hics-fm-qt:file_manager::tests::bounded_dispatch"),
        "REQ-TEST-112": ("script:privacy","gui:STORAGE"),
        "REQ-TEST-171": ("script:privacy","rust:hics-fm-app:crash::tests::panic_is_recorded_without_payload","rust:hics-fm-app:crash::tests::report_never_follows_a_link_or_displays_extra_fields"),
        "REQ-I18N-044": ("script:direction","gui:VIEWS","gui:COPY"),
        "REQ-I18N-045": ("script:direction","gui:VIEWS","gui:COPY"),
        "REQ-TEST-173": ("script:privacy","script:crash-viewer","gui:CRASH_REPORTS"),
        "REQ-TEST-172": ("script:privacy","gui:VIEWS"),
        "REQ-KBD-031": ("script:arrow-repeat","gui:VIEWS","gui:COLUMNS","gui:TREE","gui:GALLERY"),
        "REQ-SEL-917": ("script:preview-clipboard","gui:QUICKVIEW","gui:QUICKVIEW_NARROW"),
        "REQ-SEL-941": ("script:case-rename","rust:hics-fm-qt:operations::tests::spelling_change_never_replaces_a_second_link","gui:RENAME"),
        "REQ-SEL-989": ("script:interaction-map","script:interaction-lifecycle","gui:PROPERTIES","gui:TRASH"),
        "REQ-SEL-990": ("script:interaction-map","script:interaction-lifecycle","gui:RENAME"),
        "REQ-SEL-991": ("script:interaction-map","gui:PALETTE"),
        "REQ-SEL-972": (
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::hundred_conflicts_preserve_originals_and_undo_mixed_batch",
            "gui:CONFLICT_DECISIONS",
        ),
        "REQ-OPS-135": (
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::hundred_conflicts_preserve_originals_and_undo_mixed_batch",
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::pair_override_numbers_past_newcomer_and_skips_directory",
            "rust:hics-fm-qt:copy_job::conflicts::tests::decisions::malformed_policy_cannot_enable_keep_both",
            "gui:CONFLICT_DECISIONS",
            "rust:hics-fm-qt:copy_job::tests::keep_both_preserves_raw_names_and_occupied_symlink_and_directory",
            "rust:hics-fm-qt:copy_job::link_batch::tests::explicit_links_share_bytes_preserve_conflicts_and_undo_only_new_names",
        ),
        "REQ-SEL-904": ("rust:hics-fm-core:clipboard::tests::priorities_dedup_comments_localhost_and_effects_are_coherent",),
        "REQ-SEL-908": ("script:fixed-paste",),
        "REQ-SEL-909": ("script:fixed-paste","gui:PASTE_CONFLICT"),
        "REQ-SEL-973": ("script:fixed-paste","gui:PASTE_CONFLICT"),
        "REQ-SEL-907": (
            "script:fixed-paste",
            "rust:hics-fm-qt:copy_job::link_batch::tests::paste_links_uses_literal_bytes_preserves_existing_and_undoes_only_created",
        ),
        "REQ-META-099": (
            "rust:hics-fm-qt:copy_job::link_batch::tests::explicit_links_share_bytes_preserve_conflicts_and_undo_only_new_names",
            "rust:hics-fm-qt:copy_job::link_batch::tests::explicit_links_reject_mixed_selection_and_replaced_source_before_publication",
            "gui:HARDLINK",
            "gui:LINK_DIRECTORY",
            "gui:LINK_VOLUME",
            "rust:hics-fm-backend-local:hardlink::tests::protected_link",
            "rust:hics-fm-backend-local:hardlink::tests::rejects_directory_before_link",
            "rust:hics-fm-backend-local:hardlink::tests::rejects_other_volume_before_link",
        ),
        "REQ-OPS-064": (
            "rust:hics-fm-backend-local:trash::tests::info_bounds::protected_trash_pair",
        ),
        "REQ-META-128": (
            "rust:hics-fm-backend-local:permission_edit::tests::protected_mode",
            "rust:hics-fm-backend-local:acl_edit::tests::protected_acl",
            "rust:hics-fm-backend-local:tests::protected::rename_protected_source",
            "rust:hics-fm-backend-local:hardlink::tests::protected_link",
            "rust:hics-fm-backend-local:tests::protected::trash_protected_source",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::protected_trash_pair",
            "rust:hics-fm-backend-local:directory_metadata::tests::protected_directory_target",
            "script:vfs-guidance",
        ),
        "REQ-OPS-060": (
            "rust:hics-fm-backend-local:tests::protected::trash_protected_source",
            "rust:hics-fm-backend-local:checked_trash_acceptance_in_private_process",
            "rust:hics-fm-backend-local:end_to_end_trash_is_private_and_inside_files",
        ),
        "REQ-OPS-061": (
            "rust:hics-fm-backend-local:trash::tests::info_bounds::missing_info_directory_reports_survivor",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::record_identity_follows_open_file",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::linked_record_survives_cleanup",
        ),
        "REQ-OPS-065": (
            "script:restore-notice","gui:TRASH",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::protected_trash_pair",
            "rust:hics-fm-backend-local:restore_removes_only_its_own_trashinfo_after_a_swap",
            "rust:hics-fm-backend-local:private_home_relative_entry_lists_rereads_and_restores",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::changed_record_blocks_mutations",
        ),
        "REQ-VFS-039": (
            "rust:hics-fm-backend-local:volume::tests::scratch_stays_in_pinned_directory",
        ),
        "REQ-OBS-291": ("script:cli-history",),
        "REQ-TEST-040": ("script:operation-inventory",),
        "REQ-API-061": ("script:host-docs","script:release-contracts"),
        "REQ-API-041": ("gui:FILE_MANAGER","gui:FILE_MANAGER_NARROW",
                        "rust:hics-fm-qt:file_manager::tests::bounded_dispatch",
                        "rust:hics-fm-storage:tests::show_items_dispatches_parent_to_gvfs_mount_boundary",
                        "rust:hics-fm-storage:tests::remote_admission_host_accepts_bracketed_device_uris",
                        "rust:hics-fm-storage:tests::cloud_routes_only_to_gvfs"),
        "REQ-API-125": ("gui:FILE_MANAGER","script:cli-history"),
        "REQ-UX-009": ("script:ux009-network",),
        "REQ-SEC-140": ("script:ux009-network", "script:sec-140", "script:privacy"),
        "REQ-OPS-120": ("script:progress","script:desktop-progress","gui:COPY"),
        "REQ-OPS-133": ("script:progress","script:desktop-progress","gui:COPY"),
        "REQ-META-024": ("script:file-inspection",),
        "REQ-META-093": ("script:file-inspection",),
        "REQ-THM-068": ("script:preview-textures", "gui:GALLERY"),
        "REQ-UI-053": ("script:preview-textures", "gui:GALLERY", "gui:QUICKVIEW"),
        "REQ-ENG-085": ("script:preview-textures", "script:thumbnail-grid", "gui:VIEWS"),
        "REQ-THM-096": ("script:media-preview", "script:preview-raster",
                        "rust:hics-fm-qt:preview::tests::cyclic_symlink_records_fail_file"),
        "REQ-UI-014": ("script:listing-delivery","script:model-contracts","gui:VIEWS"),
        "REQ-UI-043": ("script:listing-delivery","script:model-contracts","gui:VIEWS"),
        "REQ-THM-029": ("script:thumbnail-notifications","script:thumbnail-grid","gui:VIEWS"),
        "REQ-THM-095": ("script:thumbnail-grid",),
        "REQ-ENG-114": ("script:view-budgets",),
        "REQ-ENG-116": ("script:view-budgets","script:view-perf"),
        "REQ-TEST-184": ("script:copy-perf", "script:grouped-copy"),
        "REQ-PERF-011": ("script:grouped-copy", "script:slow-copy"),
        "REQ-PERF-202": ("script:grouped-copy", "script:slow-copy", "script:long-pause", "script:long-cancel"),
        "REQ-INT-100": ("script:suspend", "script:resume", "gui:COPY",
                        "rust:hics-fm-qt:preview::schedule::tests::sleep_blocks_admission_without_losing_waiters"),
        "REQ-ASY-040": (
            "rust:hics-fm-vfs:delayed_stream_gets_its_full_first_batch_budget",
            "rust:hics-fm-vfs:queued_batch_cannot_escape_an_expired_total_deadline",
            "rust:hics-fm-vfs:paused_copy_times_out_and_releases_acknowledgement",
        ),
        "REQ-ASY-041": (
            "rust:hics-fm-vfs:queued_edits_observe_dispatch_time_and_skip_cancelled_children",
        ),
        "REQ-ASY-042": (
            *CANCELLATION,
            "rust:hics-fm-vfs:cancellation_wins_over_simultaneous_resume_and_timeout",
            "rust:hics-fm-vfs:dropping_a_receive_during_worker_join_preserves_ownership",
            "rust:hics-fm-vfs:cancelled_listing_never_publishes_buffered_rows",
            "rust:hics-fm-vfs:queued_blocking_request_cannot_mutate_after_parent_cancellation",
        ),
        "REQ-TEST-060": (
            "rust:hics-fm-vfs:early_channel_close_cannot_bypass_first_batch_timeout",
            "rust:hics-fm-vfs:delayed_stream_gets_its_full_first_batch_budget",
            "rust:hics-fm-vfs:paused_copy_times_out_and_releases_acknowledgement",
        ),
        "REQ-TEST-061": (
            *CANCELLATION,
            "rust:hics-fm-ops:paused_copy_allows_unrelated_work_and_cancels_within_one_second",
            "rust:hics-fm-backend-local:move_entry::tests::cancelled_cross_device_copy_preserves_source_and_publishes_nothing",
            "rust:hics-fm-backend-local:invalid_cancelled_expired_and_missing_sources_do_not_mutate",
            "rust:hics-fm-ops:replacement_directory_cancellation_and_journal_capacity_prevent_unlink",
            "rust:hics-fm-backend-local:cancellation_releases_a_backpressured_producer",
            "rust:hics-fm-backend-archive:cancellation_at_first_last_compressible_and_finish_never_publishes",
        ),
        "REQ-TEST-062": (
            *CANCELLATION,
            "rust:hics-fm-ops:paused_copy_allows_unrelated_work_and_cancels_within_one_second",
            "rust:hics-fm-backend-local:move_entry::tests::cancelled_cross_device_copy_preserves_source_and_publishes_nothing",
            "rust:hics-fm-backend-local:invalid_cancelled_expired_and_missing_sources_do_not_mutate",
            "rust:hics-fm-ops:replacement_directory_cancellation_and_journal_capacity_prevent_unlink",
            "rust:hics-fm-backend-local:cancellation_releases_a_backpressured_producer",
            "rust:hics-fm-backend-archive:cancellation_at_first_last_compressible_and_finish_never_publishes",
        ),
        "REQ-TEST-064": (
            "rust:hics-fm-vfs:repeated_ten_thousand_task_cancellation_has_stable_resident_memory",
        ),
        "REQ-TEST-066": (
            "rust:hics-fm-app:shutdown::tests::paused_runtime_limits_blocked_worker_shutdown_to_remaining_budget",
        ),
        "REQ-ENG-109": (
            "rust:hics-fm-vfs:queued_edits_observe_dispatch_time_and_skip_cancelled_children",
        ),
        "REQ-ARC-006": (
            "rust:hics-fm-vfs:spawner::tests::drain_services_waits_for_tracked_jobs_and_closes_admission",
            "rust:hics-fm-vfs:failed_producer_after_partial_batch_never_looks_like_clean_eof",
            "rust:hics-fm-vfs:early_channel_close_cannot_bypass_first_batch_timeout",
            "rust:hics-fm-vfs:terminal_backend_error_stops_producer_even_when_stream_is_retained",
            "rust:hics-fm-vfs:dropping_a_receive_during_worker_join_preserves_ownership",
            "rust:hics-fm-app:shutdown::tests::paused_runtime_limits_blocked_worker_shutdown_to_remaining_budget",
        ),
        "REQ-SRC-067": ("script:tag-rename","script:cli-history"),
        "REQ-SRC-101": ("gui:PLACES", "gui:FOCUS", "script:places-xdg", "script:places-pointer", "script:places-narrow"),
        "REQ-INT-080": ("script:desktop-progress","gui:COPY"),
        "REQ-INT-082": ("script:desktop-progress","gui:COPY"),
        "REQ-INT-083": ("script:desktop-progress","gui:COPY"),
        "REQ-SEC-001": ("script:archive-boundary", "rust:hics-fm-backend-archive:index::wire::tests::rejects_forged_zip_index", "script:archive-legacy", "rust:hics-fm-backend-archive:tar_index::tests::rejects_forged_tar_index", "rust:hics-fm-backend-archive:recovery::tests::rejects_forged_salvage_offsets", "rust:hics-fm-backend-archive:archive_worker::member_tests::deflate_worker_limits_reads_to_the_requested_member"),
        "REQ-SEC-047": ("script:archive-boundary","script:archive-decode","script:archive-large","script:cab"),
        "REQ-SEC-046": ("script:archive-legacy",),
        "REQ-ARCV-055": ("script:archive-extract","script:extraction-notice","gui:VIEWS"),
        "REQ-ARCV-056": ("script:archive-extract","script:extraction-notice","gui:VIEWS"),
        "REQ-META-041": ("script:volume-access","script:volume-table","script:cache-walk",
            "rust:hics-fm-qt:mount_signals::tests::kernel_retries_while_bus_is_pending",
            "rust:hics-fm-qt:mount_signals::tests::repeated_kernel_failures_cap_backoff",
            "rust:hics-fm-backend-local:volume::tests::remount_and_expiry_prevent_stale_probe_hits"),
        "REQ-VFS-107": ("script:mount-probe-app","gui:STORAGE"),
        "REQ-KBD-001": ("script:keyboard-controls","script:keyboard-terminal","script:address-web","script:address-reject","gui:FILTER","gui:KEYS","gui:PALETTE"),
        "REQ-THM-066": ("script:atlas-scene","script:atlas-window","script:atlas-grid",
            "rust:hics-fm-qt:preview::thumbnail_jobs::tests::row_revision_separates_inflight_decodes"),
        "REQ-UX-003": ("script:listing-cancel","script:trash-cancel","gui:TRASH",
            "rust:hics-fm-qt:trash_model::tests::purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup"),
        "REQ-VFS-105": ("script:gvfs-deadline","gui:STORAGE",
            "rust:hics-fm-qt:storage::gvfs::tests::stalled_mount_lookup_times_out_even_outside_dbus",
            "rust:hics-fm-backend-gvfs:tracker::tests::stalled_registration_obeys_deadline_and_cancellation"),
        "REQ-VFS-102": (
            "script:paste-focus","script:drag-views","script:drop-routing",
            "rust:hics-fm-qt:storage::gvfs::tests::four_backend_capabilities",
            "rust:hics-fm-qt:model::navigation::tests::volume_access_follows_declared_provider_operations",
            "rust:hics-fm-qt:model::navigation::tests::reload_keeps_confirmed_read_only_without_leaking_to_another_folder",
            "rust:hics-fm-qt:model::navigation::tests::late_volume_reply_cannot_reenable_mutations",
            "gui:ARCHIVE_FOLDER","gui:SEARCH","gui:STORAGE","gui:MKDIR","gui:MOVE","gui:RENAME",
            "gui:BATCH","gui:TRASH","gui:PASTE_CONFLICT","gui:PALETTE","gui:COLUMNS"),
        "REQ-META-049": (
            "script:ownership-kvm-file",
            "rust:hics-fm-backend-local:copy::tests::owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order",
        ),
        "REQ-META-127": (
            "script:nfs-squash", "gui:REPORT", "gui:ACL",
            "rust:hics-fm-backend-local:acl_edit::tests::acl_write_refusal_preserves_server_and_errno",
            "rust:hics-fm-backend-local:copy_metadata::tests::nfs_metadata_classifies_only_denied_writes",
            "rust:hics-fm-meta:file::tests::nfs_metadata_annotation_denial_is_descriptor_specific",
            "rust:hics-fm-ops:copy_policy::tests::nfs_denial_survives_journal_roundtrip",
            "rust:hics-fm-qt:properties::tests::acl_error_causes_keep_their_distinct_localized_messages",
            "rust:hics-fm-qt:copy_job::batch::tests::nfs_metadata_strict_report_roundtrip",
        ),
        "REQ-A11Y-042": ("script:a11y-orca","script:keyboard-speech","script:accessible-rows","script:keyboard",
                         "gui:KEYS","gui:PASTE_CONFLICT","gui:TRASH","gui:BATCH"),
        "REQ-UX-026": ("script:supply","script:license-install"),
        "REQ-RISK-004": ("script:risk-decisions",),
        "REQ-TEST-073": ("script:keyboard-terminal","script:keyboard-routes", "script:keyboard-extended"),
        "REQ-KBD-131": ("script:keyboard-controls","script:keyboard-jpeg","script:keyboard-dav","script:keyboard-archive-write",
                        "script:keyboard-terminal","script:keyboard-workflows","script:keyboard-functional","script:portal-keyboard","script:keyboard-extended","script:keyboard-routes","script:command-palette","script:keyboard",
                        "gui:PALETTE","gui:DISPLAY_LIGHT","gui:DISPLAY_DARK","gui:COLUMNS","gui:TREE","gui:GALLERY","gui:SEARCH"),
        "REQ-KBD-092": ("script:keyboard-routes","script:command-palette","script:keyboard",
                        "gui:PALETTE","gui:KEYS","gui:VIEWS","gui:FILTER","gui:BATCH",
                        "rust:hics-fm-qt:view_store::tests::legacy_tab_profile_round_trip_preserves_duplicate_slots"),
        "REQ-KBD-133": ("script:shortcut-remap","script:shortcut-matrix","script:command-palette","script:keyboard",
                        "gui:PALETTE","gui:KEYS","gui:VIEWS","rust:hics-fm-qt:preferences::keyboard::tests::profile_roundtrip"),
        "REQ-SEC-007": ("script:media-preview","script:preview-raster","script:thumbnail-isolation",
            "gui:QUICKVIEW","gui:GALLERY",
            "rust:hics-fm-qt:preview::transport::tests::sealed_png_round_trip_and_size_gate",
            "rust:hics-fm-qt:preview::transport::tests::rejects_broken_png_envelopes",
            "rust:hics-fm-qt:preview::thumbnail_runtime::tests::normal_reply_requires_complete_png_before_cache_write",
            "rust:hics-fm-qt:preview::tests::png_dimensions_are_checked_before_qml_receives_the_data"),
        "REQ-OPS-941": ("script:startup-orphans","script:archive-interrupt",
            "rust:hics-fm-ops:startup_orphans_respect_age_lock_and_preserve_payload",
            "rust:hics-fm-ops:startup_orphans_reject_substitutions_and_published_stages"),
        "REQ-API-121": ("script:table-view","gui:VIEWS","gui:PALETTE",
            "rust:hics-fm-qt:model::view_provider::tests::loads_bounded_table_from_profile",
            "rust:hics-fm-qt:model::view_provider::tests::rejects_incompatible_table_or_code"),
        "REQ-ARCV-017": ("script:archive-aes","script:archive-legacy","script:archive-create","gui:VIEWS","gui:PALETTE",
            "rust:hics-fm-backend-archive:edit::aes::tests::encrypted_zip_round_trip_and_collision",
            "rust:hics-fm-backend-archive:edit::aes::tests::encrypted_zip_refusal_leaves_no_parts",
            "rust:hics-fm-backend-archive:aes_external_7z_rejects_bad_final_tag_before_publication",
            "rust:hics-fm-backend-archive:aes_ae1_ae2_verify_all_strengths_crc_and_empty_tag"),
        "REQ-ARCV-052": ("script:archive-create","script:tar-notice","script:archive-edit","gui:VIEWS"),
        "REQ-OPS-041": ("script:review-notice","gui:RECOVERY"),
        "REQ-INT-081": ("script:review-notice","script:tar-notice","script:extraction-notice","script:restore-notice","script:desktop-progress","script:completion", "gui:BATCH", "gui:MOVE", "gui:COPY"),
        "REQ-OPS-082": ("rust:hics-fm-qt:copy_job::link_batch::tests::explicit_links_share_bytes_preserve_conflicts_and_undo_only_new_names", "script:copy-barriers", "script:completion", "script:long-pause", "script:slow-copy"),
        "REQ-OPS-134": ("script:long-pause","script:long-cancel"),
        "REQ-OPS-147": ("script:interprogram",),
        "REQ-META-101": ("script:interprogram",),
        "REQ-UX-023": ("script:wayland",),
    }.get(key,()))
    if key in {"REQ-VFS-105", "REQ-VFS-107"}:
        names.update(("script:mounted-read", "script:mounted-mkdir", "script:mounted-cancel", "script:nfs-squash",
                      "script:trash-cancel", "gui:TRASH",
                      "rust:hics-fm-qt:trash_model::tests::confirmed_snapshot_rejects_replaced_pairs",
                      "rust:hics-fm-backend-local:mounted_read::deposit::tests::deposit_requires_permission_and_complete_anchors",
                      "rust:hics-fm-backend-local:mounted_read::recycled_view::tests::rejects_incomplete_and_trailing_panel_records",
                      "rust:hics-fm-backend-local:mounted_read::mkdir::tests::rejects_inconsistent_and_truncated_commit_receipts",
                      "rust:hics-fm-backend-local:mounted_read::entries::tests::mixed_batch_keeps_raw_names_missing_slots_and_links",
                      "rust:hics-fm-backend-local:mounted_read::entries::tests::rejects_truncated_reordered_or_trailing_rows",
                      "rust:hics-fm-backend-local:handle::tests::stalled_read_times_out_before_worker_returns",
                      "rust:hics-fm-backend-local:handle::tests::earlier_deadline_and_cancellation_survive_read_limit",
                      "rust:hics-fm-backend-local:mounted_read::tests::cancellation_reaps_stalled_reader_before_reuse"))
    if key == "REQ-TEST-114":
        names.update(security_inventory())
        names.add("script:security-tests")
    cases={n[4:] for n in names if n.startswith("gui:")}
    if key in {"REQ-META-064","REQ-META-065","REQ-META-067","REQ-META-068",
               "REQ-META-070","REQ-META-071","REQ-META-072"}:
        names.update(("script:metadata-patches","script:own-metadata","script:annotation-editor"))
        cases.add("PROPERTIES")
    if key in {"REQ-META-142","REQ-META-242","REQ-VIEW-111"}:
        names.add("script:property-columns")
        cases.add("VIEWS")
    if key in {"REQ-ENG-140", "REQ-ENG-141", "REQ-ENG-183", "REQ-ENG-184", "REQ-ENG-185",
               "REQ-ENG-192", "REQ-ENG-193", "REQ-ENG-194", "REQ-ENG-195", "REQ-TEST-160"}:
        names.add("script:task-gate")
    if key in {"REQ-ENG-001","REQ-ENG-002","REQ-ENG-055","REQ-ENG-158",
               "REQ-PLAN-006","REQ-TEST-023","REQ-TEST-125"}:
        names.add("script:release-contracts")
    if key in {"REQ-ENG-045","REQ-ENG-096","REQ-ENG-076","REQ-ENG-080","REQ-ENG-082",
               "REQ-UX-021","REQ-KBD-071","REQ-I18N-009","REQ-TEST-075"}:
        names.add("script:presentation")
    if key in {"REQ-ENG-094","REQ-ENG-095","REQ-ENG-101","REQ-ENG-182",
               "REQ-TEST-123","REQ-TEST-181","REQ-TEST-182"}:
        names.add("script:quality-routes")
    if key in {"REQ-TEST-067","REQ-TEST-071","REQ-TEST-077"}:
        names.add("script:model-contracts")
    if key in {"REQ-ASY-001","REQ-ASY-040","REQ-TEST-060","REQ-ENG-104","REQ-ENG-066",
               "REQ-ARC-005","REQ-ENG-067"}:
        names.add("script:runtime-contracts")
    if key in {"REQ-ARC-004","REQ-TEST-020"}:
        names.add("script:core-isolation")
    if key in {"REQ-TEST-063","REQ-ASY-044","REQ-TEST-103","REQ-TEST-110","REQ-TEST-111","REQ-TEST-114"}:
        names.add("script:isolated-contracts")
    if key in {"REQ-TEST-134","REQ-ENG-009"}:
        names.add("script:artifact-privacy")
    if key in {"REQ-TEST-100","REQ-TEST-101"}:
        names.add("script:uri-replay")
    if key in {"REQ-SEC-104","REQ-API-030","REQ-INT-167","REQ-API-005"}:
        names.update(("script:actions","script:action-permissions"))
        cases.add("EXTENSIONS")
    if key == "REQ-PERF-006":
        names.add("script:chapter-profiles")
    if key in {"REQ-PERF-001","REQ-PERF-010"}:
        names.update(("script:chapter-ci","script:ci-reports"))
    if key == "REQ-TEST-090":
        names.add("script:chapter-routes")
    if key in {"REQ-PERF-001","REQ-PERF-010","REQ-TEST-090","REQ-PLAN-003"}:
        names.add("script:view-actions")
    if key in {"REQ-ENG-025","REQ-ENG-026","REQ-ENG-027","REQ-ENG-029","REQ-ENG-046","REQ-ENG-047","REQ-ENG-048",
               "REQ-ENG-050","REQ-ENG-051","REQ-ENG-060","REQ-ENG-061","REQ-ENG-099","REQ-ENG-100"}:
        names.add("script:rust-contracts")
    if key == "REQ-ENG-025":
        names.add("script:clone-cost")
    if key in {"REQ-ENG-032", "REQ-ENG-046"}:
        names.add("script:must-use")
    if key in {"REQ-ENG-113","REQ-ENG-115"}:
        names.add("script:directory-bench")
    if key in {"REQ-UI-071","REQ-UI-072"}:
        names.add("script:icon-layer")
    if key in {"REQ-ENG-079","REQ-UI-060","REQ-INT-160"}:
        names.update(("script:display-contracts","script:presentation"))
    if key=="REQ-KBD-094":
        cases.update(("FOCUS","MODALFOCUS","PICKER","SPLIT"))
    if key in {"REQ-ENG-081","REQ-ENG-083","REQ-ENG-084","REQ-ENG-090","REQ-TEST-072",
               "REQ-UI-051","REQ-UI-070","REQ-UI-071","REQ-UI-072","REQ-UI-073"}:
        names.add("script:display-contracts")
    if key in {"REQ-ENG-088","REQ-ENG-089"}:
        names.add("script:delegate-reuse")
    if key=="REQ-TEST-124":
        names.update(("script:sway-views","script:wayland"))
    if key == "REQ-PERF-012":
        names.update(("script:metadata-window","script:listing-delivery","script:projection",
                      "rust:hics-fm-backend-local:metadata_deferral_is_only_for_explicit_provisional_views"))
    if key == "REQ-VFS-093":
        names.add("rust:hics-fm-backend-local:vfs_histograms_cover_real_streams_and_terminal_edges")
    if key == "REQ-TEST-122":
        names.add("script:direction")
        cases.update(("COPY","VIEWS"))
    if key in {"REQ-VFS-032", "REQ-VFS-033", "REQ-SEC-020", "REQ-SEC-021", "REQ-SEC-001"}:
        names.update((
            "rust:hics-fm-backend-archive:namespace::tests::decoder_pin_survives_replacement_without_sharing_access",
            "rust:hics-fm-backend-archive:namespace::tests::archive_entry_and_publication_are_confined",
        ))
    if key == "REQ-SEC-001":
        names.update((
            "script:font-preview", "script:document-child", "script:media-preview",
            "rust:hics-fm-qt:preview::inspector::tests::gps_policy",
            "rust:hics-fm-qt:preview::inspector::tests::metadata_reader_stops_at_the_byte_limit_even_on_short_reads",
            "script:preview-raster", "script:thumbnail-isolation", "script:archive-decode",
            "rust:hics-fm-qt:preview::mime::tests::rejects_unconfined_and_malformed_mime",
            "rust:hics-fm-qt:preview::mime::tests::sealed_prefix_uses_mime_worker_even_for_media_like_basename",
            "rust:hics-fm-qt:row::tests::mime_worker::actual_collection_sniffs_extensionless_content_only_on_worker",
            "rust:hics-fm-qt:preview::thumbnail_runtime::tests::source_mime_detects_bounded_text_and_svg",
            "rust:hics-fm-qt:preview::thumbnail_runtime::tests::real_helper_rejects_active_content_archives_and_oversized_headers",
        ))
        names.update((
            "script:archive-edit",
            "rust:hics-fm-backend-archive:legacy_zip_preflight_checks_all_members_before_publication",
            "rust:hics-fm-backend-archive:protected::tests::encrypted_ranges_require_exact_sizes_and_crc",
            "rust:hics-fm-backend-archive:archive_worker::member_tests::bounded_credential_channel",
            "rust:hics-fm-backend-archive:edit::compact::tests::rewrite_preserves_payload_and_rejects_mismatched_names",
            "rust:hics-fm-backend-archive:edit::compact::tests::zip64_fields_and_end_record",
        ))
    if key == "REQ-TEST-080":
        names.add("rust:hics-fm-ops:trash_selection_undo_resumes_only_explicit_members")
        names.update(("script:virtual-rows",
                      "rust:hics-fm-qt:view_store::tests::split_width_round_trips_and_rejects_bad_percentages"))
        names.update(("rust:hics-fm-ops:undo_creation_rechecks_content_parent_and_identity_after_restart",
                      "rust:hics-fm-ops:create_file_undo_removes_only_the_created_object"))
        cases.update(("SEARCH","BATCH"))
    if key == "REQ-PERF-177":
        names.update(("script:tab-reuse","script:live-window"))
        names.add("rust:hics-fm-core:selection_context::tests::idle_listing_can_skip_receipts_but_cursors_and_previews_cannot")
    if key in {"REQ-PERF-176", "REQ-PERF-177", "REQ-UX-001"}:
        names.add("script:view-perf")
        names.add("rust:hics-fm-qt:model::listing_pace::repeated_deadlines_do_not_burst_after_stalls")
        names.add("rust:hics-fm-qt:model::listing::projection_preserves_offsets_across_hidden_and_folded_rows")
        names.add("rust:hics-fm-qt:row::tests::mime_worker::compact_index_preserves_encoded_paths_and_distinct_observations")
        names.add("rust:hics-fm-backend-archive:mount_runtime::tests::concurrent_sweep_defers_and_next_scan_reaps_only_abandoned_marker")
    if key in {"REQ-VFS-032", "REQ-VFS-033", "REQ-SEC-020", "REQ-SEC-021"}:
        names.update((
            "script:descriptor-trace",
            "rust:hics-fm-backend-local:namespace::tests::root_entry_preserves_raw_absolute_chains_and_creation_flags",
            "rust:hics-fm-backend-local:watch::tests::budget_uses_one_pinned_directory_and_rejects_redirects",
            "rust:hics-fm-backend-local:hardlink::tests::rechecks_target_parent_and_refuses_dangling_link",
            "rust:hics-fm-backend-local:hardlink::tests::pinned_inode_is_linked_when_source_path_is_replaced_after_final_check",
            "rust:hics-fm-backend-local:trash::tests::info_bounds::receipt_rechecks_contents_and_refuses_redirected_info",
            "rust:hics-fm-backend-local:thumbnail_io::tests::invalid_cache_suffix_cannot_create_a_prefix",
            "rust:hics-fm-backend-local:namespace::observation::tests::rooted_ascent_clamps_links_and_rejects_replaced_leaf",
            "rust:hics-fm-backend-local:namespace::tests::root_entry_rejects_redirected_magic_and_deep_links",
            "rust:hics-fm-backend-local:mime::source::mime_probe_refuses_substitution_and_retains_parent",
            "rust:hics-fm-backend-local:mime::source::mime_cache_bounds_and_redirects",
            "rust:hics-fm-qt:bookmarks::edit_keeps_directory_and_refuses_a_replaced_lock",
            "rust:hics-fm-qt:places::section_state_is_bounded_and_never_redirects",
            "rust:hics-fm-qt:view_store::pinned::linked_inputs_reanchor_and_refuse_magic_targets",
            "rust:hics-fm-backend-local:trash::publish::claim_probes_and_rollback_stay_with_the_original_pair",
            "rust:hics-fm-backend-local:trash::publish::nested_trash_detection_propagates_unresolvable_info",
            "rust:hics-fm-qt:preferences::persistence::config_and_backup_follow_pinned_parent",
            "rust:hics-fm-qt:preferences::persistence::config_edit_rejects_replaced_file_and_magic_link",
            "rust:hics-fm-qt:view_store::pinned::tests::edit_stays_with_parent_and_rejects_replaced_leaf",
            "rust:hics-fm-backend-local:trash::location::tests::shared_trash_creation_stays_on_authorized_parent",
            "rust:hics-fm-backend-local:trash_mount_facts_follow_normal_links_but_refuse_magic_parents",
            "rust:hics-fm-backend-local:copy::source_check::tests::copy_size_probe_rejects_magic_parent_and_keeps_link_leaf",
            "script:archive-boundary",
            "rust:hics-fm-backend-archive:stream_rejects_redirected_ancestor_even_when_it_still_names_the_pinned_inode",
            "rust:hics-fm-backend-archive:archive_worker::member_tests::member_pipe_accepts_only_read_only_owned_input",
            "rust:hics-fm-storage:native::transfer::positioned::tests::concurrent_puts_ignore_shared_cursor_and_replacement",
            "rust:hics-fm-storage:native::transfer::positioned::tests::bounded_put_rejects_short_source",
            "rust:hics-fm-storage:native::auth::hosts::tests::pinned_lookup_matches_openssh_hashes_aliases_and_multiple_keys",
            "rust:hics-fm-storage:native::auth::hosts::tests::unreadable_or_invalid_trust_records_never_offer_first_use",
            "rust:hics-fm-search:durable::tests::quota_recovery_and_purge_stay_with_owner_after_cache_swap",
            "rust:hics-fm-backend-archive:drag::tests::drag_drop_stays_with_renamed_parent_and_refuses_substituted_offer",
            "rust:hics-fm-backend-archive:drag::tests::retained_drag_expires_without_following_external_links",
            "rust:hics-fm-ops:journal::retention::tests::rotation_keeps_directory_and_rejects_replaced_leaf",
            "rust:hics-fm-ops:retention_expires_completed_history_but_rejects_replaced_file",
            "rust:hics-fm-storage:places::tests::place_writes_and_removal_stay_with_locked_directories",
            "rust:hics-fm-storage:native::transfer::snapshot::snapshot_tests::dav_body_is_anonymous_before_first_write_after_cache_swap",
            "rust:hics-fm-search:durable::directory::catalog_writes_and_mappings_survive_slot_replacement",
            "rust:hics-fm-backend-local:watch::tests::registration_observes_pinned_directory_after_name_replacement",
            "rust:hics-fm-search:recent::tests::recent_reveal_checks_pinned_target_but_reports_symlink_identity",
            "rust:hics-fm-search:recent::record::tests::history_merge_survives_directory_swap_without_touching_replacement",
            "rust:hics-fm-search:recovery::tests::replay_acknowledgement_stays_with_original_generation",
            "rust:hics-fm-search:durable::slot::tests::catalog_retirement_refuses_alias_and_stays_with_locked_parent",
            "rust:hics-fm-storage:native::auth::hosts::tests::host_file_swaps_and_concurrent_creation_never_receive_an_append",
            "rust:hics-fm-storage:native::bridge::tests::lease::pinned_cleanup_ignores_replaced_runtime_and_mount",
            "rust:hics-fm-storage:native::auth::hosts::tests::host_file_rejects_redirected_ancestors_oversize_and_invalid_reads",
            "rust:hics-fm-storage:native::auth::hosts::tests::host_priority_read_only_fallback_and_persistent_nonstandard_port",
            "rust:hics-fm-storage:native::bridge::tests::lease::sweep_refuses_redirects_and_preserves_creation_collisions",
            "rust:hics-fm-backend-local:watch::tests::root_watch_distinguishes_user_alias_from_kernel_magic_link",
            "rust:hics-fm-backend-archive:mount_runtime::tests::release_refuses_a_replaced_or_linked_marker",
            "rust:hics-fm-backend-archive:mount_runtime::tests::release_removes_only_empty_mount_and_matching_marker",
        ))
        names.update((
            "rust:hics-fm-backend-local:namespace::tests::proc_directory_belongs_to_the_worker_and_rejects_stale_ownership",
            "rust:hics-fm-backend-local:namespace::tests::redirected_navigation_follows_raw_chains_and_refuses_magic_or_stale_parents",
            "rust:hics-fm-backend-local:namespace::tests::reopen_rejects_same_inode_with_mismatched_mount",
            "rust:hics-fm-backend-local:volume::tests::volume_probe_rejects_redirect_before_scratch_creation",
            "rust:hics-fm-storage:native::transfer::destination::local_tests::download_confines_publication_and_keeps_existing_names",
            "rust:hics-fm-storage:native::transfer::destination::local_tests::upload_cursors_remain_independent_after_replacement",
            "rust:hics-fm-vfs:resolution::tests::three_retries_only_for_unstable_resolution",
        ))
        names.update(("rust:hics-fm-backend-local:copy_metadata::tests::default_acl_rejects_lossy_or_incomplete_attributes",
                      "rust:hics-fm-backend-local:metadata::tests::socket_acl_uses_pinned_mode_without_opening_for_io",
                      "rust:hics-fm-backend-local:permission_edit::tests::socket_swap_is_rejected_before_io_open"))
        names.update(("rust:hics-fm-backend-local:namespace::tests::navigation_relaxes_only_on_boundary_with_shared_retry_budget",
                      "rust:hics-fm-backend-local:namespace::tests::sibling_navigation_is_metadata_only_and_never_escapes_anchored_scans"))
        names.update((
            "rust:hics-fm-backend-local:ancestry::tests::confined_trace_rejects_replaced_and_redirected_components",
            "rust:hics-fm-backend-local:ancestry::tests::reparented_ancestor_changes_chain_even_with_same_leaf_and_depth",
            "rust:hics-fm-backend-local:namespace::tests::regular_pin_requires_numeric_magic_link",
            "rust:hics-fm-backend-local:namespace::tests::reopening_survives_unlink_and_keeps_offsets_independent",
        ))
        names.add("rust:hics-fm-backend-local:ancestry::tests::rename_rejects_detached_mount")
        names.add("rust:hics-fm-backend-local:ancestry::tests::only_process_root_can_end_the_parent_walk")
    if key in {"REQ-OPS-132", "REQ-PERF-171", "REQ-PERF-172", "REQ-PERF-201"}:
        names.update(("rust:hics-fm-backend-local:copy::execute::tests::private_window_never_inherits_local_status_for_procfs",
                      "rust:hics-fm-backend-local:copy::execute::tests::private_window_rechecks_parent_between_files_and_before_link"))
        names.add("rust:hics-fm-backend-local:copy::execute::tests::private_window_reopens_each_live_inode_after_source_swaps")
        names.add("rust:hics-fm-backend-local:copy::execute::tests::private_stage_checks_length_and_mode_with_partial_statx")
        names.add("rust:hics-fm-backend-local:private_window_preserves_empty_dense_and_trailing_hole_lengths")
        names.add("script:batch-trace")
        names.add("rust:hics-fm-ops:journal::retention::tests::rotation_includes_exact_window_intents_and_refuses_foreign_history")
        names.add("rust:hics-fm-backend-local:copy::source_check::tests::forced_baseline_reuses_only_complete_matching_observations")
        names.add("rust:hics-fm-backend-local:namespace::tests::copy_observation_rejects_foreign_mount_and_recovers_partial_masks")
        names.add("rust:hics-fm-ops:journal::retention::tests::interleaved_rotation_retains_exact_bytes_for_every_subset")
        names.add("rust:hics-fm-backend-local:copy::execute::tests::anonymous_link_retries_only_missing_flag_support")
        names.add("rust:hics-fm-backend-local:copy::execute::tests::anonymous_publish_refuses_dangling_links_and_pins_stage")
        names.add("rust:hics-fm-qt:copy_job::batch::window::tests::decline_is_bounded_and_never_enables_excluded_jobs")
        names.add("rust:hics-fm-backend-local:copy::execute::tests::window_source_rewalks_swapped_parents_and_pins_leaf_links")
        names.add("rust:hics-fm-ops:source_group_rechecks_pinned_file_after_probe_and_declines_short_rows")
        names.add("rust:hics-fm-ops:strict_copy_still_fences_each_publication")
        names.add("rust:hics-fm-backend-local:copy::execute::tests::private_stage_skips_redundant_chmod_and_rechecks_corrections")
        names.add("rust:hics-fm-ops:journal::copy_records::tests::multipart_undo_preflights_every_line_and_replays_exact_bytes")
        names.add("rust:hics-fm-ops:interleaved_reserved_writes_cannot_borrow_a_neighbours_bytes")
        names.add("rust:hics-fm-ops:journal::tests::interleaved_copy_validation_keeps_its_begin_without_rescanning_older_jobs")
        if key == "REQ-PERF-172":
            names.update(("rust:hics-fm-qt:copy_sources::tests::large_selection_preserves_wire_identity_and_order",
                          "rust:hics-fm-qt:copy_job::batch::tests::pending_preflight_publishes_once_per_virtual_period"))
        names.add("rust:hics-fm-ops:journal::retention::tests::copy_window_reserves_whole_group_before_writing")
    if key == "REQ-OPS-132":
        names.add("script:copy-mounts")
        names.update(("rust:hics-fm-backend-local:mixed_mount_admission_rejects_fat_ntfs_network_and_unavailable_volumes",
                      "rust:hics-fm-backend-local:batch_access::tests::stalled_admission_retains_its_slot_and_leaves_the_copy_alive",
                      "rust:hics-fm-backend-local:advisory_window_declines_conflicts_missing_and_mixed_targets_without_writes"))
    if key in {"REQ-ENG-152", "REQ-PLAN-003"}:
        names.add("script:ci-reports")
    if key == "REQ-TEST-120":
        names.update(("script:nightly-receipts","script:ci-reports"))
    if key == "REQ-ARCV-076":
        names.update(("script:archive-budgets","script:ci-reports",
                      "rust:hics-fm-backend-archive:small_zip_progress_is_in_order_and_never_precedes_or_batches_publication",
                      "rust:hics-fm-backend-archive:small_zip_interruptions_stop_before_the_next_link",
                      "rust:hics-fm-backend-archive:small_zip_crc_error_is_indexed_and_only_reporting_mode_continues"))
    if key == "REQ-VFS-094":
        names.update(("script:vfs-budgets","script:vfs-listing","script:ci-reports",
                      "rust:hics-fm-vfs:mounts::tests::native_refresh_preserves_procfs_throttle"))
    if key == "REQ-VFS-095":
        names.add("script:listing-nightly")
    if key == "REQ-TEST-174":
        names.update({"script:privacy", "rust:hics-fm-app:crash::tests::panic_is_recorded_without_payload",
                      "rust:hics-fm-backend-local:sys::fatal::tests::native_failure_retains_signal_and_private_report"})
    if key == "REQ-ENG-028":
        names.add("rust:hics-fm-core:view_state::tests::auto_fit_handles_a_silly_measurement_without_wrapping")
    if key == "REQ-ENG-059":
        names.add("rust:hics-fm-meta:tests::root_facade_preserves_the_public_contract")
    if key == "REQ-ENG-064":
        names.add("rust:hics-fm-backend-local:blocking::tests::mutation::synchronous_filesystem_steps_leave_the_runtime_thread")
    if key in {"REQ-ENG-063","REQ-ENG-117","REQ-ENG-122","REQ-ENG-143","REQ-ENG-144",
               "REQ-ENG-148","REQ-ENG-151","REQ-SEC-120","REQ-SEC-121","REQ-SEC-125"}:
        names.add("script:supply")
    if key in {"REQ-TEST-131","REQ-TEST-133"}:
        names.add("script:ci-reports")
    if key in {"REQ-TEST-029", "REQ-TEST-140", "REQ-TEST-141", "REQ-TEST-143", "REQ-TEST-150",
               "REQ-TEST-151", "REQ-TEST-152", "REQ-TEST-153", "REQ-TEST-154", "REQ-TEST-155"}:
        names.add("script:quality")
        if key in {"REQ-TEST-029", "REQ-TEST-155"}:
            names.add("rust:hics-fm-core:copy_space::tests::position_and_interval_never_override_current_free_space")
    if key in {"REQ-ENG-120", "REQ-ENG-123", "REQ-ENG-125", "REQ-ENG-128", "REQ-ENG-130",
               "REQ-ENG-131", "REQ-ENG-132", "REQ-ENG-142", "REQ-ENG-187", "REQ-SEC-124"}:
        names.add("script:integration-policy")
        if key in {"REQ-ENG-120", "REQ-ENG-187"}:
            names.add("script:release-policy")
    if key in {"REQ-PLAN-001", "REQ-PLAN-002", "REQ-PLAN-004", "REQ-PLAN-005", "REQ-PLAN-007",
               "REQ-RISK-001", "REQ-RISK-002", "REQ-RISK-003", "REQ-RISK-005", "REQ-TEST-164"}:
        names.update({"script:milestone-gate", "script:task-gate"})
        if key in {"REQ-PLAN-001", "REQ-PLAN-002", "REQ-TEST-164"}:
            cases.add("VIEWS")
    if key == "REQ-VIEW-202":
        names.add("script:view-recycling")
        cases.add("VIEWS")
    if key == "REQ-META-073":
        cases.add("HANDLERS")
    if key in OWNER:
        cases.add("OWNER")
        names.add("copy-order")
    if key=="REQ-META-101":
        names.add("mime-lazy")
        cases.add("PROPERTIES")
    if key=="REQ-META-019":
        cases.update(("ACL","DEFAULT"))
    # Cross-screen smoke for shared changes belongs to GUI contracts only.
    # A sibling dialog touched on a long comparison branch is not a dependency.
    if cases and any(p.startswith(("qml/","i18n/","crates/hics-fm-qt/","data/fonts/","../motion/")) for p in paths):
        cases.add("VIEWS")
    stages=list(COMMON)
    stages.extend(sorted(n for n in names if not n.startswith("gui:")))
    if cases:
        stages.extend(STATIC+SCENES)
        if cases & {"ACL","DEFAULT"} or any(p.endswith(("Theme.qml","ToolbarButton.qml")) for p in paths):
            stages.extend(ACL)
        if any(p.endswith(("Theme.qml","Motion.qml","ToolbarButton.qml")) for p in paths):
            stages.extend(ANIMATION)
    return dict(stages=resolve_stages(stages),cases=sorted(cases))


def identity(current,key,root):
    row={k:v for k,v in current.rows[key].items() if k!="line"}
    return dict(id=key, schema=2, sources=digest({k:v for k,v in inputs(current,root).items() if k!="AGENTS.md"}), requirement=digest(row),
                matrix=digest(current.load(f"{MATRIX}/{key}.json")),spec=digest(current.anchor(key)))


def validate(receipt, expected, required):
    if any(receipt.get(k)!=v for k,v in expected.items()):
        raise ValueError("stale acceptance receipt: source, registry, spec or criteria changed")
    if receipt.get("mode") not in ("development","review","release") or not re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}",receipt.get("base","")):
        raise ValueError("invalid mode or base revision")
    if receipt.get("status")!="PASS" or not HEX.fullmatch(receipt.get("binary","")):
        raise ValueError("missing successful build")
    if expected.get("schema")==2 and not all(HEX.fullmatch(receipt.get(k,"")) for k in ("cli","environment")):
        raise ValueError("missing CLI or environment fingerprint")
    for stage in required["stages"]:
        item=receipt["steps"][stage]
        if item.get("exit")!=0 or item.get("status")!="PASS" or not HEX.fullmatch(item.get("log","")):
            raise ValueError(f"incomplete acceptance stage {stage}")
    for case in required["cases"]:
        frame=receipt["frames"][case]
        path=Path(frame["path"])
        if ".." in path.parts or path.parts[:2]!=(case,"frames") or path.suffix!=".png":
            raise ValueError(f"{case}: invalid frame path")
        if not HEX.fullmatch(frame["png"]) or len(frame["observation"].strip())<20:
            raise ValueError(f"{case}: missing reviewed frame")
        if case=="OWNER" and frame.get("visible")!=["ownerDenied","specialBitsCleared"]:
            raise ValueError("OWNER: no rendered warning proof")


def check_receipt(current,key,root,needed):
    receipt=current.load(f"{RECEIPTS}/{key}.json")
    validate(receipt,identity(current,key,root),needed)
    return receipt


# The first receipts were issued with working files that entered Git later.
# Reconstruct the exact input map, never override the digest in a receipt.
IMPORT = "7906d2d15755e8f8fe1d3a80a684aeaac2156e0e"
LAST_LOCAL = "cc7622b04ebd4a027868714d305ed15734bebe1b"
TRANSITION = "c71af0c6e943bb6b5d23ef90e7e6e2184e16d0bd"
REFRESH = "aaaba15b2026b5ae813c265413681ccb755de5d0"


def archived(current, key, root):
    """Validate an immutable recorded result. Never certify the current build."""
    import agent_work as work
    cache = current.__dict__.setdefault("_history", {})
    def snapshot(ref):
        if ref not in cache:
            cache[ref] = work.Snapshot(ref)
        return cache[ref]

    tip = current.ref or work.revision("HEAD")
    if not current.ref and inputs(current,root)!=inputs(snapshot(tip),root):
        return False
    path = f"{RECEIPTS}/{key}.json"
    if key+".json" not in snapshot(tip).matrices(RECEIPTS):
        return False
    sha = work.git("log","-1","--format=%H",tip,"--",path).strip()
    if not sha:
        return False
    recorded = snapshot(sha)
    if recorded.read(path)!=current.read(path):
        return False
    proof = recorded.load(path)
    expected = identity(recorded,key,root)
    now = identity(current,key,root)
    if any(expected[k]!=now[k] for k in ("requirement","spec","matrix")):
        return False
    if sha in (TRANSITION,REFRESH,LAST_LOCAL):
        # Only those three immutable commits can use this migration.
        before, after = inputs(snapshot(LAST_LOCAL),root), inputs(snapshot(IMPORT),root)
        overlay = {p:v for p,v in after.items() if before.get(p)!=v}
        tree = inputs(recorded,root) | overlay
        expected["sources"] = digest({p:v for p,v in tree.items() if p!="AGENTS.md"})
    base = proof.get("base","")
    if not re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}",base) or base==sha:
        return False
    base = work.historical_ref(base, sha)
    needed = plan(key, recorded.load(f"{MATRIX}/{key}.json"), changes(recorded,snapshot(base),root))
    needed["stages"] = resolve_stages(needed["stages"], historical_floor(
        recorded.read("scripts/acceptance_contract.py")))
    validate(proof,expected,needed)
    print("ARCHIVED",key,sha,"historical only; CI replays current sources")
    return True


def gate(current,base,root):
    ids=required_ids(current,base)
    if not ids:
        return
    paths=changes(current,base,root)
    errors=[]
    for key in ids:
        try:
            needed=plan(key,current.load(f"{MATRIX}/{key}.json"),paths)
            try:
                receipt=check_receipt(current,key,root,needed)
            except (ValueError,KeyError):
                if archived(current,key,root):
                    continue
                raise
            if "revisions" in needed["stages"] and receipt["base"]!=base.ref and not archived(current,key,root):
                raise ValueError("revision comparison changed")
        except (ValueError,TypeError,AttributeError,KeyError,OSError,subprocess.CalledProcessError) as exc:
            errors.append(f"{key}: {exc}. Run python3 -B scripts/acceptance.py --requirements {key}")
    if errors:
        raise ValueError("\n".join(errors))
    print("PASS receipts:",*ids)

DESCRIPTOR_MARKERS = (
    "PASS descriptor namespace::tests::root_entry_preserves_raw_absolute_chains_and_creation_flags",
    "PASS descriptor mime::source::mime_probe_refuses_substitution_and_retains_parent",
    "PASS descriptor bookmarks::edit_keeps_directory_and_refuses_a_replaced_lock",
    "PASS descriptor places::section_state_is_bounded_and_never_redirects",
    "PASS descriptor trash::publish::claim_probes_and_rollback_stay_with_the_original_pair",
    "PASS descriptor preferences::persistence::config_and_backup_follow_pinned_parent",
    "PASS descriptor native::transfer::positioned::tests::concurrent_puts_ignore_shared_cursor_and_replacement",
    "PASS descriptor native::auth::hosts::tests::pinned_lookup_matches_openssh_hashes_aliases_and_multiple_keys",
    "PASS descriptor journal::retention::tests::rotation_keeps_directory_and_rejects_replaced_leaf",
    "PASS descriptor durable::directory::catalog_writes_and_mappings_survive_slot_replacement",
    "PASS descriptor watch::tests::registration_observes_pinned_directory_after_name_replacement",
    "PASS descriptor recent::tests::recent_reveal_checks_pinned_target_but_reports_symlink_identity",
    "PASS descriptor recent::record::tests::history_merge_survives_directory_swap_without_touching_replacement",
    "PASS descriptor recovery::tests::replay_acknowledgement_stays_with_original_generation",
    "PASS descriptor durable::slot::tests::catalog_retirement_refuses_alias_and_stays_with_locked_parent",
    "PASS descriptor native::auth::hosts::tests::host_file_swaps_and_concurrent_creation_never_receive_an_append",
    "PASS descriptor native::bridge::tests::lease::pinned_cleanup_ignores_replaced_runtime_and_mount",
)
