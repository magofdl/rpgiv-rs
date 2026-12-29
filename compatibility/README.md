# RPG compatibility evidence

Run from the repository root with Python 3.10+ and the stable Rust toolchain.

```sh
python3 compatibility/report.py
```

On Windows use `py -3 compatibility/report.py`. Cargo uses the lockfile. Set
`CARGO_NET_OFFLINE=true` after caching dependencies for an offline run.

Open `target/compatibility/summary.md` for the totals, `matrix.csv` to filter the
inventory or `matrix.json` for automation. Use `--out PATH` to keep snapshots
separate. The GitHub Actions workflow runs without external bundles and saves
these files as a commit-specific artifact. A failed test or unresolved binding
fails the job. Only use results from a successful invocation.

## Read the numbers

The denominator is 653 inventory entries. A key consists of dialect, category
and spelling. For example, file TEMPLATE and definition TEMPLATE count
separately. One passing example is enough to count an entry once per column.

| Column | Evidence required |
|---|---|
| parse | A mapped acceptance test or execution test passed |
| run | A mapped test exercised a scenario with expected behavior |
| check | A mapped static diagnostic or control test passed |
| native | The checker matched a registered synthetic listing-derived case in this run |
| gap | A mapped test reproduced a specific limitation |

The columns overlap. An entry can have both passing scenarios and known gaps.
A blank means no mapped evidence in this run. It says nothing about whether
the code implements the feature. These metrics do not measure branch coverage,
all syntax variants, native execution parity or production readiness. SQL, DDS
and operating system services need separate inventories. No comparison with
other interpreters is implied.

## Add evidence

1. Write an independent synthetic test in `tests/`. Assert output, changed
   state, effects or a precise diagnostic. Include negative and boundary cases.
2. Add a line to [evidence.txt](evidence.txt) using the integration test filename
   without its extension and the exact test name. Use `legacy` for RPG/400
   operations. Only map behavior exercised by the test.
3. Run the report and inspect the row. Run
   `python3 -m unittest discover -s compatibility` to test the reporter.

For example, `run functions::quotient function %DIV` credits the quotient
test after Cargo reports success. The mappings are reviewed manually and
refreshed automatically from test results. Revisit them when test intent
changes. A deleted, ignored or renamed test cannot silently keep its credit.
When implementing a known gap, replace the rejection assertion with a positive
test and update the gap binding.

## Replay local IBM i evidence

```sh
python3 compatibility/report.py --bundle /path/to/cases --bundle /path/to/more-cases
```

Each bundle follows the [native evidence test format](../docs/compile-checks.md#optional-comparison-with-native-evidence).
Only supply trusted synthetic inputs. No IBM i connection is made. The runner
checks unit names, primary diagnostics and named storage views. Secondary
messages may be omitted. It does not compare native execution traces or
severity. A successful case only credits the mapped feature contexts.

Register new cases after checking their expected results against native
evidence. Run the following from the repository root with the path to one
case directory containing `esperado.json`.

```sh
python3 -c "from compatibility.report import digest, Path; import sys; print(digest(Path(sys.argv[1])))" /path/to/case
```

Add `native DIGEST category NAME` to the mapping. The digest covers relative
filenames and contents, including expected results. An unregistered or
changed case fails the report. Keep external files outside the repository.
Without bundles the native column is unmeasured.

## Inventory provenance

[Inventory](inventory.csv) records printed page references from the project's
existing audit of the [ILE RPG 7.5 reference](https://www.ibm.com/docs/es/ssw_ibm_i_75/pdf/sc092508.pdf),
[7.6 reference](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf)
and [RPG/400 V3 reference, chapter 11](https://www.beersville.co.uk/ibm/RPG400ReferenceV3.pdf#page=19).
The ILE set has 559 entries including selected special values. The RPG/400
set has 94 operations and families. A family such as CABxx counts once.
Changes to the inventory size require an explicit denominator review.
