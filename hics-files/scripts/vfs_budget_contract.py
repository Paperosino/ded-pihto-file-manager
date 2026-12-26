"""Cross-check §13.1 with the exact workflow, runner units and all boundaries."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
SPEC = ROOT / "docs/spec/06-vfs.md"
WORKFLOW = ROOT.parent / ".github/workflows/files-vfs-budgets.yml"
NAMES = {
    "`list` 10 000 записей, ext4, тёплый кэш, до последнего батча": ("ext4-10000", "ms"),
    "`list` 100 000 записей, ext4": ("ext4-100000", "ms"),
    "`list` 100 000 записей, XFS": ("xfs-100000", "ms"),
    "`list` 10 000 записей, tmpfs": ("tmpfs-10000", "ms"),
    "`statx` 100 000 записей, io_uring, in-flight 256": ("ring", "ms"),
    "`statx` 100 000 записей, fallback без io_uring": ("fallback", "ms"),
    "`stat` одиночный (тёплый)": ("stat", "µs"),
    "Первый батч листинга 100k": ("first", "ms"),
    "Память на листинг 100 000 записей (VFS-часть)": ("memory", "МиБ"),
    "Память кэшей (attr + listing)": ("cache", "МиБ"),
    "Накладные расходы watcher'а, 50 каталогов в `Background`": ("watch", "syscall/s"),
    "`openat2` + `read_at` 4 КиБ, тёплый": ("read", "µs"),
    "Инвалидация mountinfo": ("mount", "ms"),
}
SCALE = {"ms": 1000000, "µs": 1000, "МиБ": 1048576, "syscall/s": 60}


def parse(text):
    section = text.split("### 13.1 ", 1)[1].split("\n\n", 2)[1]
    result = {}
    for line in section.splitlines()[2:]:
        name, budget, _ = [s.strip() for s in line.strip("|").split("|")]
        if name not in NAMES:
            raise ValueError(f"unbound scenario {name}")
        key, unit = NAMES[name]
        suffix = " от события до нового снимка" if key == "mount" else ""
        value = re.fullmatch(r"≤ ([1-9][0-9]*) " + re.escape(unit + suffix), budget)
        if not value or key in result:
            raise ValueError(f"duplicate or invalid budget {name}")
        result[key] = int(value[1]) * SCALE[unit]
    return result


def workflow(text):
    lines = text.splitlines()
    for line in (
        "  schedule:", "    runs-on: [self-hosted, linux, x64, hics-performance]",
        "          python3 -B scripts/test-vfs-budgets.py",
        "        run: cargo build --offline --locked --release -p hics-fm-backend-local --example vfs_budget --features vfs-budget",
        '        run: python3 -B scripts/vfs_budgets.py --report "$RUNNER_TEMP/vfs-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT.json"',
        "          if-no-files-found: error",
        *("      VFS_"+fs+": ${{ vars.VFS_"+fs+" }}" for fs in ("EXT4", "XFS", "TMPFS")),
    ):
        if line not in lines:
            raise ValueError(f"missing VFS job contract: {line}")
    if "continue-on-error" in text or "pull_request" in text:
        raise ValueError("untrusted or non-blocking VFS job")
