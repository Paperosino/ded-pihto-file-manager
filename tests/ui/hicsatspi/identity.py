"""One private bus and one launched HICS window for each input group."""
import re


def suite_for(case):
    if case == "M-10":
        return "grid"
    if case.startswith("M-") or case in ("K-01", "K-11", "K-12"):
        return "controls"
    return "keys"


def check_window(identity, pid):
    if type(identity) is not dict or set(identity) != {"pid", "bus", "frame"}:
        raise ValueError("invalid AT-SPI window identity")
    if type(pid) is not int or pid <= 0 or type(identity["pid"]) is not int or identity["pid"] != pid:
        raise ValueError("AT-SPI PID differs from launched application")
    if not re.fullmatch(r":[0-9]+\.[0-9]+", identity["bus"]):
        raise ValueError("invalid accessibility bus owner")
    if not re.fullmatch(r"/org/a11y/atspi/accessible/[0-9]+", identity["frame"]):
        raise ValueError("invalid AT-SPI frame path")


def check_launch(launch, identity, suite, run_id, digest):
    if type(launch) is not dict:
        raise ValueError("missing launch")
    check_window(identity, launch.get("launched_pid"))
    if launch.get("app_sha256") != digest:
        raise ValueError("app_sha256 changed since launch")
    if launch != dict(suite=suite, run_id=run_id, app_sha256=digest, launched_pid=identity["pid"],
                      window=identity):
        raise ValueError("record does not belong to this launch and window")
