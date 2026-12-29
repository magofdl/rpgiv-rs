import contextlib
import csv
import io
import tempfile
import unittest
from pathlib import Path

import report


class MatrixTests(unittest.TestCase):
    def test_only_successful_tests_in_the_right_suite_count(self):
        log = r"""
     Running tests\first.rs (target)
test accepted ... ok
test skipped ... ignored
test broken ... FAILED
     Running tests/second.rs (target)
test another ... ok
"""
        self.assertEqual(report.passed_tests(log), {"first::accepted", "second::another"})

    def test_dialect_context_and_stages_are_independent(self):
        rows = report.inventory()
        lines = ["run a::t operation READ", "run a::t operation READ",
                 "check a::t file TEMPLATE", "gap a::t file USROPN",
                 "parse a::t definition TEMPLATE"]
        report.apply(rows, lines, {"a::t"}, set())
        self.assertEqual(report.summary(list(rows.values())),
                         dict(entries=653, parse=2, run=1, check=1, native=0, gap=1))
        self.assertEqual(rows["RPG/400", "operation", "READ"]["run"], [])
        self.assertEqual(rows["ILE RPG", "definition", "TEMPLATE"]["check"], [])

    def test_missing_or_incorrect_binding_fails(self):
        for line in ["run missing operation READ", "run test file UNKNOWN", "bad test file PREFIX"]:
            with self.assertRaises(ValueError):
                report.apply(report.inventory(), [line], {"test"}, set())

    def test_native_case_must_match_the_registered_content(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)
            case = path / "esperado.json"
            case.write_text("{}")
            key = report.digest(path)
            case.write_text('{"changed":true}')
            rows = report.inventory()
            line = f"native {key} file PREFIX"
            report.apply(rows, [line], set(), {report.digest(path)})
            self.assertFalse(rows["ILE RPG", "file", "PREFIX"]["native"])
            report.apply(rows, [line], set(), {key})
            self.assertEqual(rows["ILE RPG", "file", "PREFIX"]["native"], [key])

    def test_check_only_and_unmapped_rows_stay_visible(self):
        rows = report.inventory()
        report.apply(rows, ["check check::x operation READ", "run run::x legacy READ"],
                     {"check::x", "run::x"}, set())
        with tempfile.TemporaryDirectory() as d, contextlib.redirect_stdout(io.StringIO()):
            report.write(list(rows.values()), Path(d), set())
            with (Path(d) / "without-execution.csv").open(encoding="utf8") as stream:
                untested = list(csv.DictReader(stream))
            self.assertEqual(len(untested), 652)
            self.assertEqual([r["dialect"] for r in untested if r["name"] == "READ"], ["ILE RPG"])
            text = (Path(d) / "summary.md").read_text(encoding="utf8")
            self.assertIn("651 entries have no mapped evidence", text)
            self.assertIn("652 entries lack an execution example", text)

    def test_execution_gate_rejects_static_only_rows(self):
        rows = report.inventory()
        for row in rows.values():
            row["run"] = ["sample::ok"]
        report.require_execution(rows)
        key = ("RPG/400", "operation", "READ")
        rows[key]["run"] = []
        rows[key]["check"] = ["sample::check"]
        with self.assertRaisesRegex(ValueError, "RPG/400 / operation / READ"):
            report.require_execution(rows)
