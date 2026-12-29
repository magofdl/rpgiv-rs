# rpgiv-rs

**Test RPG III and RPG IV business logic locally before you change it.** This Rust library and CLI support a subset of RPG III (RPG/400) and fixed-form, free-form, and mixed RPG IV. You can repeat a test without connecting to an IBM i server or changing live records.

[Install the CLI on Windows, Linux or macOS](#install-the-cli) · [Download a release](https://github.com/magofdl/rpgiv-rs/releases/latest)

## Local candidate 0.1.7-rc.1

Build this candidate with `cargo build --release --locked`. The release links below still refer to stable builds.

- [SQL cursors](#sql-cursors) now expose recoverable errors through SQLCODE and SQLSTATE. Check both after each statement. A normal return can include handled SQL errors. JSON `null`, zero and blanks are distinct.
- Reports include diagnostic counts and an ordered `diagnostic_trace`. Each pair gives the number of preceding effects and the diagnostic. Two runs can differ even if the final values and counts agree.
- Use signed `INT(5)` for two-byte indicators. [The combined regression](tests/unified.rs) passes a file by reference, fetches a null, sends a message and resumes both cursors.
- Static checks distinguish `SND-MSG` from subtraction and trace argument types through arrays and nested data structures. [Catalog approval](docs/catalog-approval.md) still rejects embedded SQL. Local execution provides scenario evidence only.
- Rust callers constructing SQL syntax trees or matching public enums should review the new typed SQL targets and field variants. JSON fixture readers accept nullable table cells.

## What's new in [v0.1.6](https://github.com/magofdl/rpgiv-rs/releases/tag/v0.1.6)

- **Test file handling across procedures.** Define a qualified input file with `TEMPLATE`, create an instance with `LIKEFILE`, and pass it to a procedure. Check that the caller's next read continues from the same cursor. Use `EXTFILE` to select the input table and `RENAME` to change the record format name.
- **Check record layouts and data transfers.** Exercise `ALIAS`, `PREFIX` and `EXTFLD` on external data structures, compile-time arrays, wide character fields and binary numeric formats.
- **Replay device and procedure behavior.** Test printer output, scripted workstation input, file errors and local transactions. Use an opaque fixture ID to test `%THIS` in an RPG callback without starting a JVM.
- **Catch migration errors earlier.** [Check source units](#check-complete-units-before-compiling-on-ibm-i) for declaration, binding and dependency issues. Rust library users should review public enum and file specification changes before upgrading.

### What the compatibility numbers mean

**All 653 inventory entries have at least one passing local execution example** across 559 ILE RPG entries and 94 RPG/400 entries. A test can exercise several entries. The [compatibility report](compatibility/README.md) fails if any entry loses its last passing example. Run `python3 compatibility/report.py` from the repository root to generate the Markdown, CSV and JSON results.

> [!IMPORTANT]
> **100% refers to inventory entries with examples.** It does not measure every operand combination, [branch coverage in your program](#measure-branch-coverage) or equivalence with IBM i. A separate comparison used 29 synthetic cases derived from IBM i listings to check selected diagnostics and layouts. [See what still needs an IBM i server](#local-interpreter-or-ibm-i-server).

### Try a migration comparison

**Migrating an Edit File program to free-form ILE RPG?** [Replay a scripted editing session](#replaying-edit-file-sessions) against both versions. Check which rows changed, in what order, and whether exiting with F03 left the other rows untouched. RPG III support is experimental.

In the inventory example below, both programs display `1`, `8`, and `19`. The comparison also checks that each program updates bin 2 in area A to a quantity of 8. A rewrite that displays the right quantity but updates a different bin would fail this comparison.

```sh
cargo run --locked -- diff examples/keyed-fixed.rpgle examples/keyed.rpgle examples/keyed.json
```

## Generate tests for your own RPG program

Use `verify` to generate inputs from a JSON plan. You can check one program against a business rule or compare two implementations. You do not need to write Rust. To have an AI assistant create and run plans, give it the [test prompt](docs/ai-test-prompt.md), your scenario, and the [plan schema](verify.schema.json). Both are available offline with `verify --prompt` and `verify --schema`.

From the repository root, try a single program, a migration, and a cancellation rule.

```sh
cargo run --locked -- verify examples/paint.rpg examples/paint.verify.json
cargo run --locked -- verify examples/edit-scan.rpg3 examples/edit-scan.rpgle examples/scan.verify.json --cases 1000 --seed 42
cargo run --locked -- verify examples/edit-cycle.rpg3 examples/edit-cycle.rpgle examples/cancel.verify.json
```

Each command prints a JSON summary with `"passed":true` on success. The [paint plan](examples/paint.verify.json) varies the entry parameter and injected call response. The [scan plan](examples/scan.verify.json) varies the number of rows and each quantity independently. The [cancel plan](examples/cancel.verify.json) checks that F03 produces neither an update nor a deletion.

### Generate synthetic DDS, stubs and a spy trace

Start with a supported RPG III or RPG IV entry point. The generator inspects the parsed program, fills gaps in its inputs, runs it locally and records what happened. It uses the same rules for your program and the examples. Choose a **new directory** for each scenario.

```sh
cargo run --locked -- verify --generate examples/edit-panel.rpg3 target/panel-demo --rows 3
cargo run --locked -- verify examples/edit-panel.rpg3 target/panel-demo/plan.json --coverage
cargo run --locked -- verify examples/edit-panel.rpg3 examples/edit-panel.rpgle target/panel-demo/plan.json --coverage
```

The default session loads three rows and presses F03. This exercises the exit path. To test editing, supply a sequence of screen events such as the one in [edit-panel.json](examples/edit-panel.json). Try `--rows 0` and `--rows 1` in separate directories for empty and single-row cases.

| Local artifact | What to review |
| --- | --- |
| `fixture.json` | Inferred record layouts, logical display DDS, rows, context, feedback and stubs. A default call stub preserves arguments and supplies zero for a required return. |
| `spy.json` | The final run's ordered effects, including actual call arguments, screen events and record changes, observed fields and any error. |
| `plan.json` | A replay check for successful execution, exact effects and any observed fields. Keep it next to the fixture. |
| `coverage.json` | Branch outcomes reached in the final run. |
| `manifest.json` | Dependency inventory, assumptions, attempts, linked module paths and execution status. |

**A snapshot can preserve a bug.** Review the trace and add independent business assertions before using it as a migration baseline. For property tests, start with `verify --init target/panel-demo/fixture.json` and vary inputs with explicit rules instead of expecting every case to produce the same trace. Keep generated files private. They may contain supplied source members, identifiers, arguments and data.

Use `--fixture FILE` to preserve known inputs, including empty tables and explicit call responses. Use `--format FILE=RECORD` to resolve an ambiguous disk format, `--rows 0..100` for generated tables and `--key ENTER` or `--key F01` through `F24` for generated displays. Supply real source dependencies locally. Repeat `--module` on replay. Supplied members are saved in the fixture.

```sh
cargo run --locked -- verify --generate examples/keyed.rpgle target/key-demo --fixture examples/keyed.json
cargo run --locked -- verify --generate examples/driver.rpgle target/link-demo --member LAB/SRC,API=examples/interface.rpgleinc --module examples/service.rpgle
cargo run --locked -- verify examples/driver.rpgle target/link-demo/plan.json --module examples/service.rpgle
```

In Rust, call `program.generate(serde_json::json!({}), &rpgiv_rs::GenerateOptions::default())?` on a parsed or linked program. Inspect `spy.error` before using the returned fixture.

**Inference limits.** Field ownership, lengths, precision, key order and SQL columns are provisional. Unqualified fields can be assigned to the first inferred file and keys can repeat. Supply layouts for ambiguous files, complex SQL or multiple workstations and subfiles. Dynamic dependencies can remain unresolved. Generation allows up to 64 inferred schemas, 256 fields per generated layout, 32,768 generated table cells and 64 attempts to supply missing display or feedback events. Each attempt starts fresh with normal execution limits. A runtime failure exits with code 1 and leaves a diagnostic draft whose plan still requires success. Setup errors exit with code 2. Existing directories are never overwritten.

### Discover dependencies before running a program

Run discovery once with just the source, then supply a fixture to check which inputs are present. The first example intentionally exits with code 1 because it needs an entry parameter and a call response. The second exits with code 0.

```sh
cargo run --locked -- verify --discover examples/paint.rpg
cargo run --locked -- verify --discover examples/paint.rpg examples/paint.json
cargo run --locked -- verify --discover examples/edit-cycle.rpg3 examples/edit-cycle.json
```

The JSON inventory comes from static analysis. Discovery never runs the RPG code or contacts an IBM i server. Treat the output as private because it contains identifiers and literal context keys.

- `dependencies` groups references by input type. `missing` lists absent inputs, such as `context/ENTRY:SHADE` and `calls/TINT`. These labels describe fixture entries. They are not JSON Pointers.
- `operations` lists file and screen actions. `keys` preserves DDS key order. Supply physical layouts in `members["DDS:NAME"]` or `dds`, and display formats under `workstations`. `response_slots` lists possible positional outputs and required scalar returns. Use field suffixes for structure responses.
- When `parsed` is false, provide the missing copy members in `members` and repeat discovery. The interpreter follows nested includes in memory. Missing members prevent a complete parse.
- Review `unresolved` even on exit 0. Computed context keys and indirect calls can depend on runtime values. Static analysis includes references in unexecuted branches. SQL table discovery recognizes common FROM, JOIN and CTE patterns and can miss unusual nesting or alias scopes. A present fixture entry alone cannot establish that the values, layout or sequence of events are correct.

### Measure branch coverage

```sh
cargo run --locked -- verify examples/edit-scan.rpg3 examples/edit-scan.rpgle examples/scan.verify.json --cases 1000 --seed 42 --min-coverage 100
```

Use `--coverage` to report results without enforcing a threshold. Use `--min-coverage N` to require an integer percentage from 0 to 100 on **each** source. The scan example exercises four outcomes per program. The loop reads a row or reaches the end, and the quantity is either below 20 or at least 20.

Look at `coverage.left.branches` and, for comparisons, `coverage.right.branches`. A zero in `true_hits` or `false_hits` identifies an outcome to target with new inputs. Each entry includes a one-based statement ID and interpreter line number after member expansion. Multiple decisions can share a line. `covered` counts distinct outcomes reached across generated cases, including the first failing case. Shrink attempts are excluded. A threshold failure alone has no single counterexample to save.

The interpreter counts IF, DOW, DOU, FOR and MONITOR decisions, including those generated by lowering fixed-form conditions and SELECT. FOR combines the initial and subsequent range checks. A true `monitor_error` means the handler ran, and false means control reached ON-ERROR normally. Early exits can skip a decision. Unexecuted decisions stay in the denominator. Programs without decisions have a null percentage and pass the coverage gate. This metric excludes individual Boolean operands, SQL internals and implicit runtime checks. Even full branch coverage requires independent assertions to check correctness.

In Rust, call `discover(source, legacy, &fixture)` for the source inventory or `program.dependencies(&fixture)` after parsing or linking. Create a collector with `let mut coverage = program.coverage();`, call `coverage.run(&fixture)` for each scenario, then read `coverage.report()`. Each run starts with fresh program state. Create another collector to reset counters.

### Create a plan and replay a failure

Start with an existing [fixture](examples/keyed.json). Choose a new filename for the redirected output.

```sh
cargo run --locked -- verify --init examples/keyed.json > target/my-plan.json
cargo run --locked -- verify examples/edit-scan.rpg3 examples/edit-scan.rpgle target/my-plan.json --save target/failure.json
```

The starter plan embeds the fixture. It varies the lengths of nonempty tables unless the fixture scripts a workstation session. Review those choices if your inputs depend on each other. Add your own rules. The CLI never infers a business rule from a program's output.

On failure, the CLI tries up to 256 simplifications. It retains a case that fails the same check with the same runtime errors. The result may still contain unnecessary inputs. The optional `--save` file contains the reduced fixture and checks. It is created only on failure and never overwrites an existing file. Replay it with the same sources.

```sh
cargo run --locked -- verify examples/edit-scan.rpg3 examples/edit-scan.rpgle target/failure.json
```

Keep plans, reports, and saved failures local when inputs are private. They can contain member source, record values, and external responses.

### Plan reference

```json
{
  "fixture": "paint.json",
  "seed": 42,
  "cases": 100,
  "vary": {
    "/calls/TINT/$1": {"choose": ["sky", "ivy", "sun"]}
  },
  "expect": {
    "/observed/SHADE": {"from": "/calls/TINT/$1"}
  },
  "forbid": ["update", "delete"]
}
```

- `fixture` accepts a fixture object or a filename relative to the plan. Put this example next to [paint.json](examples/paint.json). The interpreter parses the sources once and starts each execution with fresh state. In `verify`, both `.rpg` and `.rpg3` select RPG III. Other extensions select RPG IV.
- `vary` maps existing fixture fields to generators using JSON Pointer paths. Array indices start at zero. Escape a slash as `~1` and a tilde as `~0`. Use one `/*/` to vary each array item independently. The limit is 1,024 expanded paths. Keep schemas and source members fixed.
- `{"integer":[-5,10]}` samples inclusive bounds. `{"decimal":{"min":-125,"max":450,"scale":2}}` samples from -1.25 through 4.50 in cents. Both produce strings. Use `{"choose":[""," ","A"]}` for exact alternatives or choose complete JSON objects or arrays for related inputs. `{"prefix":[0,3]}` keeps the first zero to three items of an existing array after varying its fields.
- `expect` checks exact JSON values at report paths, including spaces. A single `from` key references a generated input. Put final fields in the fixture's `observe` list. Use a separate plan with an explicit `"/error"` string to test an expected failure. Otherwise any runtime error fails verification, including identical errors on both sides.
- `forbid` rejects any listed effect type. A workstation WRITE is also a write. With two sources the CLI also compares ordered effects, observed values, and errors. With one source and no assertions it checks only for successful execution.
- The default seed is 1. The default case count is 100 with generators and 1 without them. Override these with `--seed` and `--cases` (1 to 100,000). Cases can repeat. Use dedicated fixed plans for boundaries you must exercise. A seed reproduces the sequence with the same plan, sources and tool version.
- Exit codes are 0 for success, 1 for a counterexample, insufficient coverage or missing dependencies, and 2 for a setup or file error. Require exit 0 for the scenario job. A passing scenario cannot approve a migration.

## Require catalog evidence for migration approval

**Unreleased.** Build from this branch to use `rpgiv approve SNAPSHOT REFERENCE.json`. A stale file description can hide a type error even when every local test passes. The [catalog approval guide](docs/catalog-approval.md) shows how to pin an independent IBM i extraction in CI, check every unit and copy, and try the [synthetic example](examples/approval).

Only `approve` can report local catalog approval. Require its exit code 0 and `approved: true` for the same inputs you test. Treat `check`, `diff`, generated fixtures and `verify` as separate evidence. Keep native compilation and behavior validation as separate requirements.

## Check complete units before compiling on IBM i

`check` reads every unit of a directory with its copies and reports declaration, `TEMPLATE`, `USROPN`, `EXTNAME` and host variable errors that would stop the compiler. It can then launch your local trial. The report separates errors, incomplete checks and the trial result.

```sh
cargo run --locked -- check examples/check/before --catalog examples/check/catalog
rpgiv check sources --report check.json -- python3 run_trial.py new-output
```

It does not replace the IBM i compiler. See [rules, exit codes, Windows use, limits and sources](docs/compile-checks.md).

## When to use it

- **Understand an unfamiliar program.** Run it with a small JSON test scenario (a *fixture*). Change one input at a time and inspect displayed values, selected fields, writes, external calls, sends, and errors. The report does not trace every instruction or read.
- **Check an RPG rewrite.** Use `diff` to run two RPG sources independently against the same fixture. Compare ordered effects, selected final fields, and runtime errors. Try the [fixed-form](examples/keyed-fixed.rpgle) and [free-form](examples/keyed.rpgle) inventory examples with the [same input rows](examples/keyed.json).
- **Catch regressions in CI.** Replay empty tables, duplicate keys, decimal boundaries, and denied operations on each change. Use `run` to check expected results and `diff` to detect changes between versions. If success is required, also check that both reports have `error: null`.
- **Test a migration to another language.** Save the RPG report as a reference for each scenario. Run the Java, Kotlin, C#, or Rust implementation separately with equivalent inputs. Supply your own adapter to compare its results and side effects with the JSON report. This also works for AI-assisted rewrites. The CLI itself only runs RPG.

## Migrating RPG III to free-form ILE RPG

Use the experimental RPG/400 reader for **file processing and scripted workstation interactions**. Save an ASCII export with its original columns and the extension `.rpg3`. This selects RPG III for either side of `diff` and for `run`. Other extensions keep the RPG IV parser for those commands. To execute an RPG III source with its existing filename, use `run-rpg3`. Supply DDS formats and sample rows in the same JSON fixture as the rewrite.

```sh
cargo run --locked -- run examples/edit-key.rpg3 examples/keyed.json
cargo run --locked -- convert-rpg3 examples/edit-key.rpg3 > draft.rpgle
cargo run --locked -- diff examples/edit-key.rpg3 examples/edit-key.rpgle examples/keyed.json
cargo run --locked -- diff examples/edit-scan.rpg3 examples/edit-scan.rpgle examples/keyed.json
```

- [Keyed edit](examples/edit-key.rpg3) finds bin A/2 with a composite key and updates its quantity to 8. If the key is missing, it skips the update. Compare the [handwritten rewrite](examples/edit-key.rpgle).
- [Sequential edit](examples/edit-scan.rpg3) increments only quantities below 20. The [free-form version](examples/edit-scan.rpgle) updates A/2 and A/10 in order and leaves B/1 unchanged.

`convert-rpg3` writes a review draft to standard output. Choose a new destination file. The converter moves declarations to the top and drops original comments and sequence numbers. **Review every `r3` statement in the draft.** These are interpreter extensions for operations such as branches, storage transfers, and host inputs. Replace them with suitable ILE RPG before compiling on IBM i. A draft can contain original identifiers and literals. Keep it with the source. In Rust, use `convert_rpg3(source)` for text or `parse_rpg3(source)` for a runnable program. Runtime errors refer to the original cards. Both APIs share the same translation, so comparing a draft with its own input cannot independently validate the migration. Check expected records, compare against a separately written implementation, and compile and test on IBM i.

The reader supports externally described full-procedural DISK files (input or update), KLIST/KFLD, CHAIN (including N), SETLL, SETGT, READ, READP, READE, UPDAT, numeric result declarations, basic arithmetic, fixed-width MOVE/MOVEL with optional padding, indicators, IFxx, DOWxx, DOUxx, subroutines, and display output. It reads C factors in columns 18–27 and 33–42, opcodes in 28–32, results in 43–48, attributes in 49–53, and resulting indicators in 54–59. Keep tabs out of fixed columns.

### Testing an RPG III call without a server

Run the [paint example](examples/paint.rpg) with its [local responses](examples/paint.json).

```sh
cargo run --locked -- run-rpg3 examples/paint.rpg examples/paint.json
```

The entry parameter `SHADE` starts as `red`. The program passes it to a simulated `TINT` call. The response writes `sky` into the first parameter by reference. The report records the original argument, displays `sky`, and shows the final value of `SHADE`. Change `calls.TINT.$1` to test a different response.

| RPG III input | How to provide it |
| --- | --- |
| `*ENTRY PLIST` and `PARM` | Set `context["ENTRY:FIELD"]` for each entry field. Use uppercase names or the aliases shown in the draft. |
| Literal `CALL` with consecutive `PARM` cards | Set `calls.PROGRAM` to an object with `$1`, `$2`, etc. Use an empty object for a call with no changes. Factor 2 initializes the parameter before the call. Factor 1 receives its value on success. |
| `DEFN *NAMVAR` and `IN` | Set `context["DTAARA:AREA"]` to the simulated data area contents. `IN *NAMVAR` reads all areas defined so far. |
| External program status DS | Provide its layout in `members["DDS:FORMAT"]` and a `context["PSDS:FIELD"]` value for each subfield. File feedback uses the separate `feedback` map. |
| `TIME` and `*DATE` | Set `context.TIME` to six digits such as `"093015"` and `date` to `"2026-05-20"`. Date order follows the supported H option (M, D or Y), defaulting to M. For character targets wider than eight bytes, MOVE places the eight digits on the right and MOVEL on the left. Both preserve the other bytes. |

Missing responses and layouts stop execution. Simulate permission errors through `deny`. A supported operation with a low error indicator can handle a denied operation. Execution limits still stop the program.

### Replaying Edit File sessions

Use scripted sessions to check which records an operator would change during a migration. Start with the [RPG III editor](examples/edit-panel.rpg3), its [independent free-form rewrite](examples/edit-panel.rpgle), and the [scenario](examples/edit-panel.json).

```sh
cargo run --locked -- inspect-rpg3 examples/edit-panel.rpg3
cargo run --locked -- run examples/edit-panel.rpg3 examples/edit-panel.json
cargo run --locked -- diff examples/edit-panel.rpg3 examples/edit-panel.rpgle examples/edit-panel.json
cargo run --locked -- diff examples/edit-cycle.rpg3 examples/edit-cycle.rpgle examples/edit-cycle.json
```

The inspector reports `"parses": true` for the sample. The next command runs the original editor. For each comparison, check that `equal` is `true` and both `left.error` and `right.error` are `null`.

In the panel session, F06 submits changes to rows 3 and 1. READC returns them in ascending record number order. Check that bin A/2 becomes 9 and B/1 becomes 40, while A/10 stays unchanged. F03 exits. Change the quantities under `workstations.PANEL.events[0].changes` to try another case. Each run starts from the original rows. The [cycle example](examples/edit-cycle.rpg3) updates one record and skips the next on F03. The [editor tests](tests/editor.rs) assert the ordered results and exercise invalid edits and permissions.

#### Reproduce a competing edit

Use [the confirmation test](tests/concurrency.rs) as a working example. Run `cargo test --locked --test concurrency`. The program saves a packed image, accepts an edit, then rereads the row after confirmation. The tests check the saved bytes, the decision to update or reject, and the next read through a separate cursor.

- To share changes, add `"read_views":{"SCAN":"BINS"}` at the fixture root. Declare a keyed input file and a keyed update file with identical field layouts, key lists and initial rows. Use separate record format names. This adapter supports the same ordering only.
- Add `"concurrent":{"file":"BINS","row":1,"fields":{"QTY":"8"}}` to the confirmation event to simulate another writer before control returns from EXFMT. Use `"concurrent":{"file":"BINS","row":1,"delete":true}` for a disappearance. Rows are one-based in current key order. The adapter rejects key changes and files with a pending updatable record. The injected action changes memory and does not count as a program write.
- A subfile with indicator-conditioned `SFLNXTCHG` (or `"next_changed":"41"` in its format) queues marked rows for READC when the control format is next written. SFLCLR removes pending rows.
- For a separate read-only lookup, `"chain_formats":{"BYQTY":{"file":"BINS","keys":["AREA","QTY"]}}` defines a full-key CHAIN on an input-only keyed file. It scans in primary order, uses the first match and leaves the cursor in place. It cannot target a linked view.

These scripts exercise application decisions at specific input events. Use IBM i to test real locks, transaction isolation and concurrent jobs.

#### Adapting the scenario to your program

1. Preserve the source columns and use the `.rpg3` extension for the legacy program. Run `inspect-rpg3` to identify unsupported cards before preparing a full scenario.
2. Put the record definitions under `members` (for example, `DDS:BINS`) and synthetic starting rows under `tables`. Add any required copy members and scripted file feedback under `members` and `feedback`, respectively.
3. Supply the display file layout and an ordered list of key presses under `workstations`. For example, this entry in `PANEL.events` submits a quantity of 9 for the first subfile row.

   ```json
   {"format": "LIST", "key": "F06", "changes": {"1": {"QTY": "9"}}}
   ```

4. Include an exit event such as `{"format":"LIST","key":"F03"}`. Define expected updates independently, including records that must stay unchanged. Run both versions with the same fixture and inspect their `effects` arrays.

#### Supported behavior and limits

- Declare `dcl-f panel workstn sfile(rows:rrn);` or use the supported fixed F form. Supply display DDS in `workstations.PANEL.dds` or describe the logical formats in `formats`. Each EXFMT consumes a scripted event with a format, a key (ENTER or F01–F24), optional input fields and optional changed rows. CA keys cannot submit edits. The simulation records screen effects and supports subfile WRITE, CHAIN by relative record number, UPDATE, READC and SFLCLR.
- The display subset includes SFL, SFLCTL, CA/CF keys and field usage. SFLPAG and SFLSIZ are validated as metadata. SFLDSP and SFLDSPCTL do not render anything. There is no 5250 terminal, interactive keyboard, pagination or full DDS validation.
- Multiple logical DISK files can share an unqualified field when its original name, DDS type, length and decimal scale match. Packed and zoned disk fields are distinct. A successful read replaces the shared value, including across external structures with different field offsets. Cursors and status remain independent. Tables and changes are separate unless the fixture explicitly links compatible files through `read_views`. Use an input rename for separate storage. RPG III calculation result columns can repeat a compatible external type through the generated `r3 result` extension. Ordinary duplicate declarations still fail.
- The RPG III cycle subset handles one primary IP or UP DISK file, an optional record indicator and a detail update with an optional indicator. Input specifications can rename fields of a declared disk format. Keep the original DDS column names in table rows and expected writes. Complex I/O specifications, control breaks and jumps between routines remain unsupported.
- Local TAG/GOTO and CABxx branches can target a labeled ENDSR. CASxx invokes the first matching subroutine. The reader also handles SR markers, continued indicator conditions, guarded blocks, counted DO, DO *HIVAL and program exit through RETRN.
- The [RPG III tests](tests/legacy.rs) cover COMP, MOVEA transfers between character fields and numbered indicators, constant array subscripts, CAT, SUBST, DEFN *LIKE and DIV followed by MVR. The remainder uses the quotient after assignment to its declared scale. Numeric transfers use the synthetic ASCII layout. Supported operations cover specific operand forms. A successful inspection does not establish whole-program compatibility.
- Global positional structures support byte offsets for CHAR, packed and zoned views. RPG III external structures use DDS field types. Explicit RPG III I ranges without a storage marker use CHAR or zoned fields. A character write may temporarily leave spaces in a numeric view. Reading that number fails until all digits are present. An external RPG III data structure can overlay fields from its own open disk file or compatible display fields. Supply status values through `PSDS:<field>` in the fixture context. The file and its record format share a cursor and status flags. One compile-time character array or an alternating pair can load from trailing data. Supported national characters in local identifiers receive aliases in the draft. Review those mappings against external names.
- Provide /COPY and /INCLUDE members in the fixture's `members` map. Pass the fixture after the source to `convert-rpg3`, or use `parse_rpg3_with_members` and `convert_rpg3_with_members` in Rust. Diagnostics refer to expanded lines. Source expansion never reads members from disk.

`inspect-rpg3 FILE` checks the unexpanded source and prints aggregate JSON without source text or names. Exit code 2 indicates a failed parse. Rejected card counts can include cascading errors. A successful parse still requires the relevant file layouts, scripted responses and expected outcomes to validate behavior. Verify the real screens and file cycle on IBM i.

## Local interpreter or IBM i server?

| What you need to check | What rpgiv-rs can do locally | What to verify on IBM i |
| --- | --- | --- |
| Program logic | Execute supported statements, decimal calculations, and linked RPG source modules. | Compile the original sources and verify compiler options, precision rules, and runtime behavior. |
| Files and SQL | Read and update in-memory records, use synthetic DDS layouts, and run supported read-only queries against snapshots. Complex queries use SQLite. | Check Db2 for i semantics, persistent updates, transactions, locking, and concurrent jobs. |
| Edit File sessions | Replay scripted keys and subfile changes, then compare screen events and disk updates. | Check the actual 5250 display, keyboard handling, paging, DDS rules, and complete record cycle. |
| External dependencies | Supply deterministic call responses, dates, context, and simulated permission failures. | Exercise deployed programs, service programs, library lists, object authorities, and real integrations. |
| Record interchange | Check packed BCD, byte offsets, image copies and shared fields. | Check actual packed and zoned bytes, CCSIDs, and EBCDIC conversion. |
| Deployment and performance | Run repeatable local tests and measure the interpreter itself. | Validate deployment, job behavior, throughput, and resource use under representative workloads. |

> [!WARNING]
> **A matching diff is evidence for one scenario only.** Both programs can fail in the same way or differ on an untested branch. This experimental interpreter cannot certify IBM i compatibility or production readiness. Verify critical cases on the target server before deployment. See [current limitations](#current-limitations-and-ibm-i-compatibility).

Use trusted inputs locally. When contributing examples or fixtures to this public repository, use synthetic data and leave out proprietary source code.

## Install the CLI

Choose your operating system and CPU below, then verify the archive against [SHA256SUMS](https://github.com/magofdl/rpgiv-rs/releases/download/v0.1.6/SHA256SUMS). The CLI includes SQLite and runs offline without Rust, Python or an IBM i connection.

| Platform | v0.1.6 download |
| --- | --- |
| Windows x64 | [rpgiv-windows-x64.zip](https://github.com/magofdl/rpgiv-rs/releases/download/v0.1.6/rpgiv-windows-x64.zip) |
| Linux x86_64 | [rpgiv-linux-x64.tar.gz](https://github.com/magofdl/rpgiv-rs/releases/download/v0.1.6/rpgiv-linux-x64.tar.gz) |
| Linux aarch64 | [rpgiv-linux-arm64.tar.gz](https://github.com/magofdl/rpgiv-rs/releases/download/v0.1.6/rpgiv-linux-arm64.tar.gz) |
| macOS Intel | [rpgiv-macos-x64.tar.gz](https://github.com/magofdl/rpgiv-rs/releases/download/v0.1.6/rpgiv-macos-x64.tar.gz) |
| macOS Apple Silicon | [rpgiv-macos-arm64.tar.gz](https://github.com/magofdl/rpgiv-rs/releases/download/v0.1.6/rpgiv-macos-arm64.tar.gz) |

All five targets passed [native build and package tests](https://github.com/magofdl/rpgiv-rs/actions/runs/52455993834) and [upgrade and rollback tests](https://github.com/magofdl/rpgiv-rs/actions/runs/52456826609) from v0.1.5 to v0.1.6 and back. For an existing portable installation, see [update instructions](#update-an-existing-installation). For other versions, use the archive and checksum file from the same [release](https://github.com/magofdl/rpgiv-rs/releases).

On Windows, open PowerShell in the download directory. Check the hash before extracting into a fresh directory.

```powershell
$file = "rpgiv-windows-x64.zip"
$hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content SHA256SUMS) -notcontains "$hash  $file") { throw "Checksum mismatch" }
Expand-Archive $file -DestinationPath rpgiv-cli
cd rpgiv-cli
.\rpgiv.exe --version
.\rpgiv.exe run examples/price.rpgle
```

On Linux or macOS, check your CPU with `uname -m`. Change the filename below to match your download. Use `sha256sum` instead of `shasum -a 256` on Linux if needed.

```sh
file=rpgiv-macos-arm64.tar.gz
shasum -a 256 "$file" | grep -Fx -f SHA256SUMS &&
  mkdir rpgiv-cli && tar -xzf "$file" -C rpgiv-cli &&
  cd rpgiv-cli && ./rpgiv --version && ./rpgiv run examples/price.rpgle
```

The example displays `0.3` in JSON. Add the extracted directory to your user PATH to run `rpgiv` from anywhere. Run `rpgiv --help` or `rpgiv verify --help`. To uninstall a portable copy, remove its PATH entry and extracted directory after saving your own files. Archives include three examples. Clone the repository for the full example suite and development commands below.

These builds have no publisher certificate or Apple notarization. Follow your organization's software policy. If a download is blocked, build from reviewed source. Use a private directory for generated data. On Windows permissions are inherited from the parent directory.

### Update an existing installation

For a portable installation in a writable directory, close any running jobs and use these commands from a terminal.

```sh
rpgiv update --check
rpgiv update
rpgiv --version
```

Only an explicit update or check contacts GitHub. The updater selects the latest stable release, skips equal or older versions, checks SHA-256 against the same release, and runs the candidate with `--version` before replacing the executable. It keeps one previous executable beside it. Run `rpgiv update --rollback` to restore that copy offline. This consumes the backup. Programs, fixtures, examples and PATH stay in place. Restart any long-lived editor sessions after upgrading.

**Coming from v0.1.2 or earlier?** Those binaries have no update command. Windows users on v0.1.3 who encounter a missing Get-FileHash command can also use the standalone script from v0.1.4 or later. Download the matching standalone script from a release that includes it, verify its SHA-256 against that release's `SHA256SUMS`, then run it once from the download directory. It updates the portable executable on PATH. Use the same script with `--rollback` if needed.

- Windows x64 (PowerShell) — `./update.ps1` or `./update.ps1 -Mode '--rollback'`. Follow local script execution policy.
- macOS or Linux (x64 or ARM64) — `sh update.sh` or `sh update.sh --rollback`. Requires curl, tar, standard shell utilities and shasum or sha256sum.

Use a trusted, user-owned installation directory. Reserve the adjacent `.previous` file (Windows uses `.previous.exe` and `.retired.exe`) for the updater. Checksums detect corrupt downloads. They do not authenticate a compromised release. Use your original package manager for managed installations.

#### Manual update and troubleshooting

Run `rpgiv --version` and locate the command with `Get-Command rpgiv -All` in PowerShell or `type -a rpgiv` in Bash or Zsh. Close tools running the CLI. Keep your own programs and fixtures outside the installation directory.

For a portable install, download the matching archive and `SHA256SUMS` from the [new release](https://github.com/magofdl/rpgiv-rs/releases/latest). Follow the checksum and extraction steps above in a **new directory**. Test the extracted executable there before replacing the old `rpgiv.exe` or `rpgiv`. Keep a backup for rollback. If you keep the same executable path, PATH and editor settings can stay unchanged. Open a fresh terminal and check `rpgiv --version` and the resolved path again. Rerun a known scenario before switching your team.

For a source install, check out the desired release tag in a clean clone and run `cargo install --locked --path . --force`. For a package manager install, use its matching manifest or formula from the new release. These local manifests do not automatically track releases.

### Optional package managers

Release assets include local manifests. Verify their checksums before use. These commands use the downloaded manifests directly, without a central catalog listing.

- **Scoop** on Windows — `scoop install .\rpgiv.json`.
- **WinGet** on Windows — `winget install --manifest .\magofdl.rpgiv.yaml` where local manifests are permitted.
- **Homebrew** on macOS or Linux — create a local tap with `brew tap-new local/rpgiv`, copy the formula with `cp rpgiv.rb "$(brew --repository local/rpgiv)/Formula/"`, then run `brew install local/rpgiv/rpgiv`.

### Build from source

Install [stable Rust and Cargo](https://rust-lang.org/tools/install/). Windows needs the Visual Studio C++ build tools with MSVC and a Windows SDK. On Ubuntu or Debian install `build-essential`. On macOS run `xcode-select --install`. From the repository root run `cargo install --locked --path .` and ensure Cargo's bin directory is on PATH. Run `cargo uninstall rpgiv-rs` to remove it.

## Quick start

Use stable Rust and Cargo (tested with Rust 1.96.0) and a C compiler for the bundled SQLite library. Run these commands from the repository root.

```sh
cargo build --release --locked
./target/release/rpgiv run examples/price.rpgle
./target/release/rpgiv diff examples/fixed.rpgle examples/mixed.rpgle
./target/release/rpgiv run examples/rows.rpgle examples/fixture.json
```

The first program displays `0.3`. The `diff` command compares two implementations of the same calculation. The final example reads two items, requests a rate for each, writes amounts of `1.25` and `2.40`, and records a send to the `demo` channel.

| Command | Output and exit status |
| --- | --- |
| `rpgiv verify --generate SOURCE NEW_DIRECTORY` | [Generate synthetic inputs and a replayable spy trace](#generate-synthetic-dds-stubs-and-a-spy-trace). |
| `rpgiv verify --discover SOURCE [FIXTURE.json]` | [Inspect dependencies](#discover-dependencies-before-running-a-program) without executing the program. |
| `rpgiv verify SOURCE [OTHER] PLAN.json --coverage` | [Measure branch coverage](#measure-branch-coverage) per source. |
| `rpgiv verify SOURCE [OTHER] PLAN.json` | [Generated tests and assertions](#generate-tests-for-your-own-rpg-program). Run `rpgiv verify --help` for options. |
| `rpgiv inspect-rpg3 SOURCE` | JSON source inventory without execution. Exits with 0 if the unexpanded source parses or 2 on failure. |
| `rpgiv run-rpg3 SOURCE [fixture.json]` | Runs the RPG III reader regardless of file extension. Exits with 0 on success or 2 on failure. |
| `rpgiv convert-rpg3 SOURCE [fixture.json]` | Free-form review draft on standard output. Exits with 0 on success or 2 on failure. |
| `rpgiv run SOURCE [fixture.json]` | A JSON report. Exits with 0 on success or 2 on failure. |
| `rpgiv diff LEFT RIGHT [fixture.json]` | Both reports and an `equal` flag. Exits with 0 for a match, including identical runtime errors, or 1 for a difference. Usage, file, JSON, and parse errors prevent comparison and exit with 2. Diagnostics go to stderr. |

`effects` lists displays, workstation input, subfile changes, external calls, row writes, updates, deletes, and sends in execution order. Duplicates, whitespace, values, and field names matter. Key order within a row does not. `first_effect_difference` counts all event types starting at 1. It is `null` when the event streams match, even if an error or an observed field differs.

`error` holds the runtime error message and `line` identifies the source line. Equality ignores source locations, reads, step counts, and internal fields outside `observe`. For a multiline statement, the reported line contains the terminating semicolon.

## Library

```rust
use rpgiv_rs::{Fixture, parse};

let program = parse("**free\ndcl-s n packed(5:2); n=0.1+0.2; dsply n;").unwrap();
let report = program.run_with_limit(&Fixture::default(), 100);
assert_eq!(report.error, None);
assert_eq!(report.output(), ["0.3"]);
assert_eq!(report, program.run(&Fixture::default()));
```

The Cargo package is `rpgiv-rs` and the Rust crate is `rpgiv_rs`. Deserialize a `Fixture` with `serde_json::from_str`, reuse a parsed program, and compare reports with `==`. Each run has its own variables, indicators, stack, cursors, and effects.

## Deterministic fixtures

See the [example fixture](examples/fixture.json) for the [item processing program](examples/rows.rpgle). All sections are optional. The interpreter uppercases RPG identifiers and uses JSON keys exactly as supplied. Row values are strings. Use a decimal point for numbers and `"0"` or `"1"` for indicators.

| Key | Behavior |
| --- | --- |
| `observe` | Global fields whose final values contribute to the comparison, such as `["TOTAL"]`. The CLI rejects a comparison if a requested field is missing. |
| `members` | Source text for `/COPY` and `/INCLUDE`, indexed by uppercase name. Use `parse_with_members` in Rust. Expansion supports 16 levels. Diagnostics refer to the expanded source. |
| `dds` | A list of DDS definitions. Each defines one R format, A, P, or S fields, and optional ascending K keys. Unreferenced formats create global fields. Decimal positions can imply the type. Standalone WRITE targets require `outputs`. |
| `workstations` | File names mapped to display formats and scripted events. See [the panel fixture](examples/edit-panel.json). |
| `feedback` | File names mapped to ordered synthetic INFDS rows, one per completed operation. Declare the feedback fields with an unqualified external DS. |
| `entry` | A local procedure to invoke without arguments in a `NOMAIN` module. |
| `tables` | `READ stock` loads the next row into declared fields. Rows must have identical keys. At end of file, the fields retain their values and `%EOF(stock)` turns on. Without a file declaration, checking EOF before the first READ raises an error. |
| `outputs` | Fields to capture per destination. Each `WRITE invoice` records current values with their field widths and scales. Input tables stay unchanged. |
| `calls` | Each `CALLP rate(item)` records the argument values and applies the configured RATE response. Use `{}` for an empty response. |
| `context`, `date` | The `%CTX('channel')` extension looks up an exact key. `%DATE()` returns the configured text without reading the clock or validating the calendar date. |
| `deny` | Exact denial rules such as `["WRITE:INVOICE","CALL:SEND","READ:STOCK"]`. Checks run before the effect. Earlier events remain in the report. |

The built-in `CALLP send(destination : content)` test double records arguments without transmitting anything. Local procedures take precedence over test doubles. Missing tables, responses, dates, keys, or schemas raise errors when needed. Permission checks are simulated. RPG execution makes no external calls, server queries, or network requests. The separate CLI updater contacts GitHub on request.

## Supported language

### Source and expressions

- Put `**FREE` on the first line for fully free-form source. In fixed-form source, delimit free-form blocks with `/free` and `/end-free`. Free-form statements end in `;`. Use `//` for comments and double a single quote to escape it inside a literal. In UTF-8 free-form source, identifiers can start with an ASCII letter, `Ñ`, `#`, `@` or `$`. The same characters, digits and underscores can follow, up to 64 characters. Names are case insensitive, including `ñ`. For example, `dcl-s #año int(10);` declares `#AÑO`. This does not extend fixed-column DDS names or character data to Unicode.
- Declare fields with `DCL-S`, optional `INZ(expression)`, and types such as `PACKED(p:s)`, `ZONED(p:s)`, `CHAR(n)`, and `IND`. Precision ranges from 1 to 63 and scale from 0 to precision. Arithmetic uses exact rationals. Assignment truncates toward zero. Overflow and division by zero raise errors. DSPLY and numeric arguments show up to 63 decimal places without trailing zeros.
- CHAR holds 1 to 65,535 ASCII bytes. Assignment pads on the right with spaces or truncates the right end. Free-form VARCHAR stores unpadded ASCII. Text comparisons use byte order and ignore trailing spaces.
- Expressions support optional `EVAL` for assignment, parentheses, `+ - * /`, concatenation with `+`, `= <> < > <= >=`, `NOT`, and short-circuit `AND` and `OR`. Indicators `*IN01` through `*IN99` and `*INLR` start at `*OFF`. LR behaves like an ordinary indicator.
- `%DATE(number:*ISO)` validates an integral YYYYMMDD value. `%DIFF(left:right:*YEARS)` counts signed whole years by month and day. A zero or impossible date raises RNX0112. A plain `MONITOR` with `ON-ERROR` can handle it. The run report counts handled occurrences in `diagnostics`. Without a handler the error stops execution. Other %DIFF units and timestamps are outside this subset.
- Built-ins include integer `%DIV` and `%REM`, `%TRIM`, `%TRIMR`, `%CHAR`, `%CHECK`, and `%SUBDT` for the day, month, or year of an ISO date. `%SUBST` supports both reading and assignment. A positive-length range extending past the available bytes raises RNX0100. A plain `ON-ERROR` handler can catch it and the report counts handled occurrences.
- Assigning `*ZERO` or `*ZEROS` to a fixed CHAR variable fills its width with zero characters. In arithmetic these constants evaluate to numeric zero.

### Control flow and data structures

- Use `IF/ELSEIF/ELSE/ENDIF`, `SELECT/WHEN/OTHER/ENDSL`, `DOW/ENDDO`, `DOU/ENDDO`, `ITER`, and `LEAVE`. A general `ON-ERROR` inside `MONITOR` catches division by zero, invalid decimals, decimal overflow, and out-of-range array indexes.
- `EXSR` invokes a global `BEGSR/ENDSR` subroutine. `CALLP name()` can invoke a `DCL-PROC/END-PROC` procedure without arguments or a return value. Each invocation creates fresh locals and can access globals. `RETURN` exits the program or procedure. The interpreter rejects RETURN in subroutines and EXSR inside procedures.
- Local procedures may use `DCL-PI *N` with or without a scalar return value. Parameters support VALUE, CONST, mutable field references, and CONST-protected structure references. `%PADDR` and `EXTPROC` support local procedure pointers with signature checks. MAIN, NOMAIN, EXPORT, and basic diagnostic options are accepted. Diagnostic options have no compilation effects.
- Structures support unqualified fixed-form subfields, `DCL-DS` with optional `QUALIFIED`, `DCL-DS ... QUALIFIED TEMPLATE`, nested `LIKEDS`, same-type copying, and CLEAR. Arrays use one-dimensional DIM with one-based indexing. `%LOOKUP` searches scalar arrays. The interpreter supports `INT(3)`, `INT(10)` and `+=`. Free-form `INT(3)` occupies one signed byte (-128 through 127), including in structure images and POS overlays. Assignments outside that range raise a monitorable overflow. See the [signed byte tests](tests/int3.rs). See the [structure tests](tests/records.rs). Use global LEN/POS structures for explicit byte overlays. Indexed aliases and general native binary layouts remain unsupported.

### Fixed-form columns

Columns 1–5 are ignored. Column 6 identifies H, F, D, C, or P. An asterisk in column 7 marks a comment. See the [fixed-form](examples/fixed.rpgle) and [mixed-form](examples/mixed.rpgle) examples.

| Specification | Columns |
| --- | --- |
| D | Name in 7–21, S in 24–25, length in 33–39, A/P/S/N type in 40, decimal positions in 41–42, and initialization from 44. |
| C | Factor 1 in 12–25, operation in 26–35, factor 2 in 36–49, and result in 50–63. Extended expressions and their continuations use 36–80. |

Supported C operations include EVAL, ADD, SUB, MULT, DIV, Z-ADD, DSPLY, IF, ELSE, ENDIF, SELECT, WHEN, OTHER, ENDSL, DOW, DOU, ENDDO, BEGSR, EXSR, LEAVESR, ENDSR, CALLP, READ, WRITE, and RETURN. EVAL can assign indicators. MOVE supports right-aligned text and integers moved into a zero-valued numeric target. MOVEL works between text fields.

Simple operations can use one conditioning indicator in 9–11. TESTN uses a digit indicator in 71–72. Equality LOOKUP uses a variable index and a result indicator in 75–76. The tested search starts at the first element. See the [column and indicator tests](tests/cards.rs).

Without a file declaration, CHAIN looks up a single key in the file's `indexed` map after removing trailing spaces. `%FOUND` accepts an optional file name. CHAIN(E) reports permission denials through `%ERROR`. In fixed form, the missing-record and error indicators occupy 71–72 and 73–74. UPDATE records the columns in `outputs` or the subset in `%FIELDS`. The input index stays immutable. Use a declared file for composite keys. See [lookup and update tests](tests/dispatch.rs).

## Members, files, and test doubles

The [fixed-form](examples/keyed-fixed.rpgle) and [free-form](examples/keyed.rpgle) examples share a [JSON fixture](examples/keyed.json). After fetching dependencies, run them offline.

```sh
cargo run --offline --locked -- diff examples/keyed-fixed.rpgle examples/keyed.rpgle examples/keyed.json
cargo run --offline --locked -- run examples/cursor.rpgle examples/keyed.json
cargo test --offline --locked --test data
```

The first command reports a match. Both programs display 1, update the quantity from 7 to 8, read back 8, and move backward to the row with quantity 19. The [cursor example](examples/cursor.rpgle) receives 7, 19, and 33, displays 42 after each call, and finally displays 100 when it runs out of rows.

### Supplying members and record formats

- In `members`, the exact key `LAB/QRPGLESRC,KEYS` supplies the text inserted at `/copy LAB/QRPGLESRC,KEYS`. Names may appear in single or double quotes and cannot contain spaces. Nested members inherit the including source's mode. The interpreter uppercases names without searching the disk or matching suffixes. Expansion allows 16 levels, a processing budget of 2,000,000 bytes, and 1,000,000 output bytes.
- Use `dds` when the R format name matches the file name. To give the file and format different names, supply DDS text under `members["DDS:BINS"]`, where BINS is the file and BINREC is its format. Use one definition per identifier. DDS expects A in 6, R or K in 17, and a name in 19–28. Field length occupies 30–34, type 35, and decimal positions 36–37. K entries follow the fields and define the key in declaration order, with up to 32 distinct components.
- `dcl-ds model extname('BINS') qualified template; end-ds;` defines a layout without allocating variables. `dcl-ds item likeds(model);` creates fields such as `item.qty`. Omitting TEMPLATE creates an instance at declaration time. Omitting QUALIFIED exposes the fields directly in the enclosing scope. Schemas resolve at runtime. The public `parse_dds` function returns the format name and fields.
- Inside a procedure, place `dcl-ds row extname('BINS') qualified; end-ds;` immediately after `END-PI`. Each call creates a fresh instance. Two procedures may reuse the same name with different formats. Local `LIKEDS(row)` works, and a DDS instance can be passed by reference to another DDS template with identical field names, types, and order. Declarations inside branches or loops are rejected.
- In Rust, deserialize the JSON into `Fixture`, call `parse_with_members(source, &fixture.members)`, then call `program.run(&fixture)`. The CLI performs both steps. Code that matches exhaustively on the AST must account for new `Op` and `Expr` variants.

### Keyed access

`dcl-f bins keyed usage(*update);` opens `tables.BINS` with global DDS fields. Input is the default. Supported usage options are `*INPUT`, `*UPDATE`, `*INPUT:*UPDATE`, `*INPUT:*OUTPUT` and `*UPDATE:*OUTPUT`. The output combinations allow adding records. DELETE and UNLOCK operate on the current record. A fixed-form F specification has a name in 7–16, I or U in 17, E in 22, optional K in 34, and DISK starting at 36.

Each row must contain exactly the format's columns. Keyed files require ascending order according to DDS field types. Duplicate keys are allowed. Validation costs one step per row and binary search costs one step per iteration. File and global field names must be unambiguous.

| Operation | Behavior |
| --- | --- |
| `SETLL ('A':2) bins` | Positions before the first key greater than or equal to the search key. `%EQUAL` reports whether the last SETLL found an exact match. |
| `SETGT 'A' bins` | Skips all keys with prefix A. Both positioning operations accept `*LOVAL` and `*HIVAL` for the file boundaries. |
| `READ`, `READP`, `READE` | The position lies between rows. READP moves backward and READ moves forward. READE leaves the first nonmatching row available for the next READ. An unsuccessful read sets `%EOF` and preserves field values. |
| `CHAIN(N) ('A':2) bins` | Loads the first match and positions after it. The N extender prevents an update through that read. `%FOUND` reports success. |
| `UPDATE binrec %fields(qty)` | Requires a current updatable record. Records selected columns or the entire row when %FIELDS is omitted. Later reads of the same file in this run see the changes. The update consumes the current read. Key changes are rejected. |

Searches accept prefixes, parenthesized lists separated by colons, `%KDS(item:2)` for the first two scalar subfields, or fixed-form `KLIST` followed by consecutive `KFLD` entries. Fixed-form SETLL uses 71–72 for a missing record, 73–74 for an error, and 75–76 for equality. Reads use 75–76 for end of file.

`%FOUND`, `%EOF`, and `%EQUAL` accept an optional file name. The E extender reports denials through `%ERROR`. UPDATE(E) also detects a missing updatable read. Schema, type, and execution limit errors stop the run. Example `deny` entries include `CHAIN:BINS`, `READ:BINS`, `UPDATE:BINREC`, and `UPDATE:BINS`.

### SQL cursors

Use free-form SQL or fixed-form `C/EXEC SQL`, `C+`, and `C/END-EXEC` cards. `VALUES expression INTO :field` evaluates the expression using RPG interpreter semantics.

A simple cursor uses `DECLARE c CURSOR FOR SELECT area, qty FROM bins`, `OPEN c`, `FETCH c INTO :a, :n`, and `CLOSE c`. OPEN takes a snapshot of the current rows. FETCH advances independently of RPG file positions. SQLCODE is 0 on success and 100 at end of data, when target fields retain their values. SQLCOD is an alias for SQLCODE. `FETCH NEXT FROM c INTO :n` is also supported.

The optional `WHERE column = :field` predicate accepts text or numbers. OPEN captures the current parameter value. Each row examined costs one step. Reopening resets the position and captures fresh parameters. The same DECLARE statement can run again after CLOSE. A different declaration reusing the name or redeclaration while open raises an error. A second OPEN returns -502 (24502) and preserves the cursor position. FETCH and CLOSE on a declared but closed cursor return -501 (24501). The program continues and can inspect the status immediately. Permission checks include `OPEN:C`, `READ:BINS`, `FETCH:C`, and `CLOSE:C`.

A single binary arithmetic projection on two columns preserves exact decimal values, including on ordered cursor reads with a single column key. Single ungrouped SUM projections use the same decimal operations. Check nested expressions, grouping, temporal conversions and character encoding against the native database.

### Local relational queries

Run `cargo run --locked --offline -- run examples/relational.rpgle examples/keyed.json` to see the [relational query example](examples/relational.rpgle) return B followed by A. Run `cargo fetch --locked` once to cache dependencies for offline use.

- Multiline `EXEC SQL DECLARE name CURSOR FOR WITH ... SELECT ... ORDER BY CASE ... FOR READ ONLY;` is supported, along with DISTINCT, EXISTS, BETWEEN, joins, aggregates, and `SELECT ... INTO :target FROM ...`. With zero rows, SELECT INTO preserves the targets and sets SQLCOD to 100. If a second row is present, the first assignment is followed by SQLCODE -811 and SQLSTATE 21000. An unhandled null in that assignment takes precedence. For a supported scalar subquery returning multiple rows, -811 leaves the targets unchanged. With no outer row the result is 100. Without an explicit order the first row may differ between engines.
- Simple projections and direct parameter equality use exact RPG values. More complex queries run on an in-memory SQLite snapshot taken at OPEN. CHAR parameters keep their spaces, including a single blank. RTRIM comparison allows shorter literals to match. FETCH advances through the materialized result in query order.
- The schema comes from `members["DDS:NAME"]` or the registered format. Without a schema, the first row supplies column names and determines whether values are canonical integers or text. An empty table requires DDS or a column list in `outputs`. DDS numeric values must fit their precision and scale. Direct, single-table `SELECT SUM(A)` and `SELECT SUM(A+B)` into a host variable accumulate the selected fixture values with decimal arithmetic. This also covers a single GROUP BY column and COALESCE with a zero fallback. SQLite still evaluates filters. Other expressions, joins, cursor aggregates and parameter comparisons can use floating point. Use integer units within the SQLite integer range for exact amounts in complex queries.
- A single direct `SELECT SUM(A) INTO :total FROM QTEMP/LABA WHERE N = 1` uses the exact fixture key `QTEMP/LABA` with either `DDS:QTEMP/LABA` in `members` or a column list in `outputs` for an empty table. No library search occurs. Without an indicator, a null sum preserves the host value, sets SQLCODE to -305 and increments `diagnostics.SQL0305`. Execution continues. With `:total :ni` or `:total INDICATOR :ni`, a separate local `INT(10)` field receives -1 for null or 0 for a value and SQLCODE is 0. This local indicator convention does not check native host widths. Use `COALESCE(SUM(A),0)` when zero is an appropriate default. SELECT INTO and FETCH accept one optional indicator per column. A null numeric result with an indicator sets the target to zero. Without one, SQL0305 leaves the entire destination list unchanged. FETCH consumes the row. End of data returns 100 and leaves destinations unchanged.
- `SQLSTATE` and `SQLSTT` expose `00000` on success, `02000` on no data and `22002` for an unhandled null sum. Declaring a cursor preserves the preceding status. The status also reflects cursor state errors and null elimination warnings.
- SQL reads include preceding native file changes in the same run. Open cursors keep their snapshot until they close. SQL VALUES INTO updates statement status after a successful assignment. Handled file errors remain in the diagnostic trace even when a later operation clears %ERROR.
- JSON table cells may be explicit `null` for relational queries. Direct exact sums skip null expressions (including the whole row for `SUM(A+B)`). A numeric result after skipping nulls sets SQLSTATE 01003. An unprotected decimal overflow leaves the destinations unchanged and reports SQLCODE -304 and SQLSTATE 22003. An output indicator allows the statement to assign zero, set the indicator to -2 and report +304 and 01515. The next statement runs normally. The cursor reports SQLSTATE 01003 on each successful fetch when a returned group eliminated nulls. Supported aggregate arguments include CASE, DISTINCT, NULLIF, COALESCE and arithmetic. Other window functions, compound queries and nested selects can omit that warning.
- Input parameters allow `:value :flag` and `:value INDICATOR :flag` with a separate signed INT(5) or INT(10) flag. A negative flag binds NULL. A cursor captures inputs at OPEN. Truncated ASCII output sets SQLSTATE 01004 and returns the original length in an output indicator.
- With explicit `ALWNULL(*USRCTL)`, input-only DDS files can declare nullable non-key fields with `ALWNULL`. Inspect `%NULLIND(field)` after a successful read. The last values and indicators survive a failed lookup or end of file. An SQL output indicator is separate. Nullable keys, updates to nullable files and arbitrary logical views need native verification.
- Temporal columns can use fixture metadata such as `"sql_types":{"EVENTS":{"D":"DATE","T":"TIME","TS":"TIMESTAMP","LABEL":"TEXT"}}`. Supply non-null text in the host format. Nulls with indicators use the host defaults. For character targets the default representations are `01-01-01`, `00:00:00` and `0001-01-01-00.00.00.000000`. Typed declarations include `DATE(*ISO)`, `TIME(*HMS)` and `TIMESTAMP`. The supported SQL VALUES constructors accept calendar dates, times and six-digit fractional timestamps. A timestamp may have a signed interval of at most one day in microseconds. Invalid calendar days return -181 and 22007 without applying earlier assignments in the same list. Job defaults and other representations need native verification.
- Exact arithmetic also covers a single grouping column projected before SUM, whole-window SUM, single-key partitions, SUM over a simple derived projection or grouped SUM, two same-table UNION ALL branches projecting one column each under SUM, and a single uncorrelated arithmetic scalar subquery over the same table. Use direct column names. The input terms come from the original records. SQLite supplies row selection and order. For a partitioned SUM ordered by its partition key, the first fetch of each affected partition reports 01003. The tested UNION ALL form also reports it for an empty branch. Confirm warning timing and ordering on the target engine. Filters, complex joins, other window frames, expression precision limits and conversions between character sets remain outside this guarantee.
- Single-table SELECT INTO can evaluate a pair of decimal columns with +, -, * or / using the original decimal strings. This also covers a direct SUM and a single CASE WHEN predicate without ELSE inside SUM. SQLite selects the rows. Joins, windows, compound expressions and cursor calculations may still use SQLite numeric conversion. Compare with a native listing and a decimal reference before relying on those results.
- SQL snapshots are read-only. Database transaction control and physical locks require a native database test. The interpreter checks READ and cursor permissions, charges one step per loaded row and per 32 SQL virtual machine instructions, and counts loaded and materialized data against the storage budget. SQL writes, unauthorized functions, and BLOBs are rejected. SQLite syntax and comparison rules can differ from Db2. The [SQL tests](tests/query.rs) include a query with more than 600 tokens.

### Copying corresponding fields

`EVAL-CORR destination = source;` copies between structures with different DDS formats. It matches scalar fields by relative path, including indexes, applies the destination type and width, and preserves fields unique to either side. All conversions are checked before writing. Scalar operands, incompatible types, and structures with no matching fields are rejected. See the [fixed-form and free-form tests](tests/correspond.rs).

### External calls and references

Fixed-form CALL and CALLB accept a static name and up to 32 consecutive PARM entries in the result column. Free-form `DCL-PR ... EXTPGM('ADJUST')` supports scalar references and CONST parameters. The test double `"calls":{"ADJUST":{"$2":"42"}}` records input arguments and writes 42 to the second field. Omitted parameters keep their values. The interpreter rejects unknown positions, attempts to modify CONST arguments, incompatible types, and calls denied by `CALL:ADJUST`. CALLP doubles without a prototype still use field names for responses. EXTPGM excludes VALUE parameters. Structure arguments can receive subfield updates as described below.

The [data tests](tests/data.rs) cover source differences, mutations, nested members, formats, independent files, duplicates, errors, permissions, limits, SQL cursor reopening, and forwarded references. The file model excludes concurrent locking, persistence, descending keys, and multiple formats per file. Partial UPDATE effects contain only the requested columns. To distinguish updates with identical partial values, observe the key or read the records again.

## Linking ILE modules in memory

Run `cargo run --offline --locked --example assembly` from the repository root to build and run the [Rust example](examples/assembly.rs). The [main program](examples/driver.rpgle) and [NOMAIN service](examples/service.rpgle) use /COPY and /INCLUDE to share an [interface](examples/interface.rpgleinc). The expected output is `["1", "14", "14", "7"]`. The validation procedure changes a VALUE copy, leaving the original value at 7.

```rust
use rpgiv_rs::{Fixture, link_modules};
let mut f = Fixture::default();
f.members.insert("LAB/SRC,API".into(),
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/interface.rpgleinc")).into());
let main = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/driver.rpgle"));
let service = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/service.rpgle"));
let program = link_modules(main, &[service], &f.members).unwrap();
let report = program.run(&f);
assert_eq!(report.error, None);
assert_eq!(report.output(), ["1", "14", "14", "7"]);
```

- `link_modules(main: &str, modules: &[&str], members: &Row)` returns `Result<Program, String>`. Pass the main source, up to 31 NOMAIN service sources, and in-memory members. The CLI accepts one unit per side of a comparison. Use `parse_with_members` for prototypes and implementations in a single unit.
- Each service can have private helpers with the same names as helpers in other services. Only EXPORT procedures are visible by name across modules. Global fields, files, templates, and global prototypes share a namespace. The linker merges identical prototypes and templates from common members and rejects incompatible definitions. Services cannot contain BEGSR subroutines. Activation groups are outside the model.
- `dcl-pr amount int(10) extproc('TOTAL');` calls the exported procedure TOTAL. The alias can also be TOTAL. The interpreter checks the return type, argument count, types, and passing modes. It supports IND, INT(10), other scalar results, and procedures without a return value. Names are normalized to uppercase. Local signatures are checked at registration or invocation. Missing targets are checked at invocation because fixtures can supply test doubles at runtime.
- `target=%paddr(amount)` resolves the local target of the alias. A prototype with `extproc(target)` uses that pointer and checks its signature. Pointers are local logical values. Nested LIKEDS parameters passed by reference preserve field identity. CONST protects the reference and VALUE copies the subfields, including scalar arrays.
- Supply a test double in `calls` for a literal symbol without a local implementation. For example, `{"CALC":{"$RETURN":"1","$1.QTY":"15"}}` returns true for IND and updates QTY in the first argument. EXTPGM and CALLB support the same argument positions and field paths without `$RETURN`. Structure inputs are recorded as JSON text keyed by subfield. Writes to CONST or VALUE parameters, missing scalar results, and unknown positions fail. Functions cannot return entire structures by value.

### Fields, files, and expressions

- `dcl-s n like(model.num);` copies a scalar subfield's type. `%size(item)` gives the transfer width of an instance. Use `%subst(buf:2:%size(item))=item;` to write it and `item=%subst(buf:2:%size(item));` to read it back. Input must match the width exactly. Fields follow declaration order. CHAR uses its byte width and IND takes one byte. Record transfers exclude INT, VARCHAR and pointers. The maximum width is 65,535 bytes.
- **Storage change since v0.1.2.** DDS P and PACKED now use BCD. For precision p, storage is floor(p / 2) + 1 bytes regardless of scale. The unused high nibble is zero for even precision. The low nibble is F for positive values and zero or D for negative values. Readers also accept positive A/C/E and negative B. Invalid digits, signs and padding fail. For example, -12.34 in 5P 2 occupies `01 23 4D`. DDS S and ZONED retain one ASCII position per digit, with negative overpunch (`0123M` for the same value). See the [IBM RPG reference](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=326) and [IBM sign conventions](https://www.ibm.com/support/pages/data-transfer-pc-file-types-and-considerations).
- Keep numeric fixture values in decimal notation. Recheck buffer sizes and saved reports that depended on the previous ASCII representation of P. For Rust consumers, `Kind::Packed` identifies physical packed storage and `Kind::Decimal` covers zoned or logical decimals. `Value::Bytes` carries binary images. Non-printable images appear as `hex:` followed by two uppercase hex digits per byte in reports. This is output notation, not a fixture input escape. Printable images remain text. MOVE copies from the right and MOVEL from the left for character images. The P extender blank-fills the untouched end. A shorter destination still truncates. Hidden subfile fields retain their bytes during READC and CHAIN.
- [Storage compatibility and limitations](docs/record-storage.md)
- `dcl-f bins keyed qualified;` qualifies file fields such as `bins.qty`. `chain(n) ('A':2) bins received;` loads a receiver matching the entire format. Reads also accept a qualified format name. A separate receiver does not enable UPDATE.
- In free form or fixed-form EVAL, `slot=*hival;` and `slot=*loval;` assign the extremes of PACKED and ZONED fields. Three digits give 999 and -999. With the maximum in slot, `setgt ('A':slot) bins; readp bins;` retrieves the last row in group A if it exists. `SETGT *HIVAL` positions at the end of the entire file. For PACKED(4:1) the bounds are -999.9 and 999.9. The numeric functions `%LOVAL(field)` and `%HIVAL(field)` return the bounds without modifying the field.
- `FOR i=1 TO %ELEM(v);`, `FOR i=4 BY 2 DOWNTO 1;`, ENDFOR, ITER, and LEAVE support integer counters and positive steps. The limit and step are reevaluated. %ELEM counts contiguous elements starting at 1. `*ALL'9'` fills CHAR or zero-scale decimal targets.
- `%dec(%trim(raw):4:0)` converts decimal text with a decimal point and optional leading sign. MONITOR and ON-ERROR catch invalid text and overflow. `%xlate('ab':'ba':text:2)` translates simultaneously from the second position onward. The alphabets must be ASCII and equal in length.
- Fixed form supports H options from the CTL-OPT subset, F DISK with optional QUALIFIED, D with INT(10), LIKE, external DS, scalar PR and PI, P with B or E in column 24 and EXPORT starting in column 44, and C loop operations and RETURN expressions. The local printer model supports selected fixed O specifications for exception output and first-page headings. General I and O specifications remain outside this subset. The limited primary cycle described above applies only to RPG III.

The [linking tests](tests/link.rs) cover invalid programs, two helpers with the same name, 16 nested pointer calls, rejection of level 17, keyed access, and comparison against a single source unit. Programs with procedures run on a scoped thread with a 16 MiB stack. Expression evaluation allows up to 128 levels. All units share the step budget.

## Current limitations and IBM i compatibility

This partial model has not been validated for conformance on IBM i. It omits the full RPG cycle, general EBCDIC/CCSID conversion, native zoned layouts, full intermediate precision rules, real external files, DDS references, general SQL, multidimensional arrays, and binary procedure linking. JSON fixtures supply file definitions. The grammar rejects unknown operations and layouts. Types, fields, and call targets are checked on executed paths, so unvisited branches may still contain errors.

Source files may contain ASCII instructions and UTF-8 free-form comments. The size limit is 1,000,000 bytes, with up to 128 tokens per RPG statement or 2,048 per EXEC SQL statement. The default step limit is 100,000. The iterative dispatcher allows 32 call frames and the function evaluator allows 16 nested procedure calls. Declarations and effect payloads share a cumulative 8 MiB budget. Each non-text declaration counts as 64 bytes and CHAR counts by width. These limits do not bound total process memory, JSON size, or CPU time. The CLI reads entire files into memory. Use trusted inputs.

## Arithmetic and performance

The engine represents common decimals with a 64-bit integer coefficient and a scale from 0 to 18. Operations check for overflow. When an intermediate operation needs greater precision, the engine uses both original operands to compute an arbitrary-precision rational result. Assignment applies the declared scale and precision. Ordinary division retains its rational value until conversion. Indicators default to off and only occupy storage after a write.

Rust callers inspecting the AST should handle `Value::Small`. Use `Compact::rational()` to obtain its exact value for processing alongside `Value::Num`. JSON reports retain their existing format.

## Architecture and extension

1. [rpg3.rs](src/rpg3.rs) translates RPG III cards and tracks original line numbers. [legacy.rs](src/legacy.rs) implements typed RPG III operations. [fixed.rs](src/fixed.rs) normalizes supported columns. [parser.rs](src/parser.rs) tokenizes source, applies precedence, and links blocks and routines before execution.
2. [lib.rs](src/lib.rs) exposes the AST through `Program::statements()`. The machine executes instructions with resolved jumps, an explicit stack, and conversions at the destination.
3. [files.rs](src/files.rs) resolves schemas and maintains positions and changes per run. [sql.rs](src/sql.rs) manages cursors.
4. [host.rs](src/host.rs) handles fixtures, permissions, and effects. [main.rs](src/main.rs) handles files, JSON, and exit codes.
5. [check](src/check/mod.rs) scans whole units without executing them and does not share the interpreter's parser. [preflight.rs](src/preflight.rs) finds copies, starts the trial and writes the report.

To add an operation, define its AST variant, parse the operands, and implement execution in the machine. For interactions with the environment, model the data in Fixture, check permissions, and record the effect in order. Add an independently calculated expected result, a mutation that must differ, and a rejection test for unsupported variants.

## Test pyramid and property testing

The suite combines engine unit tests, in-memory integration tests, and end-to-end tests that launch the CLI. Integration tests account for the largest number of test functions. Property tests expand input coverage alongside examples with known results.

| Level | Checks | Offline command |
| --- | --- | --- |
| Unit | [Decimals and CHAR](src/properties.rs), [compact operations against rational arithmetic](src/compact.rs) | `cargo test --locked --offline --lib` |
| Integration | [Generated EVAL-CORR and cursor cases](tests/properties.rs), synthetic RPG programs, DDS formats, signatures, and errors | `cargo test --locked --offline --test properties` for the properties |
| End to end | CLI arguments, JSON, exit codes, and differences | `cargo test --locked --offline cli` |
| Full suite | All levels and documentation examples | `cargo test --locked --offline` |

The four unit properties run 1,024 cases each by default. They check packed byte round trips across precisions 1–63, decimal round trips through scale 63, truncation and overflow against an independent i128 calculation, and CHAR prefix preservation and padding. The five integration properties run 256 cases each by default. One verifies that repeating EVAL-CORR yields the same result and preserves unmatched fields. Another compares two openings of the same cursor against rows filtered and sorted directly in Rust, including blanks, duplicates, and empty results. The third checks RPG III and free-form updates against an independent Rust rule over generated inventory rows. The fourth compares generated subfile edits with the expected ordered disk updates and repeats each session to check isolation. The fifth checks signed DIV and MVR results against Rust integer division and remainder.

Normal runs use fixed seeds. To vary the generated cases reproducibly, run these commands.

```sh
PROPTEST_RNG_SEED=20261213 PROPTEST_CASES=4096 cargo test --locked --offline --lib properties
PROPTEST_RNG_SEED=20261213 PROPTEST_CASES=4096 cargo test --locked --offline --test properties
```

When a property fails, proptest shrinks the input and saves the seed in [proptest-regressions](proptest-regressions). The scale-63 case revealed that a leading zero before the decimal point incorrectly consumed a digit of precision. Generated cases cover bounded ranges and cannot certify full IBM i equivalence.

## Compatibility tests

The [36 synthetic programs](tests/cases) are checked against [known numeric results](tests/compat.rs). They include 17 fixed-form, 2 mixed, and 17 free-form programs. Loops use accumulators to test order and bounds. SQL cases use scalar values. These results apply only to the tested programs.

```sh
cargo test --locked --test compat
cargo run --locked -- diff tests/cases/F10.rpgle tests/cases/L10.rpgle examples/observe.json
cargo run --locked -- run tests/cases/FIXCOPY.rpgle examples/observe.json
```

Both examples yield an observed value of 55. Replacing L10 with L100 in the comparison produces exit code 1 and exposes 55 versus 5050 even without output events.

## Verification and performance

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked --release --example measure
```

The [semantic tests](tests/semantics.rs) and [fixture, mutation, and CLI tests](tests/host.rs) cover zero, one, and multiple rows, ordering, late changes, errors, denied operations, limits, and isolation.

Historical measurements come from the initial release before compatibility was expanded, using macOS arm64, Rust 1.96.0, and a release build. After warm-up, the [microbenchmark](examples/measure.rs) averaged 6.64 µs per parse over 1,000 repetitions and 3.77 ms per 1,000-row run over 20 repetitions, about 265,500 rows/s. Each run generated 2,001 events. The measurements exclude CLI startup, file reads, and JSON serialization.
