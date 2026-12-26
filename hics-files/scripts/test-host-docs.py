"""Cross-check exported SDK types against executed doctests, including unstable actions."""
import re
import subprocess
from collections import Counter

from release_contracts import api, require


def exports(surface):
    paths = re.findall(r"^pub (?:struct|trait|enum|union|type) hics_fm_api::([\w:]+)", surface, re.M)
    # Associated types of blanket impls belong to their traits, not to the SDK.
    owners = {p for p in paths if not any(p.startswith(other+"::") for other in paths)}
    names = {path.split("::")[-1] for path in owners}
    require(len(names) == len(owners), "ambiguous public type names")
    return names


def verify(names, log):
    completed = Counter(re.findall(
        r"^test \S+\.rs - (?:\w+::)*(\w+) \(line \d+\) \.\.\. ok$", log, re.M))
    require(names and all(completed[name] for name in names),
            "missing executed type examples: "+str(sorted(names-completed.keys())))
    require("0 failed; 0 ignored" in log, "failed or ignored doctest")


def cargo(*args):
    return subprocess.check_output(["cargo",args[0],"--locked","--offline",*args[1:]],text=True)


if __name__ == "__main__":
    stable, full = exports(api()), exports(api(True))
    require(len(stable) >= 5 and stable < full and len(full-stable) >= 4, "incomplete public inventory")
    for names, flags in [(stable, []), (full, ["--all-features"])]:
        log = cargo("test","-p","hics-fm-api","--doc",*flags)
        print(log)
        verify(names,log)
        for bad in (log.replace(" ... ok"," ... ignored",1),log.replace("0 ignored","1 ignored")):
            try:
                verify(names,bad)
            except ValueError:
                continue
            raise ValueError("incomplete doctest run accepted")
    print("PASS SDK type examples",len(stable),len(full))
    cargo("clippy","-p","hics-fm-api","--all-targets","--all-features","--","-D","warnings")
    print("PASS SDK visibility and documentation lints")
    test = "diagnostics::tests::subscriber_receives_structured_search_warning"
    report = cargo("test","-p","hics-fm-search","--lib",test,"--","--exact")
    require("test "+test+" ... ok" in report and "1 passed; 0 failed" in report, "subscriber missing")
    print("PASS search warning fields")
