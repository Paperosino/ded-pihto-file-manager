"""Exercise the release gate against disposable, full Git histories."""
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
import release_policy as policy


def rejected(call, fragment):
    try:
        call()
    except ValueError as exc:
        policy.require(fragment in str(exc), f"unexpected refusal: {exc}")
    else:
        raise AssertionError(f"accepted invalid {fragment}")


def run(root, *args):
    return subprocess.check_output(args,cwd=root,text=True).strip()


def history(root):
    def git(*args):
        return run(root, "git", *args)

    def commit(subject):
        git("add", ".")
        git("commit","-qm",subject)
        return git("rev-parse","HEAD")

    def snapshot(v, section="Fixed", api="a"):
        (root/"Cargo.toml").write_text(f'[workspace.package]\nversion="{v}"\n')
        (root/"Cargo.lock").write_text(f'[[package]]\nname="app"\nversion="{v}"\n')
        (root/"CHANGELOG.md").write_text(
            f"## {v}\nReleased: 2026-12-21\n### {section}\n"
            "- Keep the selected folder after reload. [#8](https://qa.invalid/files/issues/8)\n")
        report = {key:f"https://qa.invalid/{v}/{key}" for key in
                  ("public_api_diff","change_review","english_review")}
        report.update(version=v,contracts={"api":api,"plugins":"p","config":"c"})
        (root/"docs/release-contract.json").write_text(json.dumps(report))

    def verify():
        sha=git("rev-parse","HEAD")
        git("update-ref","refs/remotes/origin/"+branch,sha)
        return policy.gate(root,branch,sha,git("rev-parse","main"))

    def freeze(series):
        git("tag","freeze/"+series)
        return "release/"+series


    git("config","user.name","QA")
    git("config","user.email","qa@example.invalid")
    git("config","commit.gpgsign","false")
    (root/"docs/migrations").mkdir(parents=True)
    snapshot("1.0.0")
    base=commit("feat: introduce folders")
    git("tag","v1.0.0")
    branch=freeze("1.0")
    snapshot("1.0.1")
    change=commit("fix: restore navigation")
    git("switch","-qc",branch,base)
    git("cherry-pick","-x",change)
    policy.require(verify()=="1.0.1","valid backport")
    git("update-ref","refs/remotes/origin/main",change)
    def backport_push(expected):
        hook=subprocess.run([ROOT/".githooks/pre-push"],cwd=root,text=True,capture_output=True,
            input=f"HEAD {git('rev-parse','HEAD')} refs/heads/{branch} {base}\n")
        policy.require((hook.returncode==0)==expected, "release push mismatch: "+hook.stderr)
    backport_push(True)
    good=git("rev-parse","HEAD")
    rejected(lambda:policy.gate(root,"main",good,change),"branch")
    rejected(lambda:policy.gate(root,branch,base,change),"moved")
    (root/"unexpected").write_text("different patch")
    git("add",".")
    git("commit","--amend","--no-edit","-q")
    rejected(verify,"changed cherry-pick")
    backport_push(False)
    (root/"unexpected").write_text("new feature")
    commit("feat: extend listing")
    rejected(verify,"forbidden")
    git("switch","-q","main")
    commit_no_pick = root/"contents"
    commit_no_pick.write_text("direct fix")
    commit("fix: update list")
    rejected(verify,"provenance")
    print("PASS release freeze and provenance")

    # Each new freeze below is a separate hypothetical release based on the same tag.
    def trial(v,section,subject,error=None,api="a",dependency=False,guide=False):
        nonlocal branch
        git("switch","--detach","-q",base)
        snapshot(v,section,api)
        if dependency:
            with (root/"Cargo.lock").open("a") as out:
                out.write('[[package]]\nname="unexpected"\nversion="1.0.0"\n')
        if guide:
            (root/"docs/migrations"/(v+".md")).write_text(
                "## Before\nUse the original folder selector.\n## After\nUse the new selector.\n"
                "## Migration\nReplace the old selector with the named folder constructor.\n")
        head=commit(subject)
        git("branch","-f","main",head)
        series=v.rsplit(".",1)[0]
        # Independent test histories use private freeze refs only.
        git("update-ref","refs/tags/freeze/"+series,head)
        branch="release/"+series
        if error:
            rejected(verify,error)
        else:
            policy.require(verify()==v,"wrong version")

    trial("1.1.0","Added","feat: expose selection")
    trial("1.0.1","Added","feat: expose selection","increment")
    trial("1.0.1","Fixed","fix: correct naming","increment","b")
    trial("2.0.0","Fixed","fix!: change API","migration","b")
    trial("2.0.0","Fixed","fix!: change API",api="b",guide=True)
    print("PASS release version and migration")
    trial("1.0.1","Fixed","refactor: move classes","scope")
    trial("1.0.1","Fixed","fix: restore naming","dependencies",dependency=True)
    print("PASS release hotfix scope")


def workflows():
    folder=ROOT.parent/".github/workflows"
    ticket=(folder/"release-ticket.yml").read_text()
    policy.require("scripts/release_policy.py" in ticket and
                   ticket.count("candidate: ${{ needs.trusted-ref.outputs.candidate }}")==2
                   and '--commit "$CANDIDATE"' in ticket, "candidate not bound to ticket")
    for name in ("workspace-acceptance","files-acceptance-evidence"):
        workflow=(folder/(name+".yml")).read_text()
        policy.require("ref: ${{ inputs.candidate ||" in workflow,"candidate not checked out")
    policy.require("flags+=(--release)" in (folder/"workspace-acceptance.yml").read_text(),
                   "no release build")
    print("PASS release workflow candidate binding")


def api():
    v=policy.workspace(ROOT)
    policy.require(bool(v),"missing version")
    target=Path(os.environ.get("CARGO_TARGET_DIR",ROOT/"target"))
    for enabled in (True,False):
        flags=["--features","unstable"] if enabled else ["--no-default-features"]
        run(ROOT,"cargo","doc","--no-deps","--locked","--offline","-p","hics-fm-api",*flags)
        index=(target/"doc/hics_fm_api/index.html").read_text()
        policy.require(('href="unstable/index.html"' in index)==enabled,"wrong API visibility")
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as d:
        path=Path(d)
        names=["core","vfs","ops","meta","search","storage","api","index","config","trash"]
        (path/"Cargo.toml").write_text('[workspace]\nresolver="3"\nmembers='+json.dumps(names)+
            '\n[workspace.package]\nversion="1.0.0"\n')
        for name in names:
            crate=path/name
            (crate/"src").mkdir(parents=True)
            (crate/"src/lib.rs").touch()
            (crate/"Cargo.toml").write_text(f'[package]\nname="hics-fm-{name}"\nversion.workspace=true\n')
        run(path,"cargo","generate-lockfile","--offline")
        policy.workspace(path)
        manifest=path/"trash/Cargo.toml"
        manifest.write_text(manifest.read_text().replace("version.workspace=true",'version="0.9.9"'))
        run(path,"cargo","generate-lockfile","--offline")
        rejected(lambda:policy.workspace(path),"drift")
    print("PASS release versioned workspace and unstable opt-in")


def notes():
    text="## 1.0.1\nReleased: 2026-12-21\n### Fixed\n- Restore selection. [#1](https://qa.invalid/issues/1)\n"
    for old,new,problem in [("2026-12-21","invalid","date"),("issues","files","link"),("issues/1","issues/2","link"),
                            ("Fixed","Other","section"),("Restore selection","Выбор","English")]:
        rejected(lambda:policy.notes(text.replace(old,new),"1.0.1",set()),problem)
    rejected(lambda:policy.notes(text,"1.0.1",{"restore selection"}),"copied")
    print("PASS release dated English notes and issues")


def push():
    for ref,old,new,allowed in [("v1.0.1","0","2",True),("v1.0.0","1","0",False),
                                ("hics-files-v1.0.0","1","2",False),("freeze/1.0","1","2",False)]:
        result=subprocess.run([ROOT/".githooks/pre-push"],cwd=ROOT,text=True,
            input=f"refs/tags/{ref} {new*40} refs/tags/{ref} {old*40}\n",capture_output=True)
        policy.require(result.returncode==0 if allowed else
                       result.returncode!=0 and "immutable" in result.stderr,"tag push policy")
    print("PASS release immutable tags and corrective tag")


if __name__=="__main__":
    for key in list(os.environ):
        if key.startswith("GIT_"):
            del os.environ[key]
    os.environ.update(GIT_CONFIG_GLOBAL=os.devnull,GIT_CONFIG_NOSYSTEM="1")
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as d:
        sub=Path(d)/"hics-files"
        sub.mkdir()
        run(Path(d),"git","init","-q","-b","main")
        history(sub)
    notes()
    push()
    api()
    workflows()
