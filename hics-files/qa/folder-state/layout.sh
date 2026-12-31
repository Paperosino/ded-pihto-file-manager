#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
g++ -shared -fPIC -o "$d/probe.so" qa/folder-state/layout.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
profile_setup=$(realpath scripts/view_profile.py)
daemon=$(realpath qa/folder-state/notifications.py)
platform=(QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software)
if [[ ${3:-} == profile-normal && -n ${HICS_F5_WAYLAND_SOCKET:-} ]]; then
    [[ $HICS_F5_WAYLAND_SOCKET == /* && -S $HICS_F5_WAYLAND_SOCKET ]] || exit 2
    case ${HICS_F5_SCALE:-} in 1.25|1.5) ;; *) exit 2 ;; esac
    platform=(QT_QPA_PLATFORM=wayland QSG_RHI_BACKEND=opengl
              WAYLAND_DISPLAY="$HICS_F5_WAYLAND_SOCKET" QT_SCALE_FACTOR="$HICS_F5_SCALE"
              HICS_F5_CHECK_DISPLAY=1)
fi
case ${HICS_BENCH_MOTION-} in
    Full) platform+=(HICS_BENCH_MOTION=Full HICS_FM_REDUCED_MOTION=0) ;;
    Off) platform+=(HICS_BENCH_MOTION=Off HICS_FM_REDUCED_MOTION=1) ;;
    "") ;;
    *) exit 2 ;;
esac
policy=strict
case ${3:-} in
    profile-normal|grouped-normal|barriers-normal) policy=normal; set -- "$1" "$2" "${3%-normal}" ;;
    recover-normal) policy=recover; set -- "$1" "$2" grouped ;;
    profile-mixed) policy=mixed; set -- "$1" "$2" profile ;;
esac
modes=(orthodox spatial)
if [[ ${3:-} == restore ]];then modes=(restore-{open,away,alternate,numbered,escaped,directory,blocked,expired,cancel,failed});fi
if [[ ${3:-} == grouped ]];then modes=(undo);fi
if [[ ${3:-} == bench ]];then modes=(bench);fi
if [[ ${3:-} == profile || ${3:-} == barriers ]];then
    modes=(bench)
    g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$d/sync.so" qa/folder-state/sync-profile.cpp -ldl
fi
if [[ ${3:-} == barriers ]];then
    modes=(1 2 65 408 eio)
    if [[ $policy == normal ]];then modes=(1 2 3 14 eio);fi
fi
verify_barrier=$(realpath qa/folder-state/barriers.py)
if [[ ${3:-} == sleep ]];then
    modes=(sleep)
    bash qa/folder-state/probe-sleep.sh "$d/monitor"
fi
if [[ ${3:-} == notifications ]];then modes=(open undo replaced move-{open,undo,multi,multi-undo,multi-redo} cut-{open,undo,multi,multi-undo,multi-redo} rename-{open,undo,away-open,away-undo,blocked-open,blocked-undo,expired,closed,retired-open,retired-undo,replay-open,replay-undo});fi
if [[ ${3:-} == slow ]];then
    modes=(undo)
    verify_slow=$(realpath qa/folder-state/slow-history.py)
    g++ -shared -fPIC -o "$d/slow.so" qa/folder-state/slow-statfs.cpp -ldl
fi
for mode in "${modes[@]}";do
    base="$d/$mode"
    mkdir -p "$base"/{home/{A,B,C},run,config,data,cache,state}
    printf "first data" >"$base/home/A/first"
    touch "$base/home/B/second" "$base/home/C/third"
    python3 -B "$profile_setup" "$base/config"
    if [[ $policy != strict ]];then
        printf '[ops.copy]\nbatch_durability = "normal"\n' >>"$base/config/hics-fm/config.toml"
    fi
    cd "$base/home"
    flags=()
    deadline=40
    if [[ $mode == bench ]];then
        deadline=310
        flags+=(COPY_BENCH=1)
        if [[ $policy == normal && ${3:-} == profile && ${HICS_F5_STAGES:-} == 1 ]]; then
            flags+=(HICS_F5_STAGES=1)
        fi
        POLICY=$policy python3 - <<'BENCH'
from pathlib import Path
import os
for i in range(5000):
    name="first" if not i else f"item-{i}"
    if os.environ["POLICY"]=="mixed" and i % 2 == 1:
        name += ".KdbX"
    (Path("A")/name).write_bytes(i.to_bytes(4,"big")*1024)
BENCH
    fi
    launch=(env LD_PRELOAD="$d/probe.so" "$binary")
    if [[ ${3:-} == profile ]];then launch=(env LD_PRELOAD="$d/sync.so:$d/probe.so" "$binary");fi
    if [[ $mode == undo || ${3:-} == barriers ]];then
        if [[ $policy == recover ]];then
            ln A/first "$base/linked-first"
            flags+=(EXPECT_RECOVERY=1)
        fi
        count=400
        if [[ ${3:-} == notifications && $mode == undo ]];then count=1023;flags+=(NOTIFY_1024=1);fi
        for ((i=1;i<=count;i++));do printf 'payload %d' "$i" >"A/item-$i";done
        deadline=$((110 * (count + 1) / 401 + 10))
        flags+=(LARGE_UNDO=1)
    fi
    if [[ $mode == sleep ]];then
        for i in {1..160};do dd if=/dev/zero of="A/item-$i" bs=1M count=1 status=none;done
        flags+=(SLEEP_TEST=1)
        launch=(bash -c 'export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; unset DBUS_SESSION_BUS_ADDRESS; LD_PRELOAD="$1" exec "$2"' _ "$d/probe.so" "$binary")
    fi
    if [[ $mode == rename-* || $mode == move-* || $mode == cut-* ]];then
        printf 'other data' >A/second
        launch=(python3 -B "$daemon" "$d/probe.so" "$binary")
    fi
    if [[ $mode == restore-* ]];then launch=(python3 -B "$daemon" "$d/probe.so" "$binary");fi
    if [[ $mode == replaced ]];then flags+=(REPLACE_UNDO=1);fi
    if [[ $mode == open || $mode == undo || $mode == replaced ]];then launch=(python3 -B "$daemon" "$d/probe.so" "$binary");fi
    if [[ ${3:-} == slow ]];then
        flags+=(SLOW_DESTINATION="$PWD/B")
        launch=(python3 -B "$daemon" "$d/slow.so:$d/probe.so" "$binary")
    fi
    if [[ ${3:-} == grouped ]];then flags+=(EXPECT_GROUPED=1);fi
    if [[ $mode == spatial ]];then flags+=(SPATIAL_TEST=1);fi
    rc=0
    if [[ ${3:-} == barriers ]];then
        flags+=(F01_EXIT_AFTER_SYNC="$mode" F01_POLICY="$policy")
        launch=(env LD_PRELOAD="$d/sync.so:$d/probe.so" "$binary")
    fi
    timeout "$deadline" env -i HOME="$PWD" XDG_CONFIG_HOME="$base/config" XDG_CACHE_HOME="$base/cache" \
      XDG_DATA_HOME="$base/data" XDG_STATE_HOME="$base/state" XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/run" \
      PATH=/usr/bin LANG=ru_RU.UTF-8 "${platform[@]}" \
      FIXTURE="$base" "${flags[@]}" dbus-run-session -- "${launch[@]}" || rc=$?
    if [[ ${3:-} == barriers ]];then
        expected=86
        if [[ $mode == eio ]];then expected=0;fi
        [[ $rc == "$expected" ]] || { echo "unexpected exit $rc" >&2; exit 1; }
        POLICY=$policy python3 -B "$verify_barrier" "$(dirname "$binary")/hics-fm-cli" "$mode"
        continue
    fi
    if (( rc ));then exit "$rc";fi
    if [[ $mode == rename-* || $mode == move-* || $mode == cut-* || $mode == restore-* ]];then continue;fi
    if [[ ${3:-} == notifications && $mode == undo ]];then
        CHECK_HOME="$base/home" python3 - <<'CHECK1024'
from pathlib import Path
import json, os
home=Path(os.environ["CHECK_HOME"])
a,b=home/"A",home/"B"
original={"first":b"first data",**{f"item-{i}":f"payload {i}".encode() for i in range(1,1024)}}
if {p.name:p.read_bytes() for p in a.iterdir()}!=original or {p.name:p.read_bytes() for p in b.iterdir()}!={"second":b""}:
    raise SystemExit("1024-file Undo did not preserve originals and destination")
events=[json.loads(line) for line in (home.parent/"state/hics-fm/undo.jsonl").read_bytes().splitlines()]
parts=[e for e in events if e["k"]=="copy.part"]
if len(parts)<2 or sum(len(e["entries"]) for e in parts)!=1024:
    raise SystemExit("missing durable 1024-file multipart Undo")
print("PASS confirmed Undo removed 1024 targets and preserved all originals")
CHECK1024
        continue
    fi
    if [[ ${3:-} == slow ]];then python3 -B "$verify_slow" "$base";fi
    if [[ $mode == undo ]];then
        POLICY=$policy python3 - <<'CHECK'
from pathlib import Path
import json, os
a,b=Path("A"),Path("B")
original={"first":b"first data",**{f"item-{i}":f"payload {i}".encode() for i in range(1,401)}}
if {p.name:p.read_bytes() for p in a.iterdir()}!=original or {p.name:p.read_bytes() for p in b.iterdir()}!={"second":b""}:
    raise SystemExit("Undo did not preserve originals and preexisting destination")
events=[json.loads(line) for line in Path("../state/hics-fm/undo.jsonl").read_bytes().splitlines()]
copies=[e["copy"] for e in events if e.get("copy")]
if os.environ["POLICY"]=="recover":
    before=[json.loads(line) for line in Path("../before-undo.jsonl").read_bytes().splitlines()]
    copies=[e["copy"] for e in before if e.get("copy")]
    if [c["strict_durability"] for c in copies] != [True]*64+[False]*337:
        raise SystemExit("declined window did not recover at the next group")
    if not Path("../linked-first").samefile(a/"first"):
        raise SystemExit("source hard link changed")
elif not copies or any(c["strict_durability"] is not (os.environ["POLICY"]=="strict") for c in copies):
    raise SystemExit("wrong grouped durability in retained history")
parts=[e for e in events if e["k"]=="copy.part"]
if len(parts)<2 or sum(len(e["entries"]) for e in parts)!=401:
    raise SystemExit("missing durable multipart Undo")
print("PASS confirmed Undo removed 401 targets and preserved all originals")
CHECK
    elif [[ $mode == replaced ]];then
        cmp A/first B/retained
        printf foreign | cmp - B/first
        echo "PASS refused Undo after destination replacement"
    elif [[ $mode == bench ]];then
        POLICY=$policy python3 - <<'BENCH'
from pathlib import Path
import os
for i in range(5000):
    name="first" if not i else f"item-{i}"
    if os.environ["POLICY"]=="mixed" and i % 2 == 1:
        name += ".KdbX"
    for directory in ("A","B"):
        if (Path(directory)/name).read_bytes()!=i.to_bytes(4,"big")*1024:
            raise SystemExit(f"unexpected contents in {directory}/{name}")
import json
records = [json.loads(line) for line in Path("../state/hics-fm/undo.jsonl").read_bytes().splitlines()]
begins = [row for row in records if row["k"]=="op.begin" and row.get("kind")=="copy"]
# Journal rotation retains a suffix. Every retained intent must agree.
if len(begins)!=500 or len({row["target"] for row in begins})!=len(begins):
    raise SystemExit("missing or duplicate copy intents")
if os.environ["POLICY"]=="mixed" and len({row["target"].endswith(".KdbX") for row in begins})!=2:
    raise SystemExit("mixed sample lost one policy class")
for row in begins:
    strict = os.environ["POLICY"]=="strict" or row["target"].endswith(".KdbX")
    if row["copy"]["strict_durability"] is not strict:
        raise SystemExit("unexpected copy durability")
print("PASS 5000 × 4096 bytes verified")
BENCH
    elif [[ $mode != spatial ]];then
        for entry in A/*;do cmp "$entry" "B/${entry#A/}";done
    else
        python3 - "$base" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1])
if len({int((p/key).read_text()) for key in "ABC"}) != 3:
    raise SystemExit("not three independent processes")
PY
    fi
done
