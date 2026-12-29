"""Build an evidence matrix from fresh Rust test results. Python 3.10+."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
STAGES = ("parse", "run", "check", "native", "gap")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def inventory():
    with (HERE / "inventory.csv").open(encoding="utf8", newline="") as source:
        rows = list(csv.DictReader(source))
    by_id = {}
    for row in rows:
        key = (row["dialect"], row["category"], row["name"])
        require(key not in by_id and all(key), f"Invalid or duplicate entry {key}")
        by_id[key] = dict(row, **{s: [] for s in STAGES})
    require(len(by_id) == 653, "Review denominator changes before updating the baseline")
    return by_id


def cargo(args, **env):
    command = ["cargo", "test", "--locked", "--color", "never", *args]
    result = subprocess.run(command, cwd=ROOT, env={**os.environ, **env},
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            encoding="utf8", errors="replace")
    if result.returncode:
        sys.stderr.write(result.stdout[-6000:])
        raise SystemExit(result.returncode)
    return result.stdout


def passed_tests(log):
    suite = None
    passed = set()
    for line in log.splitlines():
        if line.strip().startswith("Running "):
            match = re.match(r"Running tests[/\\](\w+)\.rs ", line.strip())
            suite = match[1] if match else None
        match = re.fullmatch(r"test ([\w:]+) \.\.\. ok", line)
        if suite and match:
            passed.add(f"{suite}::{match[1]}")
    return passed


def digest(case):
    # Bind expected results to the exact synthetic sources and catalogs.
    h = hashlib.sha256()
    for file in sorted(p for p in case.rglob("*") if p.is_file()):
        require(not file.is_symlink(), "Unexpected symbolic link")
        for part in (file.relative_to(case).as_posix().encode(), file.read_bytes()):
            h.update(len(part).to_bytes(8, "big"))
            h.update(part)
    return h.hexdigest()


def verify_bundle(folder):
    cases = sorted(p.parent for p in folder.glob("*/esperado.json"))
    require(cases, "No evidence cases")
    ids = {digest(p) for p in cases}
    log = cargo(["--test", "native_evidence", "--", "--ignored", "--exact",
                 "native_check_bundle", "--nocapture"], RPGIV_NATIVE_CASES=str(folder))
    require(len(re.findall(r"^passed ", log, re.M)) == len(cases)
            and "test native_check_bundle ... ok" in log, "Incomplete native comparison")
    require(ids == {digest(p) for p in cases}, "Evidence changed while checking")
    return ids


def apply(rows, lines, passed, native):
    for line in lines:
        if not line.strip() or line.startswith("#"):
            continue
        stage, test, category, *names = line.split()
        require(stage in STAGES and names, f"Invalid binding {line}")
        if stage == "native":
            require(re.fullmatch("[0-9a-f]{64}", test), "Invalid case digest")
        else:
            require(test in passed, f"Missing successful test {test}")
        dialect = "RPG/400" if category == "legacy" else "ILE RPG"
        for name in names:
            key = (dialect, "operation" if category == "legacy" else category, name)
            require(key in rows, f"Unknown feature {key}")
            if stage == "native" and test not in native:
                continue
            row = rows[key]
            for column in (("parse", "run") if stage == "run" else (stage,)):
                if test not in row[column]:
                    row[column].append(test)


def summary(rows):
    return {"entries": len(rows), **{s: sum(bool(r[s]) for r in rows) for s in STAGES}}


def write(rows, output, native):
    groups = {"All": rows}
    for row in rows:
        for key in (row["dialect"], row["dialect"] + " / " + row["category"]):
            groups.setdefault(key, []).append(row)
    totals = {k: summary(v) for k, v in groups.items()}
    registered = {test for r in rows for test in r["native"]}
    require(native == registered, "Unmapped native case. Review the bundle and register its digest")
    missing = sum(not any(r[s] for s in STAGES) for r in rows)
    no_run = [row for row in rows if not row["run"]]
    data = {"without_execution": len(no_run), "native_cases": len(native), "unmapped": missing, "summary": totals, "features": rows}
    (output / "matrix.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
    with (output / "matrix.csv").open("w", encoding="utf8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0], lineterminator="\n")
        writer.writeheader()
        for row in rows:
            writer.writerow({k: " ".join(v) if isinstance(v, list) else v for k, v in row.items()})
    with (output / "without-execution.csv").open("w", encoding="utf8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0], lineterminator="\n")
        writer.writeheader()
        for row in no_run:
            writer.writerow({k: " ".join(v) if isinstance(v, list) else v for k, v in row.items()})
    lines = ["# RPG evidence by inventory entry", "",
             "Counts indicate at least one mapped passing example. Blank evidence means unverified.",
             f"{missing} entries have no mapped evidence in this run.",
             f"{len(no_run)} entries lack an execution example. See `without-execution.csv`.",
             "Static diagnostics and migration warnings do not establish runtime support.",
             f"Replayed {len(native)} listing-derived cases. Native comparisons cover diagnostics or layouts only.",
             "", "| Group | Entries | Parsed | Executed | Static checks | IBM i comparison | Explicit gap tests |",
             "|---|---:|---:|---:|---:|---:|---:|"]
    for key, group in totals.items():
        n = group["entries"]
        cells = ["not run" if s == "native" and not native else
                 f"{group[s]} ({100*group[s]/n:.1f}%)" for s in STAGES]
        lines.append(" | ".join(["| " + key, str(n), *cells]) + " |")
    report = "\n".join(lines) + "\n"
    (output / "summary.md").write_text(report, encoding="utf8")
    print(report)


def require_execution(rows):
    missing = [" / ".join(key) for key, row in rows.items() if not row["run"]]
    require(not missing, "Missing execution examples for " + ", ".join(missing))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, action="append", default=[])
    parser.add_argument("--out", type=Path, default=ROOT / "target" / "compatibility")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    rows = inventory()
    passed = passed_tests(cargo(["--tests", "--", "--format", "pretty"]))
    native = set()
    for folder in args.bundle:
        native.update(verify_bundle(folder.resolve()))
    lines = (HERE / "evidence.txt").read_text(encoding="utf8").splitlines()
    apply(rows, lines, passed, native)
    write(list(rows.values()), args.out, native)
    require_execution(rows)


if __name__ == "__main__":
    main()
