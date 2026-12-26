"""Read-only crash report preview. Drive the real menu and the keyboard palette."""
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"scripts"))
from network_oracle import TRACE, hits


def verify(binary, out, locale=None):
    if not out.resolve().is_relative_to("/var/tmp/dpfm") or os.geteuid()==0:
        raise ValueError("private unprivileged disk fixture required")
    out.mkdir(mode=0o700)
    home=out/"home"
    home.mkdir()
    (out/"preferences-fixture").touch()
    (home/"folder").mkdir()
    (home/"file2.txt").touch()
    (home/"file10.txt").touch()
    reports=out/"state/hics-fm/crashes"
    reports.mkdir(parents=True,mode=0o700)
    rust=reports/"last-panic.json"
    native=reports/"last-native.json"
    examples=[
        '{"schema":1,"version":"1.0.2","site_hash":18446744073709551615,"uptime_s":17}',
        '{"schema":1,"version":"1.0.2","signal":"SIGABRT"}',
    ]
    for file,value in zip((rust,native),examples,strict=True):
        file.write_text(json.dumps(json.loads(value)))
        file.chmod(0o600)
    cases = [("menu",locale,False)] if locale else [("menu","ru",False),("keys","en",True),("keys","en",False),("menu","en",True)]
    for route,lang,narrow in cases:
        label=route+"-"+lang
        if route=="keys" and not narrow:
            label="scale-200"
            config=out/"config/hics-fm/config.toml"
            config.parent.mkdir(parents=True,exist_ok=True)
            config.write_text("version = 1\n[a11y]\nui_scale = 200\n")
        if label=="menu-en" and narrow:
            (out/"config/hics-fm/config.toml").write_text("version = 1\n")
            native.unlink()
            rust.write_text('{"extra":"fixture-secret-check"}')
            examples=["Cannot safely display this report.","No report saved."]
        before={p.name:p.read_bytes() for p in reports.iterdir()}
        frame=out/(label+".png")
        env=dict(PATH="/usr/bin",HOME=str(home),XDG_CONFIG_HOME=str(out/"config"),
                 XDG_CACHE_HOME=str(out/"cache"),XDG_STATE_HOME=str(out/"state"),
                 XDG_DATA_HOME=str(out/"data"),TMPDIR=str(out),
                 QT_QPA_PLATFORM="offscreen",QT_QUICK_BACKEND="software",
                 DBUS_SESSION_BUS_ADDRESS="unix:path="+str(out/"absent"),
                 LANG="ru_RU.UTF-8" if lang=="ru" else "en_US.UTF-8",LANGUAGE=lang,
                 HICS_FM_EXPECTED_ROWS="3",HICS_FM_SMOKE_PREFERENCES="reports-"+route,
                 HICS_FM_SMOKE_NARROW=str(int(narrow or label=="scale-200")),HICS_FM_SMOKE_OUTPUT=str(frame),
                 HICS_FM_EXPECT_REPORT_SCALE="200" if label=="scale-200" else "100",
                 rustCrashReport=examples[0],nativeCrashReport=examples[1])
        if locale:
            for k in ("HICS_VISUAL_DIR","HICS_VISUAL_APP"):
                env[k]=os.environ[k]
        trace=out/(label+".trace")
        result=subprocess.run([*TRACE,"-o",trace,binary,"--smoke-test"],env=env,
                              capture_output=True,timeout=25)
        log=result.stdout+result.stderr
        if b"fixture-secret-check" in log or hits(trace):
            raise RuntimeError("report disclosure or network activity")
        trace.unlink()
        (out/(label+".log")).write_bytes(log)
        if (result.returncode or b"PASS private reports" not in log or not frame.is_file()
                or b"hics-fm-qml:" in log or b"ReferenceError:" in log):
            raise RuntimeError(f"viewer failed at {label} ({result.returncode})")
        if before!={p.name:p.read_bytes() for p in reports.iterdir()}:
            raise RuntimeError("preview modified reports")
    from consent import verify_consent
    verify_consent(binary, out / "consent", locale)
    if not locale:
        from qml_inventory import inspect
        if inspect(Path(__file__).resolve().parents[2]/"qml/Hics/Files/TelemetryDialog.qml") != (0,0,0,0):
            raise RuntimeError("telemetry dialog structure or formatting")
        if inspect(Path(__file__).resolve().parents[2]/"qml/Hics/Files/CrashReportsDialog.qml") != (0,0,0,0):
            raise RuntimeError("dialog structure, qmlformat, property types or declaration order")
        print("PASS private report menu, keyboard and rejected content")


if __name__=="__main__":
    import argparse
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",required=True,type=Path)
    parser.add_argument("--output",required=True,type=Path)
    parser.add_argument("--locale",choices=("en","ru"))
    args=parser.parse_args()
    verify(args.binary.resolve(),args.output.resolve(),args.locale)
