"""Stop only our private Qt child after a real background checkpoint."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def main(binary, directory):
    profile = Path(directory).resolve()
    home = profile / "home"
    for folder in ("run", "config", "home/A", "home/B"):
        (profile / folder).mkdir(parents=True, mode=0o700)
    for folder in ("A", "B"):
        (home / folder / "name.txt").touch()
    env = dict(HOME=str(home), D=str(profile), PATH="/usr/bin", LANG="ru_RU.UTF-8",
               XDG_CONFIG_HOME=str(profile / "config"), XDG_RUNTIME_DIR=str(profile / "run"),
               TMPDIR=str(profile / "run"), QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
               LD_PRELOAD=str(profile.parent / "tabs/probe.so"))
    config = profile / "config/hics-fm/views.json"
    a, b = (home / "A").as_uri(), (home / "B").as_uri()
    with subprocess.Popen([binary], cwd=home, env=dict(env, WAIT_CHECKPOINT="1")) as child:
        try:
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                if child.poll() is not None:
                    raise RuntimeError(f"premature exit {child.returncode}")
                if config.exists():
                    session = json.loads(config.read_bytes()).get("paneSession", {})
                    views = session.get("tab_views", [])
                    if (session.get("primary") == a and session.get("tabs") == [3, [home.as_uri(), a, b, a]]
                            and len(views) == 4 and views[1] == ["icons", 4] and views[3] == ["list", 1]):
                        break
                time.sleep(0.05)
            else:
                raise TimeoutError("no complete four-tab checkpoint")
        finally:
            child.kill()
            child.wait(timeout=5)
        if child.returncode != -9:
            raise RuntimeError("child did not exit via SIGKILL")
    result = subprocess.run([binary, "--new-window"], cwd=home, env=dict(env, RESTART="1"),
                            timeout=20, check=True, stdout=subprocess.PIPE, text=True)
    if "PASS folder-state tabs restored" not in result.stdout.splitlines():
        raise RuntimeError("missing first-instance restart result")
    print("PASS folder-state checkpoint restored")


if __name__ == "__main__":
    main(*sys.argv[1:])
