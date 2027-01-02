"""Orchestration only. The temporary root contains no Qt probes or application."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

WRAPPER = Path(__file__).with_name("functional.sh")
MARKER = "PASS keyboard functional 9 suites\n"


def evidence(group, modes):
    return [f"PASS keyboard {group} {mode} and disk evidence" for mode in modes.split()]


EXPECTED = {
    "places-extended": [
        "PASS mixed directories and numeric names",
        "PASS reversed natural order",
        "PASS places hide and return to list",
        "PASS GTK and KDE import twice with duplicates and skips",
        "PASS empty filter escape and imported label navigation",
    ],
    "view-restore": [f"PASS keyboard view-restore {phase} columns mode zoom sort filter and disk evidence"
                     for phase in ("configure", "restart")],
    "ops-extended": evidence("ops", "dismiss cancel-name second partial"),
    "storage-auth": [
        "PASS keyboard FTP anonymous clears credentials",
        "PASS keyboard FTPS automatic and manual mode",
        "PASS keyboard SSH agent clears password",
        "PASS keyboard SSH agent focus Connect",
        "PASS keyboard storage focus restored",
    ],
    "search-extended": ["PASS extended " + mode for mode in "empty range rating image content".split()],
    "meta-extended-restart": evidence("restart", "move rename create trash"),
    "meta-extended-conflicts": evidence("conflicts", "replace merge replace-folder replace-all mixed-replace mixed-merge"),
    "archive-extended": evidence("archive", "zip tar.zst 7z rar4 rar5 cancel confirm extract temporary undo undo-replaced"),
    "actions-extended": [
        "PASS extensions cancel before consent and return focus",
        "PASS extensions responsive during timeout",
        "PASS extensions typed argv after timeout and return to files",
        "PASS actions trace exact argv and reaped timeout before recovery",
    ],
    "remap-extended": ["PASS keyboard conflict transfer, retained alias, reset and restart"],
}

CONTROLS = {
    "acl-bits": ["PASS ACL keys edit and disk mask", "PASS ACL keys reopen and disk mask"],
    "filter-combo": ["PASS keyboard filter popup cancel plain glob regex fuzzy and reset"],
    "search-pages": ["PASS keyboard pointer filter case glob search pages 1000+1 focus"],
    "batch-presets-manage": ["PASS keyboard batch-presets manage cut paste save delete reload focus and disk"],
    "text-actions": ["PASS keyboard text-actions rename palette unchanged file"],
    "tag-cycle": evidence("tag-cycle", "create conflict rename remove reopen"),
    "tag-cycle-local": evidence("tag-cycle", "local-seed local-create local-conflict local-rename local-remove local-reopen"),
    "tag-color": [f"PASS tag color {v} and disk evidence" for v in ("cancel", "keyboard", "pointer", "clear")],
    "annotation-keys": evidence("annotation", "edit reopen"),
    "diagnostic": ["PASS preferences details Tab Backtab"],
    "menu-options": ["PASS menu autoscroll_max_px_s = 800", "PASS menu drag_open_folder_ms = 900",
                     "PASS menu theme_mode = 2", "PASS menu ui_scale = 125"],
    "panel-actions": ["PASS panel " + item for item in
                      "consent properties permissions restore conflict purge empty".split()],
    "routes-paste-modes": ["PASS keyboard 28", "PASS keyboard 29", "PASS keyboard 30"],
    "fileview-pairs": ["PASS fileview-pairs pointer", "PASS hovered b preview properties and portal descriptor z",
                       "PASS child column properties and return", "PASS fileview-pairs keys", "RESULT selection file:///work/home/b.txt|file:///work/home/z.txt",
                       "RESULT context file:///work/home/z.txt", "RESULT preview file:///work/home/z.txt",
                       "RESULT child file:///work/home/a/child.txt"],
}

WORKFLOWS = {
    "view-more": [f"PASS view-more {case}" for case in ("secondary", "glob", "branch")],
    "group-selection": ["PASS keyboard groupSelection five original files and one Ctrl+Z"],
    "recovery-keys": ["PASS keyboard journal op_id=01D39ZY06FGSCTVN4T2V9PKHFZ unchanged after Escape"],
    "layout-keys": [f"PASS keyboard layout {mode} and independent evidence" for mode in ("orthodox", "spatial")],
}


STUB = r'''set -eu
[[ $1 == "$PWD/app fixture" && $2 == "$PWD/out fixture/"* ]]
name=${0##*/}
label=${name%.sh}
if [[ $label == batch-presets ]]; then
    [[ $# == 3 && $3 == manage ]]
    label+="-$3"
elif [[ $label == tag-cycle && $# == 3 ]]; then
    [[ $3 == local ]]
    label+="-$3"
elif [[ $label == routes ]]; then
    [[ $# == 3 && $3 == paste-modes ]]
    label+="-$3"
elif [[ $label == meta-extended ]]; then
    [[ $# == 3 && ( $3 == restart || $3 == conflicts ) ]]
    label+="-$3"
else
    [[ $# == 2 ]]
fi
mkdir lock
mkdir "$2"
printf '%s\t%s\n' "$label" "$2" >> invocations
cat "$label.expected"
rmdir lock
'''


class Functional(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.out = self.root / "out fixture"
        self.scripts = self.root / "qa/keyboard"
        self.scripts.mkdir(parents=True)
        shutil.copyfile(WRAPPER, self.scripts / WRAPPER.name)
        app = self.root / "app fixture"
        app.write_text("#!/bin/sh\nexit 99\n")
        app.chmod(0o700)
        for label, lines in (EXPECTED | WORKFLOWS | CONTROLS).items():
            name = "meta-extended" if label.startswith("meta-extended-") else label.removesuffix("-manage").removesuffix("-local").removesuffix("-paste-modes")
            (self.scripts / f"{name}.sh").write_text(STUB)
            (self.root / f"{label}.expected").write_text("\n".join(lines) + "\n")

    def invoke(self, code=0, *args):
        result = subprocess.run(["bash", "qa/keyboard/functional.sh", "app fixture", "out fixture", *args],
                                cwd=self.root, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, code, result.stderr)
        marker = "PASS keyboard workflows 4 suites\n" if args else MARKER
        if args == ("controls",):
            marker = "PASS keyboard controls 14 suites\n"
        self.assertEqual(result.stdout, "" if code else marker)
        if code:
            self.assertNotIn(marker, result.stderr)

    def test_missing_conflict_is_not_a_complete_panel_run(self):
        lines = [line for line in CONTROLS["panel-actions"] if "conflict" not in line]
        (self.root / "panel-actions.expected").write_text("\n".join(lines) + "\n")
        self.invoke(1, "controls")

    def test_missing_child_column_is_not_a_complete_pair(self):
        lines = [line for line in CONTROLS["fileview-pairs"] if "child column" not in line]
        (self.root / "fileview-pairs.expected").write_text("\n".join(lines) + "\n")
        self.invoke(1, "controls")

    def test_controls(self):
        self.invoke(0, "controls")
        self.assertEqual((self.out / "exits.tsv").read_text().splitlines(),
                         [f"{label}\t0" for label in CONTROLS])

    def test_pointer_cannot_replace_keyboard_color(self):
        lines = [line for line in CONTROLS["tag-color"] if "keyboard" not in line]
        (self.root / "tag-color.expected").write_text("\n".join(lines) + "\n")
        self.invoke(1, "controls")
        self.assertFalse((self.out / "annotation-keys").exists())

    def test_local_tags_require_reopen(self):
        (self.root / "tag-cycle-local.expected").write_text("\n".join(CONTROLS["tag-cycle-local"][:-1]) + "\n")
        self.invoke(1, "controls")
        self.assertFalse((self.out / "tag-color").exists())

    def test_annotation_requires_reopen(self):
        (self.root / "annotation-keys.expected").write_text(CONTROLS["annotation-keys"][0] + "\n")
        self.invoke(1, "controls")

    def test_acl_requires_reopen(self):
        (self.root / "acl-bits.expected").write_text(CONTROLS["acl-bits"][0] + "\n")
        self.invoke(1, "controls")
        self.assertFalse((self.out / "filter-combo").exists())

    def test_workflows(self):
        self.invoke(0, "workflows")
        self.assertEqual((self.out / "exits.tsv").read_text().splitlines(),
                         [f"{label}\t0" for label in WORKFLOWS])

    def test_missing_branch(self):
        path = self.root / "view-more.expected"
        path.write_text(path.read_text().replace("PASS view-more branch\n", ""))
        self.invoke(1, "workflows")
        self.assertFalse((self.out / "group-selection").exists())

    def test_wrong_journal_operation(self):
        path = self.root / "recovery-keys.expected"
        path.write_text(path.read_text().replace("HFZ", "HFY"))
        self.invoke(1, "workflows")

    def test_unknown_profile(self):
        self.invoke(2, "workflow")

    def test_all_modes_and_no_reuse(self):
        self.invoke()
        self.assertEqual((self.root / "invocations").read_text().splitlines(),
                         [f"{label}\t{self.out / label}" for label in EXPECTED])
        self.assertEqual((self.out / "exits.tsv").read_text().splitlines(),
                         [f"{label}\t0" for label in EXPECTED])
        for label, lines in EXPECTED.items():
            self.assertEqual((self.out / f"{label}.log").read_text().splitlines(), lines)
        self.invoke(1)
        self.assertEqual(len((self.root / "invocations").read_text().splitlines()), len(EXPECTED))

    def test_incomplete_view_restore(self):
        lines = EXPECTED["view-restore"][:1]
        (self.root / "view-restore.expected").write_text("\n".join(lines) + "\n")
        self.invoke(1)

    def test_incomplete_archive_extended(self):
        lines = EXPECTED["archive-extended"][:10]
        (self.root / "archive-extended.expected").write_text("\n".join(lines) + "\n")
        self.invoke(1)

    def test_incomplete_meta_extended_conflicts(self):
        lines = EXPECTED["meta-extended-conflicts"][:2]
        (self.root / "meta-extended-conflicts.expected").write_text("\n".join(lines) + "\n")
        self.invoke(1)

    def test_missing_ssh_step(self):
        path = self.root / "storage-auth.expected"
        path.write_text(path.read_text().replace("PASS keyboard SSH agent focus Connect\n", ""))
        self.invoke(1)
        self.assertFalse((self.out / "search-extended").exists())

    def test_duplicate(self):
        path = self.root / "ops-extended.expected"
        path.write_text(path.read_text() + EXPECTED["ops-extended"][0] + "\n")
        self.invoke(1)

    def test_skipped_with_success_exit(self):
        path = self.scripts / "search-extended.sh"
        path.write_text(STUB + 'echo "SKIP content" >&2\n')
        self.invoke(1)

    def test_lost_stderr(self):
        (self.scripts / "places-extended.sh").write_text(STUB + 'rm "$2.stderr"\n')
        self.invoke(1)

    def test_failure_after_full_stdout(self):
        (self.scripts / "actions-extended.sh").write_text(STUB + "exit 17\n")
        self.invoke(17)
        self.assertFalse((self.out / "remap-extended").exists())

    def test_blocked_conflicts(self):
        (self.scripts / "meta-extended.sh").write_text(STUB + 'if [[ $3 == conflicts ]]; then exit 77; fi\n')
        self.invoke(77)
        self.assertIn("meta-extended-conflicts\t77\n", (self.out / "exits.tsv").read_text())

    def test_missing_suite(self):
        (self.scripts / "places-extended.sh").unlink()
        self.invoke(127)

    def test_false_final_marker(self):
        (self.root / "remap-extended.expected").write_text(MARKER)
        self.invoke(1)


if __name__ == "__main__":
    unittest.main()
