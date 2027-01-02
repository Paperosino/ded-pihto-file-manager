#!/usr/bin/env python3
"""Check all release blockers without reading GitHub or publishing a release."""
import unittest
import release_ticket as gate

SHA = "1" * 40
URL = "https://qa.invalid/report/1"


def complete():
    body = gate.template().split("---\n")[-1]
    return (body.replace("Коммит: SHA", f"Коммит: {SHA}").replace("[ ]", "[x]")
            .replace("→ URL", "→ " + URL).replace("=TODO", "=PASS"))


class ReleaseTicket(unittest.TestCase):
    def test_versioned_template(self):
        self.assertEqual(gate.TEMPLATE.read_text(), gate.template())
        self.assertTrue(list(gate.errors(gate.template(), SHA)))
        self.assertEqual(list(gate.errors(complete(), SHA)), [])
        self.assertTrue(list(gate.errors(complete(), "2" * 40)))

    def test_every_check_is_mandatory(self):
        for number, label in gate.criteria():
            with self.subTest(number=number):
                line = f"- [x] {label} → {URL}"
                for replacement in ["", line + "\n" + line, line.replace("[x]", "[ ]"),
                                    line.replace(URL, "URL"), line.replace(URL, "file:///private")]:
                    self.assertTrue(list(gate.errors(complete().replace(line, replacement), SHA)), replacement)

    def test_deprecation_policy_is_mandatory(self):
        line = f"- [x] {gate.DEPRECATION} → {URL}"
        self.assertIn(line, complete())
        for replacement in ["", line.replace("[x]", "[ ]"),
                            line.replace(URL, "file:///private")]:
            self.assertTrue(list(gate.errors(complete().replace(line, replacement), SHA)),
                            replacement)
        self.assertEqual(list(gate.errors(complete(), SHA)), [])

    def test_t4(self):
        for fs in gate.MANDATORY + gate.OPTIONAL:
            with self.subTest(fs=fs):
                for value in ["SKIP", "SKIP( )", "FAIL", ""]:
                    self.assertTrue(list(gate.errors(complete().replace(f"{fs}=PASS", f"{fs}={value}"), SHA)))
                body = complete().replace(f"{fs}=PASS", f"{fs}=SKIP(no fixture)")
                self.assertEqual(bool(list(gate.errors(body, SHA))), fs in gate.MANDATORY)

    def test_orca_and_release_build(self):
        for value in ["Без визуального контроля", "release-сборке", "зеркальными панелями"]:
            self.assertTrue(list(gate.errors(complete().replace(value, "—"), SHA)), value)


if __name__ == "__main__":
    unittest.main()
