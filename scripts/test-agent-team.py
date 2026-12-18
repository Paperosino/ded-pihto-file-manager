"""Offline regression tests. All Git operations use a disposable fixture repository."""
import argparse
import copy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import agent_team as team
import dsh_team

KEY="REQ-OPS-020"
PLAN={"wave":"sample","cases":["VIEWS"],"tasks":[dict(
    role=role,ids=[KEY],files=[path] if path else [],goal="Check the isolated product slice",
    oracle="Observe independent fixture results") for role,path in
    (("engine","crates/core/src/a.rs"),("ui","qml/A.qml"),
     ("tests","crates/core/tests/a.rs"),("audit",None))]}


class Team(unittest.TestCase):
    def test_preset_boundaries(self):
        overlay=dsh_team.overlay()
        self.assertEqual(overlay[0]["config"]["maxActiveSubagents"],4)
        leader,*workers=overlay[-1]["insert"]
        tools=[p["config"] for p in leader["config"]["plugins"] if p["id"].startswith("hics-delegate-")]
        self.assertEqual({t["toolName"] for t in tools},{"team_"+r for r in team.ROLES})
        for tool in tools:
            self.assertEqual((tool["provider"],tool["maxDepth"]),("spawn",1))
        for worker in workers:
            plugins={p["id"]:p for p in worker["config"]["plugins"]}
            self.assertFalse({"tool-bash","tool-subagent","tool-agent-team"} & plugins.keys())
        audit=plugins["tool-fs"]["config"]
        self.assertFalse(audit["write"] or audit["edit"] or audit["applyPatch"])

    def test_contract(self):
        team.validate(PLAN,{KEY})
        for bad in ("../a.rs","docs/implementation/requirements.json","crates/x/build.rs",
                    "crates/../a.rs","scripts/acceptance.py","/tmp/x.rs","crates/core/*.rs"):
            plan=copy.deepcopy(PLAN)
            plan["tasks"][0]["files"]=[bad]
            with self.assertRaises(ValueError):
                team.validate(plan,{KEY})
        for change in (dict(cases=[]),dict(tasks=PLAN["tasks"][:-1]),
                       dict(tasks=PLAN["tasks"]+[PLAN["tasks"][0]])):
            with self.assertRaises(ValueError):
                team.validate(PLAN|change,{KEY})
        plan=copy.deepcopy(PLAN)
        for t in plan["tasks"][:2]:
            t["files"]=["crates/hics-fm-qt/src/model.rs"]
        with self.assertRaisesRegex(ValueError,"overlapping"):
            team.validate(plan,{KEY})

    def test_budget_and_lock(self):
        for fs,disk,ram in (("tmpfs",99,99),("ramfs",99,99),("ext4",1,99),("ext4",99,1)):
            with patch.object(team,"resources",return_value=dict(fs=fs,freeGiB=disk,availableGiB=ram)):
                with self.assertRaises(ValueError):
                    team.budget(Path("."))
        team.disk("/var/tmp")
        with tempfile.TemporaryDirectory(dir="/var/tmp") as tmp:
            with team.lock(Path(tmp)/"lease"):
                with self.assertRaisesRegex(ValueError,"busy"):
                    with team.lock(Path(tmp)/"lease"):
                        self.fail("double lease")

    def test_command_exit_and_exclusive_output(self):
        team.disk("/var/tmp")
        with tempfile.TemporaryDirectory(dir="/var/tmp") as tmp:
            root=Path(tmp)
            with self.assertRaisesRegex(ValueError,"exit 13"):
                team.execute(team.PY+["-c","raise SystemExit(13)"],root,root,{},seconds=10)
            self.assertTrue((root/"0.log").exists())

    def test_fixture_worktrees(self):
        team.disk("/var/tmp")
        with tempfile.TemporaryDirectory(dir="/var/tmp") as tmp:
            repo=Path(tmp)/"main"
            repo.mkdir()
            team.git(repo,"init","-q","-b","main")
            for key,val in (("user.name","fixture"),("user.email","fixture@example.invalid"),
                            ("commit.gpgsign","false"),("core.hooksPath","hics-files/.githooks")):
                team.git(repo,"config",key,val)
            team.git(repo,"commit","-qm","fixture","--allow-empty")
            state=dict(plan=PLAN,base=team.head(repo),branch="main",tip=team.head(repo),
                       dir=tmp,common=str(repo/".git"),lanes=["engine","ui","tests","candidate"],
                       submitted={},merged=[])
            with patch.object(team,"REPO",repo), patch.object(team,"budget",return_value={"jobs":1}):
                team.provision(state,lambda:None)
                for task in PLAN["tasks"][:-1]:
                    role=task["role"]
                    path=team.lane(state,role)/"hics-files"/task["files"][0]
                    path.parent.mkdir(parents=True)
                    path.write_text("test\n")
                    forbidden=path.parent/"other.txt"
                    forbidden.write_text("intrusion")
                    with self.assertRaisesRegex(ValueError,"out-of-scope"):
                        team.check_changes(state,role)
                    forbidden.unlink()
                    team.submit(state,role)
                candidate=team.collect(state,lambda:None)
                team.pulse(state)
                self.assertEqual(len(state["pulse"]),3)
                args=argparse.Namespace(reviewed=state["tip"],apply=True,findings="independent fixture examined on candidate")
                with self.assertRaisesRegex(ValueError,"verified"):
                    team.integrate(state,args)
                state["verified"]=state["tip"]
                path=team.lane(state,"engine")/"hics-files/crates/core/src/a.rs"
                path.write_text("revised\n")
                team.submit(state,"engine")
                self.assertNotIn("verified",state)
                team.collect(state,lambda:None)
                state["verified"]=state["tip"]
                with self.assertRaisesRegex(ValueError,"verified"):
                    team.integrate(state,args)
                args.reviewed=state["tip"]
                with self.assertRaisesRegex(ValueError,"unintegrated"):
                    team.cleanup(state,lambda:None)
                with self.assertRaisesRegex(ValueError,"auditor verdict"):
                    team.integrate(state,args)
                state["audit"]=dict(sha=state["tip"],verdict="pass")
                run=Path(tmp)/"evidence"
                frame=run/"visual/VIEWS/frames/test.png"
                frame.parent.mkdir(parents=True)
                frame.write_bytes(b"fixture")
                from acceptance import sha
                state["evidence"]=str(run)
                team.save(run/"review.json",{"VIEWS":dict(path="VIEWS/frames/test.png",png=sha(frame),
                                                          observation="Synthetic case with reviewed geometry")})
                team.save(run/"frames.json",team.read(run/"review.json"))
                (repo/"unrelated").write_text("active developer")
                with self.assertRaisesRegex(ValueError,"dirty"):
                    team.integrate(state,args)
                (repo/"unrelated").unlink()
                team.integrate(state,args)
                self.assertEqual(team.head(repo),team.head(candidate))
                team.cleanup(state,lambda:None)
                self.assertTrue(state["closed"])
                self.assertEqual(team.git(repo,"worktree","list","--porcelain").count("worktree "),1)


if __name__=="__main__":
    unittest.main()
