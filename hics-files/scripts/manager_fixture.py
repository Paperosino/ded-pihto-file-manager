"""Exercise the actual exported service on a disposable bus, observing the Qt window."""
import json
from pathlib import Path
import subprocess
import time
import xml.etree.ElementTree as ET

NAME = "org.freedesktop.FileManager1"
OWN = "org.hics.Files"


def run(command, environment, home, output, cli):
    def marker(suffix):
        return Path(str(output) + "." + suffix)

    def invoke(*args, check=True):
        return subprocess.run(args, env=environment, timeout=5, capture_output=True,
                              text=True, check=check)

    def wait(predicate):
        deadline = time.monotonic() + 5
        state = {}
        while time.monotonic() < deadline and app.poll() is None:
            if marker("state").exists():
                state = json.loads(marker("state").read_text())
                if predicate(state):
                    return state
            time.sleep(.025)
        raise RuntimeError(f"FileManager1 state mismatch {state}")

    def call(method, paths, success=True):
        result = invoke("gdbus", "call", "--session", "--dest", NAME,
                        "--object-path", "/org/freedesktop/FileManager1",
                        "--method", NAME + "." + method, repr(paths), "test-launch", check=False)
        if success != (result.returncode == 0) or (not success and "InvalidArgs" not in result.stderr):
            raise RuntimeError((method, result.stderr))

    def submit(method, paths):
        serial = wait(lambda s: not s["busy"])["serial"]
        call(method, paths)
        return wait(lambda s: s["serial"] == serial + 1 and not s["busy"])

    def require(condition, state):
        if not condition:
            raise RuntimeError(f"FileManager1 unexpected result {state}")

    for suffix in ("state", "enter", "next", "escape", "done"):
        marker(suffix).unlink(missing_ok=True)
    output.unlink(missing_ok=True)
    folders = [home / "folder"] + [home.parent / f"group-{i}" for i in range(5)]
    for folder in folders[1:]:
        folder.mkdir()
    child = folders[0] / "other.txt"
    child.write_text("test")
    files = [(home / name).as_uri() for name in ("file10.txt", "file2.txt")]
    bus = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1",
                            "--address=unix:tmpdir=" + str(home.parent)], stdout=subprocess.PIPE,
                           text=True, env=environment)
    app = None
    try:
        address = bus.stdout.readline().strip()
        require(address.startswith("unix:"), address)
        environment["DBUS_SESSION_BUS_ADDRESS"] = address
        require(invoke(cli, "--open", str(home), check=False).returncode == 3, "missing owner accepted")
        # Local and archive requests precede the remote ShowItems frame.
        environment["HICS_VISUAL_MANAGER_SEQUENCE"] = "1"
        app = subprocess.Popen(command, env=environment, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, text=True)
        wait(lambda s: not s["busy"] and s["location"] == str(home))
        for service, path in [(NAME, "/org/freedesktop/FileManager1"), (OWN, "/org/hics/Files")]:
            xml = invoke("gdbus", "introspect", "--session", "--dest", service,
                         "--object-path", path, "--xml").stdout
            methods = ET.fromstring(xml).find(f"interface[@name='{NAME}']")
            require({m.get("name"): [arg.get("type") for arg in m.findall("arg")]
                     for m in methods.findall("method")} ==
                    {name: ["as", "s"] for name in ("ShowItems", "ShowFolders", "ShowItemProperties")}, xml)
        interface = ET.fromstring(xml).find("interface[@name='org.hics.Files.Manager1']")
        require(interface is not None and
                {m.get("name"): [arg.get("type") for arg in m.findall("arg")]
                 for m in interface.findall("method")} ==
                {name: ["as", "s"] for name in ("ShowItems", "ShowFolders", "ShowItemProperties")},xml)
        call("ShowItems", ["bad"], False)
        initial = submit("ShowItems", files + files + [child.as_uri()])
        require(initial["windows"] and set(initial["selected"]) == set(files) and len(initial["tabs"]) == 2, initial)
        marker("next").touch()
        wait(lambda s: s["selected"] == [child.as_uri()])
        # Observe the actual primary window, not just a successful bus reply.
        serial = wait(lambda s: not s["busy"])["serial"]
        invoke(cli, "--open", str(home))
        state = wait(lambda s: s["serial"] == serial + 1 and not s["busy"] and s["location"] == str(home))
        serial = state["serial"]
        invoke(cli, "--select", files[0], str(home / "file2.txt"))
        state = wait(lambda s: s["serial"] == serial + 1 and not s["busy"] and set(s["selected"]) == set(files))
        require(len(state["tabs"]) == 2, state)
        for option, values in [("--open", ["relative"]), ("--open", ["smb://user:pass@host/share"]), ("--open", ["sftp://host/?bad"]), ("--select", files * 26), ("--open", [str(home)] * 6)]:
            require(invoke(cli, option, *values, check=False).returncode == 2, option)
        state = submit("ShowItems", files)
        require(set(state["selected"]) == set(files) and len(state["tabs"]) == 2, state)
        state = submit("ShowItems", [(home / "missing").as_uri()])
        require(state["notice"], state)
        paths = [folder.as_uri() for folder in folders]
        state = submit("ShowFolders", paths)
        require(state["notice"] and len(state["tabs"]) == 6 and
                state["location"] == str(folders[0]) and paths[-1] not in state["tabs"], state)
        state = submit("ShowFolders", paths[:5] + [paths[0]+"/"])
        require(len(state["tabs"]) == 6 and not state["notice"] and state["windows"], state)
        normalized = {path if path.startswith("file:") else Path(path).as_uri() for path in state["tabs"]}
        require(normalized == {home.as_uri(), *paths[:5]}, state)
        second = environment.copy()
        for key in list(second):
            if key.startswith(("HICS_FM_SMOKE", "HICS_VISUAL", "HICS_FM_TEST_","QT_QPA_GENERIC")):
                del second[key]
        subprocess.run([environment.get("HICS_VISUAL_APP", command[0])], env=second,
                       timeout=5, check=True, capture_output=True)
        wait(lambda s: s["serial"] == state["serial"] + 1 and len(s["tabs"]) == 6)
        # A separate process must load its own location without touching the owner.
        own_serial = wait(lambda s:not s["busy"])["serial"]
        extra = str(output) + ".separate"
        for suffix in (".state",".done"):
            Path(extra+suffix).unlink(missing_ok=True)
        other = dict(environment,HICS_FM_SMOKE_OUTPUT=extra)
        with subprocess.Popen([environment.get("HICS_VISUAL_APP", command[0]), "--smoke-test",
                               "--new-window", "--uri", paths[0]], env=other,
                              stdout=subprocess.DEVNULL,stderr=subprocess.PIPE, text=True) as peer:
            try:
                deadline = time.monotonic()+7
                while time.monotonic()<deadline and peer.poll() is None:
                    if Path(extra+".state").exists():
                        snapshot=json.loads(Path(extra+".state").read_text())
                        if not snapshot["busy"] and snapshot["location"]==str(folders[0]):
                            break
                    time.sleep(.025)
                else:
                    raise RuntimeError("separate window failed to load target")
                Path(extra+".done").touch()
                require(peer.wait(timeout=4)==0, "secondary window exit")
            finally:
                if peer.poll() is None:
                    peer.kill()
        require(wait(lambda s:not s["busy"])["serial"]==own_serial,"new window forwarded")
        for option, target in [("--uri",home.as_uri()),("--tab",paths[0]),("--select",files[0])]:
            serial=wait(lambda s:not s["busy"])["serial"]
            subprocess.run([environment.get("HICS_VISUAL_APP", command[0]),option,target],
                           env=second,timeout=5,check=True,capture_output=True)
            actual=wait(lambda s:s["serial"]==serial+1 and not s["busy"])
            if option=="--select":
                require(actual["selected"]==[target],actual)
            else:
                require(Path(actual["location"]).as_uri()==target,actual)
        submit("ShowItemProperties", [files[0]])
        wait(lambda s: s["details"])
        submit("ShowItemProperties", [files[0]])
        marker("escape").touch()
        wait(lambda s: not s["details"])
        submit("ShowItemProperties", files)
        wait(lambda s: s["list"] and output.exists())
        marker("enter").touch()
        wait(lambda s: s["details"] and not s["list"])
        marker("escape").touch()
        wait(lambda s: not s["details"])
        marker("escape").touch()
        wait(lambda s: not s["details"] and not s["list"])
        import zipfile
        bundle = home / "bundle.zip"
        with zipfile.ZipFile(bundle, "w") as archive:
            archive.writestr("member.txt", "archive member")
            archive.writestr("other.txt", "other archive member")
        member = "archive://" + bundle.as_uri()[len("file://"):] + "!/member.txt"
        invoke(cli, "--select", member)
        state = wait(lambda s: member in s["selected"])
        require(member in state["selected"], ("archive selection", member, state))
        other = member.replace("member.txt", "other.txt")
        call("ShowItemProperties", [member, other])
        state = wait(lambda s: s["list"])
        require(state["list"], ("archive properties chooser", state))
        time.sleep(0.5)
        marker("escape").touch()
        wait(lambda s: not s["list"])
        import manager_remote_fixture
        manager_remote_fixture.exercise(submit, marker, wait, require, home.as_uri(), lambda uri: invoke(cli, "--open", uri))
        state = submit("ShowItems", [files[0], "sftp://example.invalid/path"])
        require(files[0] in state["selected"] and state["storage"], ("mixed remote/local ShowItems", state))
        marker("escape").touch()
        wait(lambda s: not s["storage"])
        marker("done").touch()
        stdout, stderr = app.communicate(timeout=5)
        return subprocess.CompletedProcess(command, app.returncode, stdout, stderr)
    finally:
        if app and app.poll() is None:
            app.kill()
        if app and app.returncode != 0:
            print(app.communicate()[1])
        bus.terminate()
        bus.wait(timeout=5)
