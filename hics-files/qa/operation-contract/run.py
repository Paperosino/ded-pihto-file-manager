"""Named §7.2 cases. Keep product gaps separate from fixture or harness failures."""
from contextlib import contextmanager
import argparse
import json
import os
from pathlib import Path
import re
import select
import signal
import subprocess as sp
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from view_budgets import batch_result

PREFIX = "copy::tests::operation_contract::"
FIXTURE = json.loads((ROOT/"tests/fixtures/operations/buffered.json").read_text())
DATA = bytes([FIXTURE["byte"]]) * FIXTURE["length"]


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def build():
    targets = ["copy_window","copy","copy_metadata","tree_execute","symlink_copy","move","ancestry",
               "permanent","rename","batch_rename"]
    cmd = ["cargo","test","--locked","--offline","--no-run","--message-format=json",
           "-p","hics-fm-backend-local","-p","hics-fm-ops","--lib"]
    for target in targets:
        cmd.extend(["--test",target])
    result = sp.run(cmd,cwd=ROOT,stdout=sp.PIPE,text=True,timeout=900)
    binaries = {}
    for item in map(json.loads,result.stdout.splitlines()):
        if item["reason"] == "compiler-message":
            print(item["message"]["rendered"])
        if item.get("executable"):
            crate = Path(item["target"]["src_path"]).relative_to(ROOT/"crates").parts[0]
            binaries[crate,item["target"]["name"]] = item["executable"]
    result.check_returncode()
    sp.run(["cargo","build","--offline","--locked","-p","hics-fm-testkit"],
           cwd=ROOT,timeout=900,check=True)
    return binaries


def checked(args):
    p = sp.run(args,cwd=work,env=env,stdout=sp.PIPE,stderr=sp.STDOUT,text=True,timeout=90)
    require(p.returncode == 0 and "SKIPPED" not in p.stdout, p.stdout[-1800:])
    return p.stdout


def test(target, name, ops=False):
    key = ("hics-fm-ops" if ops else "hics-fm-backend-local",target)
    text = checked([bins[key],"--exact",name,"--nocapture"])
    require("1 passed; 0 failed; 0 ignored" in text, "missing exact test "+name+" "+text[-300:])


def worker():
    return [bins["hics-fm-backend-local","hics_fm_backend_local"],
            "--exact",PREFIX+"operation_checkpoint_worker","--nocapture"]


@contextmanager
def paused(mode):
    p = sp.Popen(worker(), cwd=work,env=dict(env,HICS_FM_OPERATION_PROBE=mode),
                 stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.STDOUT,bufsize=0)
    try:
        log = b""
        end = time.monotonic()+15
        marker = b"READY 5\n" if mode == "interrupt" else b"READY 10\n"
        while marker not in log:
            require(select.select([p.stdout],[],[],max(0,end-time.monotonic()))[0],repr(log))
            chunk = os.read(p.stdout.fileno(),4096)
            require(chunk,repr(log))
            log += chunk
        yield p
    finally:
        if p.poll() is None:
            p.kill()
        p.communicate(timeout=10)


def fixture():
    path = work/"input"
    path.write_bytes(DATA)
    path.chmod(int(FIXTURE["mode"],8))
    os.utime(path, (FIXTURE["mtime"],)*2)


def interrupt():
    fixture()
    with paused("interrupt") as p:
        require(not os.path.lexists(work/"output"),"visible partial copy")
        p.kill()
        require(p.wait(timeout=10) == -signal.SIGKILL,"wrong exit")
    require((work/"input").read_bytes() == DATA and sorted(work.iterdir()) == [work/"input"],
            "unexpected object after SIGKILL")


def kill_mid_copy():
    interrupt()


def resume_after_crash():
    interrupt()
    env["HICS_FM_OPERATION_PROBE"] = "restart"
    require("PUBLISHED" in checked(worker()) and (work/"output").read_bytes() == DATA,
            "restart failed")


def conflict_race():
    fixture()
    with paused("race") as one, paused("race") as two:
        require(not os.path.lexists(work/"output"), "published before both contenders")
        for p in (one,two):
            p.stdin.write(b"publish\n")
        logs = [p.communicate(timeout=15)[0] for p in (one,two)]
        require(one.returncode == two.returncode == 0,repr(logs))
        require(sum(b"PUBLISHED" in s for s in logs)==sum(b"REFUSED EEXIST" in s for s in logs)==1,repr(logs))
    require((work/"output").read_bytes() == DATA and len(list(work.iterdir())) == 2,
            "wrong winner or leaked stage")


def copy_enospc():
    fixture()
    env["HICS_FM_OPERATION_PROBE"] = "full"
    log = checked(["strace","-f","-qq","-e","trace=pwrite64","-e",
                   "inject=pwrite64:error=ENOSPC:when=3",*worker()])
    require("INJECTED" in log and "REFUSED ENOSPC" in log and (work/"input").read_bytes()==DATA,
            "missing third-write fault or source changed")


def copy_5k_small():
    test("copy_window","private_window_stops_at_conflict_and_keeps_prefix")
    test("copy_window","private_window_rejects_replaced_target_parent")
    test("copy_window","private_window_declines_then_honours_cancel")
    test("hics_fm_backend_local",PREFIX+"measured_copy_syncs_only_in_strict_mode")
    env["HICS_F01_SEED"]="87"
    binary = Path(bins["hics-fm-ops","hics_fm_ops"]).parents[1]/"hics-fm-testkit"
    sample=json.loads(checked([binary,"verify","many-small"]))
    result = batch_result(sample)
    print("MEASURE seed=87 vfs_ns", result["vfs_ns"], "cp_ns", result["cp_ns"])
    print("BUDGET", json.dumps(result, ensure_ascii=False))
    if result["absolute_miss"] or result["relative_miss"]:
        return "over 120 ms or 1.5x cp"


def move_cross_fs():
    test("move","move_across_filesystems_copies_verifies_and_retains_source")
    test("hics_fm_backend_local","retirement::tests::preverification_refuses_content_mismatch_and_unplanned_entries_without_mutations")
    test("hics_fm_backend_local","retirement::tests::verified_retained_payload_is_purged_only_after_anchor_check")
    test("hics_fm_backend_local","retirement::tests::purge_refuses_a_replaced_payload_and_keeps_the_replacement")
    test("hics_fm_ops","engine::retirement::tests::purge_requires_review_commits_history_and_blocks_restore",True)


def copy_xattr_acl():
    test("copy_metadata","access_acl_mask_and_attributes_are_preserved_through_libacl")
    test("copy_metadata","binary_empty_and_raw_name_attributes_survive_with_private_mode")


def cancel_at_10_50_90():
    test("hics_fm_backend_local",PREFIX+"cancel_at_10_50_90")
    test("copy","paused_copy_allows_unrelated_work_and_cancels_within_one_second",True)


def move_rename_atomic():
    test("move","move_inside_one_filesystem_is_one_rename")
    test("rename","concurrent_destinations_have_exactly_one_winner")


CASES = {
    "copy_5k_small":copy_5k_small,
    "copy_large_sparse":lambda: test("copy","sparse_and_all_hole_files_do_not_materialize_holes"),
    "copy_hardlinks":lambda: test("tree_execute","nested_raw_links_metadata_and_journal_are_preserved",True),
    "copy_xattr_acl":copy_xattr_acl,
    "copy_symlink":lambda: test("symlink_copy","literal_link_has_exact_intent_new_inode_zero_data_bytes_and_no_referent_access",True),
    "copy_into_self":lambda: test("ancestry","rejects_self_descendants_and_symlink_aliases_without_mutation"),
    "copy_enospc":copy_enospc,
    "move_cross_fs":move_cross_fs,
    "move_rename_atomic":move_rename_atomic,
    "kill_mid_copy":kill_mid_copy,
    "resume_after_crash":resume_after_crash,
    "undo_copy":lambda: test("hics_fm_ops","engine::copy_batch_undo::tests::copy_batch_undo_deletes_only_observed_targets",True),
    "trash_roundtrip":lambda: test("permanent","trash_undo_verifies_both_names_across_restart",True),
    "conflict_race":conflict_race,
    "cancel_at_10_50_90":cancel_at_10_50_90,
    "fuzz_paths":lambda: test("hics_fm_backend_local",PREFIX+"fuzz_paths"),
}

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--inventory",action="store_true",help="TEST-040 coverage only. Report throughput separately.")
    args = parser.parse_args()
    spec = (ROOT/"docs/spec/07-file-operations.md").read_text().split("### 7.2.",1)[1].split("### 7.3.",1)[0]
    require(re.findall(r"^\| `(\w+)` \|",spec,re.M)==list(CASES),"§7.2 changed")
    bins = build()
    errors = []
    budget_failures = []
    for case, run in CASES.items():
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as home:
            work = Path(home)/"work"
            work.mkdir()
            env = dict(PATH=os.environ["PATH"],HOME=home,TMPDIR=home,LANG="C",TZ="UTC",HICS_FM_OPERATION_ROOT=str(work),
                       HICS_FM_TEST_SECOND_FS=os.environ["HICS_FM_TEST_SECOND_FS"])
            try:
                gap = run()
            except Exception as exc:
                errors.append(case)
                print("FAIL",case,exc,flush=True)
            else:
                print("EXECUTED",case,flush=True)
                if gap:
                    budget_failures.append(case)
                    print("BUDGET MISS",case,gap,flush=True)
    if errors:
        raise SystemExit(1)
    print("COVERAGE §7.2",len(CASES))
    if budget_failures and not args.inventory:
        raise SystemExit(1)
