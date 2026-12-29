"""In-memory mutations of the real ENG-038 inputs. No checkout writes."""
import argparse
from pathlib import Path
import unittest
from unittest.mock import patch

import eng_038 as guard

ROOT = Path(__file__).resolve().parents[2]


class GuardControls(unittest.TestCase):
    def test_exact_data_contexts(self):
        for name, line in guard._CPP_DATA.items():
            text = (ROOT / 'crates/hics-fm-qt/cpp' / name).read_text()
            self.assertEqual(text.count(line), 1)
            self.assertFalse(guard.raw_cpp_cyrillic(name, line))
            count = 2 if name.endswith('.cpp') else 1
            self.assertEqual(len(guard.raw_cpp_cyrillic("other.cpp", line)), count)
            changed = line.replace("булок", "ошибка").replace("я", "ошибка")
            self.assertEqual(len(guard.raw_cpp_cyrillic(name, changed)), count)
            for _, value in guard.c_like_literals(line):
                if guard.has_cyrillic(value):
                    msg = f'emit error(QStringLiteral("{value}"));'
                    for separator in ("\n", " "):
                        self.assertIn(value, [v for _, v in guard.raw_cpp_cyrillic(
                            name, line + separator + msg)])

    def test_catalog_mutations(self):
        qt = ROOT / 'crates/hics-fm-qt'
        read = guard.read_text
        original = guard.Report()
        guard.check_message_catalog_routing(ROOT, original)
        self.assertEqual(original.passes, 1, original.lines)
        for file, before, after, reason in (
            ('src/model.rs', 'pub(crate) mod codes;', '// pub(crate) mod codes;', 'codes=0 '),
            ('src/model.rs', 'path = "model/codes.rs"', 'path = "stale.rs"', 'codes=0 '),
            ('src/model/codes.rs', '"batch_rename_failed"', '"ошибка"', 'codes_ok=False'),
            ('src/model/codes.rs', '"batch_rename_failed"', '"batch_undo_changed"', 'codes_ok=False'),
            ('src/model/codes.rs', '"batch_rename_failed"', 'OTHER_CONST', 'codes_ok=False'),
            ('src/model/codes.rs', '"batch_rename_failed"', '"new_code"', "missing_codes=['new_code']"),
            ('cpp/messages.cpp', 'if (key == QLatin1String("batch_rename_failed"))',
             '// if (key == QLatin1String("batch_rename_failed"))', "missing_codes=['batch_rename_failed']"),
        ):
            with self.subTest(file=file, after=after):
                target = qt / file
                source = read(target)
                self.assertEqual(source.count(before), 1)
                def mutated(path):
                    return source.replace(before, after) if path == target else read(path)
                result = guard.Report()
                with patch.object(guard, 'read_text', mutated):
                    guard.check_message_catalog_routing(ROOT, result)
                self.assertEqual(result.failures, 1, result.lines)
                self.assertIn(reason, result.lines[0][-1])


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--root', type=Path, required=True)
    ROOT = parser.parse_args().root.resolve()
    unittest.main(argv=['test_eng_038'], verbosity=2)
