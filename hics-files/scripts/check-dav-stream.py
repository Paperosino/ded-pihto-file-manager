"""Measure the standalone Linux libtest process, excluding Cargo and the GUI."""
import json
import os
import subprocess


def main():
    build = subprocess.run(
        ["cargo", "test", "-p", "hics-fm-storage", "--lib", "--no-run",
         "--locked", "--offline", "--message-format=json"],
        check=True, capture_output=True, text=True,
    )
    binaries = [
        event["executable"] for event in map(json.loads, build.stdout.splitlines())
        if event.get("executable") and event["target"]["name"] == "hics_fm_storage"
    ]
    binary, = binaries
    name = "native::dav::tests::large_stream"
    with subprocess.Popen(
        [binary, "--exact", name], stdout=subprocess.PIPE,
        env=dict(os.environ, HICS_DAV_STRESS="1"),
    ) as child:
        output = child.stdout.read().decode()
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode or "1 passed" not in output:
            raise SystemExit(output)
    print(f"200 MiB / 6400 DAV resources, peak RSS {usage.ru_maxrss} KiB")
    if usage.ru_maxrss > 16 * 1024:
        raise SystemExit("REQ-NET-040 exceeded 16 MiB")


if __name__ == "__main__":
    main()
