"""Mutation checks for acceptance probes. No product claims are changed."""
import json
import os
from pathlib import Path
import tempfile
import unittest

import acceptance as cli
import acceptance_contract as rules
import network_oracle as net
import work_guard as guard


class Oracles(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory(dir=os.getenv("TMPDIR","/var/tmp"))
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)

    def test_ip_and_incomplete_traces(self):
        trace=self.root/"trace"
        trace.write_text("")
        with self.assertRaises(ValueError):
            net.hits(trace)
        trace.write_text('1 execve("fixture", [], 0) = 0\n'
                         '2 sendmmsg(4, [{msg_name={sa_family=AF_INET6, ...}}], ...) = 1\n'
                         '2 sendto(4, "", 3, 0, {sa_family=AF_INET, ...}, 16) = -1\n'
                         '3 write(4<TCP:[127.0.0.1:99]>, "", 1) = 1\n'
                         '4 connect(5, {sa_family=AF_UNIX}, 12) = 0\n')
        self.assertEqual(net.hits(trace),["sendmmsg","sendto","write"])

    def test_zero_exit_cannot_replace_observations(self):
        for stage in ("progress","long-pause","long-cancel","interprogram","ux009-network","wayland","unknown"):
            with self.subTest(stage=stage),self.assertRaises(ValueError):
                cli.audit_script("script:"+stage,"PASS")
        lines=["PASS network controls: TCP, UDP4/6 sendto+sendmsg, UNIX"]+[
            "PASS network session: "+case for case in net.CASES]
        cli.audit_script("script:ux009-network","\n".join(lines))
        for line in lines:
            with self.assertRaises(ValueError):
                cli.audit_script("script:ux009-network","\n".join(x for x in lines if x!=line))
        wayland=["PASS wayland x11-refused","PASS wayland no-session-refused",
                 "PASS wayland labwc policy clipboard+primary",
                 "PASS wayland weston app foreign paste keyboard copy",
                 "PASS wayland weston app foreign paste context cut",
                 "PASS wayland app filename paste route",
                 "PASS wayland hyprland policy clipboard+primary",
                 "PASS wayland acceptance complete"]
        cli.audit_script("script:wayland","\n".join(wayland))
        for line in wayland:
            with self.assertRaises(ValueError):
                cli.audit_script("script:wayland","\n".join(x for x in wayland if x!=line))

    def test_timing_boundary(self):
        def measure(count,gap):
            cli.audit_script("script:progress",f"MEASURE progress cadence: updates={count} max_gap={gap} ms")
        measure(3,100)
        for args in ((2,90),(3,101),(4,0)):
            with self.assertRaises(ValueError):
                measure(*args)

    def test_mandatory_probe_cannot_be_substituted(self):
        matrix={"criteria":[dict(probes=["contrast"],verdict="PASS")]}
        for key,probe in (("REQ-UX-009","ux009-network"),("REQ-OPS-133","progress"),
                          ("REQ-OPS-134","long-cancel"),("REQ-OPS-147","interprogram"),
                          ("REQ-UX-023","wayland")):
            self.assertIn("script:"+probe,rules.plan(key,matrix,[])["stages"])

    def test_auto_checkpoints_are_per_id(self):
        h=guard.History(self.root)
        plans={"A":{"stages":["build"]},"B":{"stages":["build","capture"]}}
        cli.save(self.root/"plan.json",{"plans":plans})
        cli.save(self.root/"steps.json",{"build":{"status":"PASS"},"capture":{"status":"FAIL"}})
        h.report("key",self.root,"fail",list(plans),list(plans))
        rows=[r for r in h.events() if r["kind"]=="auto"]
        self.assertEqual([r["focus"] for r in rows],["A","B"])
        self.assertNotIn("capture",rows[0]["stages"])
        self.assertEqual(rows[1]["stages"]["capture"],"FAIL")

    def test_manual_plan_is_not_guessed(self):
        rows={"REQ-OPS-001":{"status":"partial"}}
        body="Статус — в работе. REQ-OPS-001\nПлан — 1 partial из очереди"
        result=guard.normalize(body,rows,"a"*40)
        self.assertEqual(guard.cohort(result,rows),list(rows))
        self.assertEqual(guard.normalize(result,rows,"a"*40),result)
        with self.assertRaises(ValueError):
            guard.normalize(body.replace("1 partial","2 partial"),rows,"a"*40)


if __name__=="__main__":
    unittest.main()
