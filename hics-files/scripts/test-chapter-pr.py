"""Check the PR routing contract and replay the command with a failing fixture."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from ci_reports import FOLDER, MARKER, render

WORKFLOW = FOLDER / "chapter-pr.yml"
TEXT = WORKFLOW.read_text()


class ChapterPR(unittest.TestCase):
    def contract(self, text):
        self.assertEqual(render(WORKFLOW, text), (text, 1))
        job, _ = text.split(MARKER)
        self.assertEqual(job.split("\n", 1)[1].split("    env:\n")[0], """on:
  pull_request:
permissions:
  contents: read
concurrency:
  group: chapter-pr-${{ github.event.pull_request.number }}
  cancel-in-progress: true
jobs:
  chapter:
    if: vars.HICS_CHAPTER_PR_ENABLED == 'true'
    runs-on:
      group: hics-pr-isolated
      labels: hics-chapter-pr-ephemeral
    timeout-minutes: 180
""")
        self.assertNotRegex(job.lower(), r"secrets|continue-on-error|hics-performance|actions/cache")
        self.assertIn("          persist-credentials: false\n", job)
        self.assertIn("        working-directory: hics-files\n", job)
        self.assertIn("          path: ${{ runner.temp }}/chapter-${{ github.run_id }}-${{ github.run_attempt }}.json\n", job)
        self.assertTrue(job.endswith("          if-no-files-found: error\n"))
        self.assertEqual(job.count("        run: "), 1)

    def test_isolation(self):
        self.contract(TEXT)
        for old, new in (("pull_request:", "pull_request_target:"),
                         ("contents: read", "contents: write"),
                         ("hics-pr-isolated", "default"),
                         ("hics-chapter-pr-ephemeral", "hics-performance"),
                         ("vars.HICS_CHAPTER_PR_ENABLED", "true"),
                         ("persist-credentials: false", "persist-credentials: true"),
                         ("if-no-files-found: error", "if-no-files-found: warn")):
            with self.subTest(old=old), self.assertRaises(AssertionError):
                self.contract(TEXT.replace(old, new, 1))

    def test_command(self):
        command = TEXT.split("        run: ", 1)[1].splitlines()[0]
        with tempfile.TemporaryDirectory(prefix="chapter pr ") as directory:
            root = Path(directory)
            scripts = root / "hics-files/scripts"
            scripts.mkdir(parents=True)
            (scripts / "run-chapter-ci.sh").write_text(
                'test "$#" = 1 || exit 2\nprintf partial > "$1"\nexit 17\n')
            result = subprocess.run(["bash", "-ec", command], cwd=scripts.parent,
                                    env=dict(PATH=os.defpath, RUNNER_TEMP=directory,
                                             GITHUB_RUN_ID="42", GITHUB_RUN_ATTEMPT="3"),
                                    timeout=5)
            self.assertEqual(result.returncode, 17)
            self.assertEqual((root / "chapter-42-3.json").read_text(), "partial")


if __name__ == "__main__":
    unittest.main()
