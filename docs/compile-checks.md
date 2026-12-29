# Check complete units before compiling on IBM i

`rpgiv check` reads every RPG unit of a directory with its copies and reports errors the IBM i compiler would reject. It runs offline and never executes the RPG. A local trial that runs fragments cannot find these errors, because it skips declarations and directives.

A clean result does not replace `CRTSQLRPGI`, `CRTRPGMOD` or `CRTPGM`. The report always lists those three steps as `not_run`.

For migrations, require the [catalog approval gate](catalog-approval.md) in addition to this exploratory check. Even a successful trial leaves `approved` false in the check report. Reject incomplete analysis (exit 3).

## Try it

The [example](../examples/check) has one unit before and after its corrections.

```sh
cargo run --locked -- check examples/check/before --catalog examples/check/catalog --rpgppopt lvl2
cargo run --locked -- check examples/check/after --catalog examples/check/catalog --rpgppopt lvl2
```

The first command exits with 1 and reports RNF3523, RNF7062, RNF0655 and SQL5011, each with its file, line and chain of copies. The second exits with 3. It finds no errors, but the SQL still needs the precompiler. `rpgiv run` on the same file only says that a member is missing.

## Trace nested copies and missing inputs

In the JSON report, `units[].copies` is a sorted inventory of distinct resolved files. Use `units[].copy_trace` for active requests in expansion order, including repeats. Each entry records the directive, written operand, resolved file and request position. Read `at.included_from` from the immediate caller outward. A null resolution means the member was unavailable or expansion reached the nesting limit. Check the accompanying gaps and findings.

The first missing member or external description appears before dependent incomplete checks. Each unavailable external file has its own gap at its first use. Restore the missing inputs and rerun the check before interpreting downstream errors. An incomplete check alone exits with 3. A clean local check still leaves native compilation unverified.

The local `duplicate-declaration` rule compares explicit standalone variables, constants and named data structures within one scope. Inspect `declared_at` for the first declaration and the finding position for the repeat. The rule excludes implicit file fields, calculation results, prototype parameters and anonymous structures. Independent units can share a copy. Conditional compilation guards can prevent repeated declarations within a unit. When two visible declarations bind the same name with LIKE or fixed `*LIKE DEFINE`, the checker reports RNF3316 once at the repeat. This also covers unqualified subfields. One exception applies when two fixed C cards repeat the same `*LIKE DEFINE` result and base in the same scope. The finding is conditional without a predicted IBM message until a native listing confirms the behavior. Conditional findings still cause exit code 1. Reusing the same LIKE operand for different results is allowed. A name supplied only by a file does not count as a prior LIKE. Other duplicate declarations have no predicted message number. Findings follow expansion order and the CLI groups findings by rule and IBM message in order of first occurrence. It shows up to five examples per group per unit and counts omitted examples. Use `--json` for the complete list of findings. An earlier diagnostic does not prove that it caused the later ones.

### Library-qualified catalog entries

For `EXTNAME('QTEMP/ITEMS')`, use a JSON entry such as `{"QTEMP/ITEMS":{"REC":["CODE"]}}` or pass `"QTEMP/ITEMS"` to `Catalog::add_dds`. The checker prefers the exact library and object. A flat `ITEMS` entry still works if the catalog has no library-specific entries for that object. Once any library supplies its own entry, a missing requested library leaves an incomplete check. Unqualified references use flat entries. The checker does not simulate an IBM i library list.

### External data structure names

A standalone LIKE result can reuse the visible name of an earlier unqualified EXTNAME subfield. The checker flags this as `external-like-collision` at the result identifier and links to the earlier structure or its explicit rename. RNF3316 is a conditional prediction in this case. Check the first binding in the native listing. The imported subfield alone does not prove a previous LIKE declaration. A different result referencing the same operand is allowed.

An external field can be invalid even when it is the only field in a QUALIFIED structure. For example, `A.B` requires a rename such as `safe extfld('A.B');`. The checker skips invalid implicit names during symbol registration and reports `invalid-external-subfield` as a conditional RNF3804. It checks the [RPG symbolic name rules](https://www.ibm.com/docs/en/i/7.5.0?topic=words-symbolic-names) for ASCII characters, length and the reserved date and page names. National characters require native verification. With TGTCCSID(284), an imported `#` remains unverified, while `@` and `$` alone produce no warning.

For EXTNAME with ALIAS, supply DDS with a simple ALIAS keyword at the start of the field keyword area. A quoted alias falls back to the standard name. EXTFLD names the selected alias when used. PREFIX adds its prefix to an alias without dropping characters. Name-only JSON lacks alias metadata and leaves this check incomplete. The catalog normalizes names to uppercase, so verify literal case and complex DDS with the compiler. See [ILE RPG Reference, ALIAS and EXTFLD](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=448).

Two unqualified externally described data structures in the same scope can expose the same internal name, even with identical attributes and no executable reference. The separate `external-subfield-collision` check links the second declaration to the first. The checker compares each visible name independently, including names with identical field types. The supplied catalog establishes which names overlap. Predicting RNF3804 for a particular pair remains conditional. Missing descriptions leave incomplete checks and name-only inventories cannot establish matching types. This includes TEMPLATE structures. A LIKE reference alone does not introduce another copy of the subfield. Shared fields on ordinary files follow separate input compatibility rules.

Use QUALIFIED, a distinct PREFIX or an explicit EXTFLD rename. An explicit rename takes precedence over PREFIX. See the [IBM ILE RPG Reference on external data structures](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=252). The checker handles simple external names and limits *KEY extraction to listed keys. Missing descriptions, unavailable key metadata and unresolved rename targets leave incomplete checks. EXTFIELD is not treated as an alias for EXTFLD. A reduced catalog can hide collisions when it omits fields. A clean local report cannot establish catalog completeness or predict subsequent compiler diagnostics.

### Missing LIKE base on a based field

For `dcl-s view like(code) based(ptr);` with no visible `code`, the checker reports a primary RNF7030 on `code` and a derived RNF7030 on `view`. An `IF` that uses this view can produce a derived RNF7503. Repeated uses of the same view within that condition count once. In JSON, follow `declared_at` from the IF to the view and then to the unresolved operand. Fix the missing base first.

Catalog entries alone do not declare fields. If a QUALIFIED template named `shape` supplies the field, use `like(shape.code)`. A missing copy or external description leaves name resolution incomplete. Conversely, a catalog that incorrectly exposes the field can hide the problem. For a standalone BASED field using `like(shape.code)`, the same chain applies when the supplied format lacks `code`. The primary position points to the beginning of `shape.code`. The derived positions identify the view and its use in the IF, even when another valid view appears first in the condition. The report lists the cause first and preserves each identifier’s starting column. Supplying the field in an unrelated format does not resolve the dependency. Other unresolved references retain their existing diagnostics.

### Qualified LIKE dependencies

For a simple `LIKE(T.P)`, the checker looks up the visible declaration of `T` and checks its own members after renaming. A global `P`, another structure's field and the field being declared cannot satisfy this lookup. This covers directly declared QUALIFIED structures and EXTNAME formats. Nested paths, inherited LIKEDS layouts and indexed expressions are outside this check.

A missing description, empty field list or unresolved rename leaves the lookup incomplete. A nonempty list is treated as the supplied inventory. If it omits a member, the checker reports a conditional RNF7030 per affected declaration and points to the structure. A partial export can therefore produce a false positive. Verify the format before editing RPG. If an invalid imported name already explains the failure, the LIKE finding is marked derived. SQL host dependencies through simple LIKE chains retain the qualified root.

Compare RNF7030 by compilation unit and source location. A broken qualified LIKE yields one `qualified-like` finding. A separate standalone LIKE declaration that depends on that broken reference can produce a derived `dependent-like` finding. Fix the root first.

Synthetic IBM i 7.5 compiler observations at TGTCCSID(284) illustrate why raw totals vary.

| Scenario | Native RNF7030 messages | Local root locations | Local dependent locations |
| --- | ---: | ---: | ---: |
| One missing qualified field | 3 | 1 | 0 |
| Four missing fields present in another template | 8 or 12 | 4 | 0 |
| Same four with a dependent view per alias | 12 | 4 | 4 |

Changing only the structure name changed the native message count in two synthetic pairs. The local checker keeps one root per broken declaration regardless of name order.

The six-group regression also checks 79 RNF3804 collisions on identical CHAR(7) fields and one RNF3316 candidate. The corrected variant renames 23 subfields with EXTFLD, qualifies the final group, removes the conflicting scalar and uses the correct qualified providers. The reported native compile reached maximum severity 00. The local regression checks for a clean static report using synthetic DDS equivalents. It does not compile RPG or predict an exact native message count.

## Check a module and its assignments

Run `rpgiv check src --objtype module --rpgppopt lvl2 --tgtccsid 284` for a module build. Use `--objtype pgm` for a one-step program build. The flag also accepts quoted `'*MODULE'` and `'*PGM'`. A module control specification containing DFTACTGRP produces RNF1324. Omitting the flag preserves the previous behavior and skips this target-specific rule. Rust callers can use `check_with_object_type` with `Some(ObjectType::Module)` or `Some(ObjectType::Program)`. See [IBM DFTACTGRP](https://www.ibm.com/docs/en/i/7.5.0?topic=keywords-dftactgrpyes-no).

* RNF7591 checks a calculation using `ctx.ready` when `ready` is a known member of an unqualified structure. Use `ready` directly or review all accesses before adding QUALIFIED.
* RNF3453 flags an indexed basing pointer such as `BASED(pp(1))`. Use a scalar pointer such as `BASED(pFirst)` and assign the desired address before accessing the field. The checker reports the primary location once. It does not synthesize secondary RNF0312 or RNF0633 messages. The rule covers a single simple index. See [IBM BASED](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=476).
* RNF7416 flags selected incompatible scalar assignments with or without an explicit EVAL. Supply typed DDS for external fields. A name-only catalog cannot establish assignment compatibility. See [IBM EVAL](https://www.ibm.com/docs/en/i/7.5.0?topic=codes-eval-evaluate-expression) and [IBM %TIME](https://www.ibm.com/docs/en/i/7.5.0?topic=functions-time-convert-time).

A direct procedure call on the right of an assignment uses the visible prototype's scalar return type, including a resolvable LIKE. A missing argument type may leave an independent `argument-type` gap. It does not hide an incompatible assignment. The checker does not infer a compound expression's type from the first call. Compatible unqualified file inputs with the same DDS name and identical scalar types can supply a shared operand type. Catalog discovery skips symbolic links and reports skipped DDS links on standard error.


The following pairs are conditional predictions based on the IBM EVAL rule and synthetic IBM i controls at CCSID 284. An unlisted pair still needs verification.

| Receiver | Source families flagged by the checker |
| --- | --- |
| Numeric | Character, time, date, timestamp |
| Character | Numeric, time |
| Time | Numeric, character, date, timestamp |
| Date | Numeric |
| Timestamp | Numeric, date, time |

For `t = %time()` with a TIMESTAMP receiver, the [IBM EVAL type rule](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=854) identifies the mismatch. Six synthetic CRTRPGMOD controls confirmed the behavior for a standalone TIMESTAMP(6) and an unqualified EXTNAME subfield backed by TIMESTAMP(6). For each receiver, both `%time()` and `%dec(%time():*hms)` produced RNF7416 at severity 30 on line 5 and prevented module creation. Assigning `%timestamp(*sys:3)` produced a module with RNS9305 and maximum severity 00. The local regression uses DDS Z for the external type and checks the finding code and location. It does not model fractional precision changes. This check does not apply SQL or MOVE conversion rules.

For example, assign `%time()` to TIME and `%dec(%time():*hms)` to PACKED(6:0). Swapping the receivers triggers a finding in both directions. The checker distinguishes the typed time literal `T'12.34.56'` from the character string `'12.34.56'`.

These checks inspect simple scalar names, one level of qualification, short LIKE chains (up to 32 resolution steps), numeric literals and selected conversion results. They do not validate conversion arguments, array expressions, arbitrary arithmetic or runtime values. The checker can recognize temporal declarations even where the interpreter cannot execute them.

### Substrings and nested arguments

The checker analyzes arguments in RPG calculations separately, including nested calls such as `conv(code(1):%len(total):%div(total:1))`.

* `subst-operand` predicts RNF0361 conditionally when the first [IBM %SUBST](https://www.ibm.com/docs/en/i/7.4.0?topic=functions-subst-get-substring) operand is numeric. This includes a substring on the left of an assignment.
* `short-reference-argument` flags a named scalar with known fixed character storage shorter than a free-form prototype's literal `CHAR(n)` reference parameter. Equal or longer fields pass this check. It skips CONST, VALUE, OPTIONS(*VARSIZE), array parameters, explicit parameter CCSIDs and unresolved widths. OPTIONS(*NOPASS) alone does not relax the minimum for a supplied argument. See [ILE RPG Reference, OPTIONS(*VARSIZE)](https://www.ibm.com/docs/en/ssw_ibm_i_76/pdf/sc092508.pdf#page=518). The checker does not predict a native message number for this rule.
* `argument-type` compares a simple scalar argument or indexed array element against an explicit numeric or character CONST parameter without OPTIONS. A numeric element passed to VARCHAR CONST is a potential mismatch. The check does not validate sizes, all parameter options or general expressions.
* `div-operand` checks both [IBM %DIV](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=703) operands for a numeric type with zero decimal positions. Scaled decimal operands trigger a conditional RNF0551. Floating-point operands are also invalid, but the checker does not predict a message number for them.

For these checks, supply typed DDS. Unresolved argument types or missing division scale leave incomplete checks. The reported IBM i listing identified RNF0361 and RNF0551 at severity 20. In the nested call above, a CHAR element satisfies the VARCHAR CONST type check. The RNF0551 finding belongs to the scaled operand of %DIV. The independent prototype check does not predict a message number.

`check` inspects calculations in unreachable branches too. `run` checks executed operations only. It rejects numeric %SUBST destinations and direct scaled PACKED or ZONED operands of %DIV even if the current value is integral (for example, 7.00). General expression results can lose scale during evaluation. Use the static check with the correct field descriptions before running a scenario.

### Synthetic diagnostic comparison (2026-12-24)

An independent comparison of local build `9836705` (SHA-256 prefix `7f4e76bfcf1e`) against reported IBM i results covered two cases in [the checker tests](../tests/check.rs).

* `based_like_native_qtemp_positions_and_visibility` checks two RNF7030 findings and one RNF7503 for each missing external field, both qualified and unqualified. The codes and starting positions matched. Providing the visible field as CHAR(1) or CHAR(7) cleared the findings.
* `div_checks_each_inherited_scale_even_in_unreachable_length_branches` checks four RNF0551 findings, two each for LIKE operands inheriting ZONED(5:2) and PACKED(5:2), including unreachable code. Using an integer intermediate for %DIV and ordinary division to restore scale cleared all four findings.

These comparisons cover static diagnostics only. They do not establish runtime arithmetic equivalence.

## Check the effective RPG compiler settings

Use the settings from the RPG compiler listing. These examples assume the same local source tree and different native environments.

```sh
rpgiv check sources --rpgppopt lvl2 --tgtccsid 273 --compile-incdir none
rpgiv check sources --rpgppopt lvl2 --tgtccsid 37 --compile-incdir matched
```

- `--tgtccsid` describes the target, independent of the source file encoding. For declarations containing `@`, CCSID 273 produces a conditional finding. A synthetic IBM i 7.5 test with UTF-8 source and `@amount` produced RNF3301 and RNF0604 at 273 and severity 00 at 37. Check listing severity even when the command returns zero. The test does not establish a failure for `$` or `#` at 273. With an omitted value, `*JOB` or an unmodeled CCSID, declarations containing any of these three characters produce an incomplete check. Supply the effective number when known. This rule does not transcode source or validate every character.
- With `--tgtccsid 284`, declarations using `@` or `$` alone pass this check. Their IBM284 bytes match IBM037 (`7C` and `5B`). A declaration containing `#` leaves a `target-ccsid` gap for that name only. IBM284 encodes `#` as `69` and `Ñ` as `7B`. A byte difference alone cannot predict a compiler message. Confirm the result with the native listing for the effective target. See the [ILE RPG Reference on symbolic names](https://www.ibm.com/docs/es/ssw_ibm_i_75/pdf/sc092508.pdf#page=123) and [IBM's variant character table](https://www.ibm.com/docs/es/i/7.6.0?topic=considerations-runtime-character-set).
- `--compile-incdir` describes the **inner RPG compiler** search path for SQL units. Use `none` for an empty list, or `matched` only after confirming that the roots cover all relative copies. Omit it for unknown or mixed coverage. Locally resolved relative slash paths in active `/COPY` and `/INCLUDE` directives then produce an incomplete check. An empty list produces a conditional RNF0273 finding because the working directory may still resolve a path. Absolute paths, library members and missing local copies are outside this rule.
- Local `--include`, SQL preprocessor visibility and native RPG lookup are separate. In an IBM i 7.5 test, a unit in `sub/` copied `inc/test.rpgleinc` from the project root. With `RPGPPOPT(*LVL2)`, outer `INCDIR` alone left the RPG include list empty and produced RNF0273 and SQL9019. Passing the root through `COMPILEOPT('TGTCCSID(37) INCDIR(''/root'')')` resolved the copy. Substitute the actual IFS root and appropriate CCSID. See IBM's [CRTSQLRPGI reference](https://www.ibm.com/docs/en/i/7.5.0?topic=c-create-sql-ile-rpg-object).

Rust callers can pass a `check::Target` to `check::check_with_target`. The existing `check::check` treats both settings as unknown. Conditional findings exit with 1 and can block a trial. Incomplete checks alone exit with 3. The general SQL precompiler check remains incomplete even when both settings are known.

### SQL table naming

Pass the effective `CRTSQLRPGI OPTION` naming convention separately from `--rpgppopt`.

```sh
rpgiv check sources --rpgppopt lvl2 --naming sql
rpgiv check sources --rpgppopt lvl2 --naming sys
```

For simple unquoted table names in a static SELECT, `FROM QTEMP/T1` triggers SQL5016 with `--naming sql`. Use `QTEMP.T1` under SQL naming. With `--naming sys` the slash is accepted. Without a convention the checker reports an incomplete `sql-naming` check. The same rule covers JOIN, comma-separated tables and nested SELECTs. It does not check dynamic SQL, delimited identifiers, other object types or table existence.

A synthetic IBM i 7.5 comparison using identical UTF-8 input produced SQL5016 at line 3, column 32 under `*SQL`. Under `*SYS` the listing instead reported SQL1103 for the missing table. The local checker leaves SQL precompilation incomplete in both cases. See IBM's [SQL and system naming conventions](https://www.ibm.com/docs/en/i/7.5.0?topic=concepts-sql-system-naming-conventions).

## Run it before a local trial

Put the trial command after `--`. The trial starts only when the check finds no errors.

```sh
rpgiv check sources --rpgppopt lvl2 --report check.json -- python3 run_trial.py new-output
```

In PowerShell, quote operands that contain commas or asterisks.

```powershell
.\rpgiv.exe check .\sources --include .\shared `
  --member '*LIBL/COPYSRC,DATES=.\shared\dates.rpgleinc' `
  --catalog .\dds --rpgppopt lvl2 --report check.json -- py -3 run_trial.py new-output
$LASTEXITCODE
```

The trial needs no change. It starts without a shell, in the current directory, and its output goes to stderr. To launch a `.ps1` file, use `powershell -File trial.ps1` after `--`. If a trial blocks subprocesses, keep this order, with `rpgiv` outside.

To run the trial despite static errors, add `--run-anyway`. The exit code stays 1.

| Exit | Meaning |
| --- | --- |
| 0 | No errors, nothing incomplete, and the trial passed if requested |
| 1 | The static check found errors |
| 2 | Bad arguments, an unreadable file, or a trial that did not start |
| 3 | No errors, but some checks are incomplete |
| 4 | No errors, and the trial returned a nonzero code |

A pipeline should stop on 1, 2 and 4. Treat 3 as a list of inputs to supply or points to confirm on IBM i, not as a pass. Any unit with embedded SQL exits with 3 at best.

## Read the report

`--report FILE` writes JSON to a new file and never replaces one. `--json` prints the same document.

| Field | Content |
| --- | --- |
| `static_check` | `status` is `clean`, `incomplete` or `errors`. `errors.locations` counts each source position once, even when several units copy it. |
| `units[].findings` | Rule, expected IBM message, certainty, action, `file`, `line`, `column` and `included_from` |
| `units[].warnings` | Nonblocking diagnostics with IBM message, severity, operation location, declaration and suggested action. `static_check.warnings` counts all occurrences. |
| `units[].sql_risks` | Potential SQL0305 at a direct SUM projection with an unprotected host target. |
| `binding` | Optional comparison of selected strong procedure providers and references. Independent of `native.bind`. |
| `units[].symbols` | Recognized module exports, references and names with unknown external spelling. |
| `units[].programs` | One entry per external program call site with target, location, context and assumed availability. |
| `units[].printers` | Runtime printer inventory with declaration location, opening mode, simulated availability and optional risk. |
| `units[].incomplete` | What was not checked, why, and what to supply |
| `units[].interpreter` | Whether the local interpreter can load the unit. It is not a compile result. |
| `trial` | `status` is `not_requested`, `not_run`, `not_started`, `passed` or `failed`. |
| `native` | `sql_precompile`, `compile` and `bind`, always `not_run` |

`passed` only means that the trial returned 0. A trial that records known failures and still returns 0 also shows `passed`, so read its own results.

`definite` means the supplied source proves the error. `conditional` means a missing copy or description could change the answer. Both count as errors.

## Check mixed fixed and free RPG against DDS

Supply the corresponding physical or logical DDS descriptions with `--catalog`. For example, run `rpgiv check sources --catalog descriptions --rpgppopt lvl2 --naming sys --tgtccsid 37`. A names-only JSON catalog cannot establish lengths or key order. The checker reads scalar A, P and S widths and decimal positions and uses the K records in declaration order. A simple PFILE or FORMAT reference can inherit fields from a matching record format. Supply the logical key order explicitly.

| Code | Check |
| --- | --- |
| RNF0312 | Locate an unmatched opening parenthesis after joining fixed extended factor 2 continuations across fixed comments. |
| RNF0530 | Flag an unsigned integer literal outside 1 through the declared literal DIM bound of an unqualified array in a calculation. |
| RNF7073 | Compare each known KFLD with its corresponding DDS key when the KLIST is used. |
| RNF7078 | Compare a simple named key with the first DDS key. |
| RNF7021 | Compare the search field of a fixed LOOKUP with a DIM array element. |
| RNF7056 | Check a numeric TIME result for 6, 12 or 14 digits and zero decimal positions. |
| RNF7030 | Check KFLD and O field names, including the base name of ARR(1). |
| RNF7406 and RNF7407 | Distinguish incompatible input families from different decimal scales. Neither case implies RNF6033. |
| RNF7408 | Compare 4B and 9B inputs at the precision selected by EXTBININT. |
| RNF6033 and RNF7408 | Flag potentially incompatible declarations sharing a name after an external I rename. |

Unqualified EXTNAME structures contribute scalar field types, including simple PREFIX and EXTFLD renames. Local or qualified files contribute access keys without exposing implicit fields. A fixed `*LIKE DEFINE` makes the result name visible even before the card occurs. A free CHAIN in a procedure can use a global alias or key list. The checker follows simple LIKE chains after collecting declarations. See the [synthetic controls](../tests/mixed_checks.rs).

When external input descriptions disagree after I renaming, the checker uses the widest CHAR or the greatest precision within the same decimal representation and scale. This recovery heuristic keeps the original DDS keys for each file and still flags incompatible inputs. It does not predict how every compiler resolves invalid declarations. Explicit scalar declarations retain their types. A visible simple LIKE or DEFINE declaration takes precedence over an implicit file input with the same name. The checker resolves the base first, then compares each file mapping against the inherited type. If the base is unknown, an implicit field cannot supply a substitute type. A global alias created with `*LIKE DEFINE` keeps the type of its base when used with a local file and a renamed format. Local record receivers do not replace global key fields. Key checks include keyed DELETE and simple LIKE members of unqualified structures. A [KFLD null indicator](https://www.ibm.com/docs/en/i/7.5.0?topic=codes-kfld-define-parts-key) in factor 2 does not change the order of the result fields.

A bare argument such as `setll value stock;` uses the declared key attributes. For a parenthesized list such as `setll (value) stock;` or `chain (id:region) stock;`, the checker allows different lengths within the character or decimal family. A longer argument may overflow at runtime. With [EXPROPTS(*STRICTKEYS)](https://www.ibm.com/support/pages/rpg-cafe-option-stricter-rules-keys) in CTL-OPT or a fixed H specification, it checks character length or both whole and fractional decimal capacity. This covers lists of plain names only. It does not evaluate computed expressions, CCSIDs or %KDS.

Inspect `units[].key_trace.checks` in JSON to compare individual operations with a listing. Each entry identifies the operand, target, source position, optional KFLD component, one-based key ordinal and known types. The fields `like_source`, `parenthesized` and `strict_keys` show the immediate LIKE or DEFINE operand and the key rules used. For an alias, `declared_at` points to its declaration and `type_origin` points to the root declaration or input mapping. `target` preserves the written file or format name. `target_file` identifies the unique owning RPG file when available, so a file and its renamed format can be grouped together. The status is `match`, `convertible`, `mismatch`, `unknown_target`, `unknown_key_type` or `unknown_operand_type`. Unknown types do not generate a mismatch. The trace covers recognized named operands only. Each unit retains the first 4,096 comparisons and counts additional entries in `key_trace.omitted`. The cap does not suppress diagnostics.

Use `static_check.occurrences` to separate the following local diagnostic categories. Their sum equals the number of findings, including conditional ones. These categories describe findings. They cannot establish the number of independent causes or the native severity distribution. `static_check.errors.locations` counts distinct combinations of rule, source file, line and column. Multiple subfield conflicts can point to a single declaration.

- `primary` includes the first RNF6033 per conflicting shared name, the first RNF7073 for a KFLD in a given scope and target, and findings without a known relationship.
- `derived` marks each RNF7408 input mismatch linked to the shared field declaration. Check the related definition before changing individual inputs.
- `repeated` marks later RNF7073 uses of the same KFLD in that scope against that target. Each finding retains the KFLD position and records the operation in `used_at`. The target here is the written name, so a file and its format are separate targets. `static_check.klist_mismatch_sites` counts operation positions including the copy expansion path. `static_check.klist_source_sites` counts physical source positions without the expansion path. One operation in a member included twice gives one source site and two expanded sites. Several bad components at one operation count as one use site.

For comparison with listings that report only the first failing KFLD per operation, use `static_check.klist_mismatch_uses`. The trace marks that component with `first_klist_mismatch`. The remaining components still appear as findings and count toward `static_check.klist_additional_mismatches`. For example, two bad components at four operations produce four affected uses and four additional mismatches.

Classification is per unit. The checker does not infer a unique root cause for unrelated messages or count identical native listing events automatically.

Unknown widths are skipped. The checker does not evaluate dynamic indices, qualified array references, computed dimensions, general expressions, join files, complex DDS references, or all input and output specifications. Findings for layout comparisons are conditional and do not reproduce native message counts. Check the compiler listing for the actual target. See IBM's [input overrides](https://www.ibm.com/docs/en/i/7.4.0?topic=files-using-input-specifications-modify-external-description), [output field names](https://www.ibm.com/docs/en/i/7.4.0?topic=files-using-output-specifications) and [TIME formats](https://www.ibm.com/docs/en/i/7.5.0?topic=codes-time-retrieve-time-date).

## Compare selected binding providers

Use `rpgiv check sources --unit helper.rpgle --bind-inventory selected.json --json` to check one proposed link. Choose only the modules that belong in that link. Each selected source contributes its own exports automatically. List additional **selected** providers in `selected.json`. Do not list every candidate in a binding directory or repeat a source module as a provider.

```json
{
  "providers": [
    {"name": "LAB/RUNTIME", "strong": ["system", "calculate"]}
  ],
  "references": ["calculate"]
}
```

The optional `references` list supplements calls found in source. An empty `providers` array explicitly selects no additional definitions. Without an inventory the binding status stays `unverified`. The native binder always remains `not_run`.

For example, a free-form `DCL-PROC JxSystem EXPORT` with a matching `DCL-PR JxSystem EXTPROC('system')` exports `system`. The example inventory supplies a second strong definition, so `binding.symbols.system` reports `duplicate_strong` and possible CPD5D03. In the IBM i 7.5 laboratory example, the binder ended with CPF5D05. Changing the provider symbol to `SYSTEM` avoids that collision. An exact match from a single provider is `unique`. A reference without a matching definition is `unresolved`. An unused prototype alone creates neither a definition nor a reference. See IBM's [duplicate symbol rules](https://www.ibm.com/docs/en/i/7.5.0?topic=resolution-duplicate-symbols).

The comparison covers simple free-form procedure exports, literal external names and direct calls through EXTPROC prototypes. It does not resolve dynamic names, `*DCLCASE`, fixed P specifications, weak exports, binder options, directory selection order or signatures. Supply exact external spellings. Inspect `binding.status` separately for `issues`, `unverified` or `no_conflicts`. This comparison does not affect static error totals, exit codes or trial gating. A conflict-free inventory cannot establish native link success.

## Inspect nullable aggregates

`rpgiv check sources --naming sys` reports a runtime SQL0305 risk when a direct SUM in SELECT INTO has no corresponding null indicator. The scan pairs top-level projections and targets in order. COUNT, a surrounding COALESCE and indicator targets do not trigger this rule. This is a syntactic check. It does not evaluate predicates, infer nullability through expressions or inspect cursor fetches. It leaves the SQL precompiler gap, warning totals and exit status unchanged. The [execution subset](../README.md) is narrower than the scanner.

## Check external programs before a trial

A successful static check can still leave runtime dependencies unresolved. For a call to `evalua(n)` declared with `dcl-pr evalua extpgm('LABX0001');`, inspect the target `LABX0001`. A file of that name in the DDS catalog cannot satisfy a call to a program object.

```sh
rpgiv check sources --catalog descriptions --json
rpgiv check sources --program LABX0001=missing
rpgiv check sources --program LABX0001=available
```

Each repeatable `--program` option applies to a known target name across units, case-insensitively. A missing program reports a possible MCH3401 (type X'0201') only if the call is reached. This assumption affects the inventory alone. It does not change static diagnostics, trial gating or exit codes. No IBM i object lookup occurs.

The checker inventories direct EXTPGM calls, CALLP, CALLP(E) and fixed C-spec CALL. It preserves repeated sites and copy origins. A bare EXTPGM uses the prototype name. A variable target stays `unverified` with a null `name` and a `dynamic_target`, even if a scenario names the variable. The checker does not evaluate expressions or resolve library lists. Entry interfaces, unused prototypes, bound procedure calls and SQL calls do not create program dependencies.

The `conditional` flag marks calls inside structured blocks (including loops and subroutines) or conditioned by fixed indicators. The `in_procedure` flag identifies procedure bodies. Neither flag establishes reachability. An unguarded call can still be skipped by an earlier return.

## Check printer dependencies before a trial

A program-described file such as `dcl-f QPRINT printer(212) usage(*output);` can pass static checks and still fail at the implicit OPEN. Check the job library list and any overrides before running the program. A DDS catalog supplies descriptions only. It cannot establish runtime availability. See IBM's [rules for file names](https://www.ibm.com/docs/en/i/7.5.0?topic=considerations-rules-file-names).

```sh
rpgiv check sources --json
rpgiv check sources --printer QPRINT=missing
rpgiv check sources --printer QPRINT=available
rpgiv check sources --printer QPRINT=redirected
```

The default state is `unverified`. Each repeatable `--printer` option sets the assumed state of a logical RPG file name across the selected units. A simulated missing file with implicit opening reports the risk of CPF4101 reason 03 and RNX1216. These messages are possible outcomes observed in a lab. The checker does not predict the exact native failure. An available or redirected file is a scenario assumption. No actual override, print job or network request occurs.

The inventory covers free-form PRINTER definitions, fixed F cards and LIKEFILE references to previously declared printer files. Templates do not open. The opening mode distinguishes `program_entry`, `procedure_entry` and `explicit` (USROPN). An explicit OPEN can still fail later. Existing USROPN diagnostics apply independently. The checker does not resolve EXTFILE expressions, trace procedure reachability or simulate the spool. A Rust caller can use `Printer::assess` on the unit's printer entries.

Runtime inventory never changes static counts, exit codes or trial gating. Check `units[].printers` separately even if the static status is clean. The inventory remains available when the interpreter cannot execute the source.

## Nonblocking warnings

Severity 10 warnings appear as `WARNING` in the terminal and separately from errors in JSON. A complete check with only warnings keeps status `clean`, runs the requested trial and exits 0 if it succeeds. Missing descriptions, errors and failed trials retain their usual exit codes.

- **RNF5287** (`test-date-width`). For example, `test(de) *ymd stamp;` with `dcl-s stamp zoned(8:0);` supplies eight digits for a six-digit date. Verify the intended year width. For a fixed DS member the checker reads the inclusive range in columns 26–32 and 33–39, the type in 40 and decimal places in 41–42. With no explicit type, zero decimal places indicate zoned storage and blank decimal places indicate character storage. The same warning applies to fixed TEST(DE) with *YMD in factor 1 and the date in the result field. This check follows simple LIKE chains to PACKED or ZONED fields with literal precision and zero scale. It covers BASED variables derived from unqualified template subfields across copies. It does not infer widths from cyclic or adjusted LIKE references. See IBM's [TEST reference](https://www.ibm.com/docs/en/i/7.4.0?topic=codes-test-test-datetimetimestamp).
- **RNF5277** (`input-only-no-lock`). For example, `chain(n) (1) items;` uses the no-lock extender on a file without update access. Both `usage(*input)` and `usage(*input:*output)` trigger this warning. Output access allows adding records and does not imply `*UPDATE`. The checker recognizes CHAIN, READ, READE, READP and READPE with named free-form files (including one LIKEFILE parent) and fixed input DISK files. The target can also be a unique catalog record format, including a simple RENAME. Each operation with N has its own warning, independent of key mismatches. It leaves update files alone. See IBM's [file operations reference](https://www.ibm.com/docs/en/i/7.4.0?topic=operations-file).

These checks cover free-form operations. They do not infer date widths from DDS or resolve file operands given as record format aliases.

## What it checks

| Rule | IBM message | Condition |
| --- | --- | --- |
| `procedure-export-argument` | RNF1507 | The [free-form procedure statement](https://www.ibm.com/docs/en/i/7.5.0?topic=specifications-free-form-procedure-statement) accepts plain `EXPORT`. Use `DCL-PR nombre EXTPROC('nombre')` for an explicit external name or `EXTPROC(*DCLCASE)` for declared case. [Data definitions](https://www.ibm.com/docs/en/i/7.5.0?topic=keywords-exportexternal-name) have a separate EXPORT syntax. |
| `invalid-rpg-digits` | RNF0604 | IBM i 7.5 rejected `%DIGITS` in an RPG expression. For a six-digit nonnegative integer, `%editc(%dec(total:6:0):'X')` compiled in the synthetic comparison. Verify formatting for your data. |
| `external-name-case` | RNF3523, RNF2120 | A literal in `EXTNAME` or `EXTDESC` contains lowercase letters |
| `external-name-constant` | RNF0202 | A free-form external name is neither a literal nor a named constant |
| `usropn-without-open` | RNF7062 | A file has `USROPN` and its scope has no `OPEN` for it. `TEMPLATE` is not involved. |
| `input-prefix-length` | RNF4307 | A global unqualified input disk file declared with DCL-F produces an implicit name longer than 14 characters after PREFIX. |
| `template-file-keyword` | | One declaration combines `TEMPLATE` with `USROPN` or another keyword that `LIKEFILE` does not inherit. `RENAME` and `PREFIX` are valid. |
| `template-file-use` | RNF0655 | An operation uses a template file |
| `template-use` | RNF0655 | A template is used as storage. `%SIZE` and `%ELEM` are valid anywhere. `%LEN` and `%DECPOS` are valid only in definitions. |
| `file-field-is-template` | RNF0655 | A global file brings in a field with the name of an unqualified template. Needs a catalog, and is always conditional. |
| `prototype-field-collision` | RNF0516 | An EXTPGM prototype and an explicit unqualified subfield share a case-insensitive name in the same scope. A matching PR/PI pair is allowed. |
| `undefined-field` | RNF7030 | A simple field in `%DECPOS` or a free-form `CHAIN` or `SETLL` key is unresolved. Conditional. Missing copies or descriptions leave the name incomplete. |
| `global-decpos-scale` | RNF3320 | A local PACKED or ZONED declaration uses `%DECPOS` on a global field or a local template derived directly from it. Conditional. Check the keyword in the listing, including severity 20 messages. |
| `likefile-keyword` | RNF2577 | A file declared with `LIKEFILE` also specifies `RENAME` or `PREFIX`. These belong on the parent. |
| `file-parameter-parent` | RNF7535 | A direct file argument and a prototype's LIKEFILE parameter have different RPG parents. Conditional. |
| `record-format` | | `RENAME` or `EXTNAME` names a format that the catalog does not have |
| `undefined-reference` | | `LIKE`, `LIKEDS`, `LIKEREC` or `LIKEFILE` names something not declared |
| `template-host-variable`, `undefined-host-variable` | SQL0312 | An SQL host variable is a template or is not declared |
| `sql-host-like` | SQL0312 | A host variable uses a direct or transitive `LIKE(name)` with an unresolved base. Conditional, reason 1. The report links the SQL use to the declaration. |
| `sql-preprocessor` | SQL0312 | The given `RPGPPOPT` hides the copy that declares a host variable |
| `host-structure-array` | SQL5011 | A multiple-row `FETCH` (literal count or host count) targets a structure without `DIM` or `OCCURS` (reason 21). Both FETCH rules point to the use and the declaration. |
| `host-array-elem-dimension` | SQL5011 | A multi-row fetch uses an array with `DIM(%ELEM(...))`. Conditional, observed as reason 22 in IBM i 7.5. Check the actual storage capacity and use a literal or an earlier numeric constant. |
| `trailing-statement` | RNF5508 | Extra tokens follow a free-form RPG statement on the same line. Conditional, observed on IBM i 7.5. |
| `structure`, `directive` | | Unbalanced blocks, procedures, structures, literals or `/IF` groups |

An empty message column means that no public source confirmed the identifier.

### Procedure scope and file parameters

A local file exposes its record formats to `LIKEREC` within the procedure. Its fields do not become standalone variables. Use a record data structure for I/O. A global template field can still trigger RNF0655 when used directly as storage. See IBM's [file description specifications](https://www.ibm.com/docs/en/i/7.4.0?topic=specifications-file-description).

The checker applies PREFIX replacement before counting characters. A four-character prefix and a ten-character column fit. A five-character prefix on the same column exceeds the limit unless it replaces at least one character. The checker reports each rejected column at the file declaration even when unused. Other fields remain visible. A BASED view that relies on a rejected name may also trigger RNF7030. The 14-character limit excludes EXTNAME subfields. Synthetic checks cover names up to 46 characters. Local and qualified files remain outside this rule.

For a parameter defined with `LIKEFILE(parent)`, compare the RPG parent used by the caller with the one used in the prototype. Referencing the same DDS object and copying attributes such as QUALIFIED and BLOCK does not establish a common parent. In the synthetic IBM i 7.5 comparison, `dcl-f tfile likefile(myT) extfile('TFILE');` compiled both with and without EXTFILE. Putting RENAME or PREFIX on the derived file produced RNF2577. The checker compares simple named file arguments in parenthesized calls, following one explicit LIKEFILE link. It does not validate forwarded parameters or full signatures. See the [ILE RPG Reference, LIKEFILE](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=508).

The scale check covers the direct form `packed(precision:%decpos(x))` and its zoned counterpart. A synthetic IBM i 7.5 comparison reported RNF3320 for a local zoned subfield referencing a global numeric field. A local template declared with `like(x)` still produced RNF3320 when `x` was global. A concrete local numeric operand, a confirmed literal scale or a global `dcl-c scaleX %decpos(x);` used as `zoned(63:scaleX)` cleared the diagnostic. The check follows one previously declared local template and leaves ordinary expressions alone. This scale rule does not calculate the resulting scale or predict secondary compiler messages.

### Trace SQL host types

For example, if `dcl-s fld like(itemCode) based(ptr);` supplies `:fld` to SQL, a missing `itemCode` can prevent the precompiler from recognizing the host variable. The same check applies to `CONST` interface parameters. Each affected SQL use produces a conditional finding, even when the missing name could come from an unavailable external description. This can block a local trial.

Supply the defining copy or catalog and check again. Resolving the name clears this specific finding. It does not establish the actual type, pointer validity or SQL compatibility. The checker follows simple `LIKE(name)` chains across copies and templates. For example, when `fld` uses `LIKE(temp)` and the template uses `LIKE(itemCode)`, the finding names `itemCode` and links to the declaration of `fld`. Each link resolves in its declaration scope. A local name cannot change the meaning of a global template. Qualified subfields and ambiguous declarations are outside this rule. Cycles stop propagation and are not diagnosed as missing types.

## Supply the missing inputs

- **Copies.** Operands are matched without regard to case, with `/` or `\`, in the checked directory, then each `--include`, then the directory of the requesting file. `LIB/FILE,MEMBER` also matches `FILE/MEMBER.rpgleinc`. Use `--member NAME=PATH` for anything else.
- **External descriptions.** `--catalog DIR` reads DDS files named `FILE.pf`, `FILE.lf` or `FILE.dds`, and JSON such as `{"STOCK": {"STOCKR": ["SKU", "UNITS"]}}`. Without them, fields and formats appear under `external-description`.
- **Conditions.** `*ILERPG` is defined. Other conditions with an asterisk, such as `*V7R6M0`, are read as not defined and reported under `condition`. Pass `--define` for each one that applies.
- **Precompiler option.** Without `--rpgppopt`, host variables declared in copies are reported under `sql-preprocessor`.

## Limits

- The scanner covers `**FREE`, column-limited free form, and F, D, P and C specifications. Selected I renames and O field references are checked. The I/O gap stays open for all other semantics.
- It does not fully validate types, expressions, prototypes, parameter lists, most keywords, SQL syntax or binding.
- Selected synthetic programs were checked against IBM i 7.5. Other message numbers come from documentation and listings. The scanner cannot establish a successful native build. The compiler may report another number or several messages for one cause. Do not match reports by counting messages.
- `external-name-case` assumes objects with ordinary uppercase names. Put an extended name in double quotes inside the literal.

### SQL boundaries and qualified hosts

For `FETCH ... FOR :bounds.lim ROWS INTO :holder.batch`, the scanner recognizes a dotted count and checks the declared member `batch` rather than inferring its shape from `holder`. If the member layout cannot be resolved, the report records a `fetch-target` gap. The check does not establish the runtime count or allocated capacity.

The scanner keeps internal semicolons inside nested SQL BEGIN blocks, including labeled blocks and quoted labels. It distinguishes control labels from host variables. Two ordinary RPG statements on one line can produce RNF5508. Code after an outer SQL terminator instead produces a local `sql-trailing-code` entry in `incomplete`, without an IBM message or a compile error.

In a synthetic IBM i 7.5 comparison, both layouts compiled with severity 00. In `exec sql values 1 into :qty; qty=2;`, the generated RPG showed the assignment only in a comment. The next executable assignment was `qty=3;`. Moving `qty=2;` to a separate line preserved it as executable RPG. Keep following code on its own line and inspect the precompiler output before relying on it.

With either `FOR :qty ROWS` or `FOR :bounds.lim ROWS`, an undimensioned destination DS produced SQL5011 reason 21 at severity 30. The corresponding `DIM(9)` cases compiled with severity 00.

The scanner does not validate SQL label matching or the full SQL PL grammar.

The checker reports one RNF1507 location at the opening parenthesis of each invalid procedure EXPORT. The synthetic IBM i 7.5 listing for `EXPORT(*DCLCASE)` contained two severity 20 messages for that one error. The rule does not verify binder symbols or case-sensitive linkage.

The `%DIGITS` check matches an RPG token outside comments, literals and embedded SQL. It does not infer compiler errors from unsupported interpreter functions. The synthetic IBM i 7.5 listings showed RNF0604 at severity 20 and a secondary severity 30 diagnostic, RNF7416 for direct assignment or RNF7421 for concatenation. The checker reports the common token error only. In the direct assignment check, both native commands returned zero. The listing showed maximum severity 30 with `%DIGITS` and 00 with `%EDITC`. Inspect the listing even when the command succeeds.

## Sources

The rules were written from these documents. No code was copied from any project.

- ILE RPG Reference SC09-2508, V6R1: [TEMPLATE, LIKEFILE, USROPN, EXTNAME and LIKEREC](https://public.dhe.ibm.com/systems/power/docs/systemi/v6r1/en_US/sc092508.pdf). The current edition is the [7.6 reference](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=448). Its site refused automated downloads, so compare any rule you depend on with that edition.
- ILE RPG Programmer's Guide SC09-2507, V6R1: [copy file search](https://public.dhe.ibm.com/systems/power/docs/systemi/v6r1/en_US/sc092507.pdf).
- Embedded SQL Programming, V6R1: [RPGPPOPT and host structure arrays](https://public.dhe.ibm.com/systems/power/docs/systemi/v6r1/en_US/rzajp.pdf).
- IBM Support: [why use the TEMPLATE keyword](https://www.ibm.com/support/pages/why-use-template-keyword).
- Message texts seen in public threads: [RNF7062](https://archive.midrange.com/rpg400-l/200406/msg00512.html), [RNF2120](https://archive.midrange.com/rpg400-l/202001/msg00093.html), [RNF0655](https://archive.midrange.com/rpg400-l/201306/msg00119.html), [RNF0202 and RNF3523](https://archive.midrange.com/rpg400-l/202404/msg00081.html).

These open-source repositories were read, never executed. Their RPG sources served as a control for false positives.

| Repository | License | Commit | Use |
| --- | --- | --- | --- |
| [codefori/vscode-rpgle](https://github.com/codefori/vscode-rpgle) | MIT | `3ef9ac1` | Ideas for one-line declarations and variables named like operations, plus control sources |
| [tom-writes-code/rpgle-repl](https://github.com/tom-writes-code/rpgle-repl) | MIT | `88c64cf` | Control sources. They exposed quotes inside SQL comments. |
| [OSSILE/OSSILE](https://github.com/OSSILE/OSSILE) | MIT | `2da15df` | Control sources |
| [IBM/ibmi-company_system](https://github.com/IBM/ibmi-company_system) | MIT | `37bb912` | Control sources |
| [IBM/ibmi-tobi](https://github.com/IBM/ibmi-tobi) | Apache-2.0 | `5097923` | Control sources |
| [IBM/vscode-ibmi-testing](https://github.com/IBM/vscode-ibmi-testing) | Apache-2.0 | `6edd2e0` | Control sources |
| [smeup/jariko](https://github.com/smeup/jariko) | Apache-2.0 | `c16003a` | Control sources. They exposed vendor directives in column 7. |
| [rpgleparser/rpgleparser](https://github.com/rpgleparser/rpgleparser) | See its LICENSE.md | `1cd596d` | Control sources |

### Shared data pointers between modules

Run `rpgiv check DIR --catalog DDS_DIR --objtype module --tgtccsid 37` with the driver and its services in the same input group. Provide typed DDS, since a list of field names cannot establish a byte width. Library callers can pass the checked units to `check_shared_storage(&mut units)`.

The conditional finding `based-storage` is a local check and counts towards the CLI error total. It carries no IBM message ID. Both native compilations in the reported IBM i 7.5 comparison succeeded. The failure occurred at runtime. The check matches a direct global `P = %addr(X)` to a `BASED(P)` view by shared structure and pointer name. It compares the resolved scalar types including precision, scale and storage width. A cycle driver's unqualified file field declared as 5S 0 supplies PACKED(5:0) to LIKE (3 bytes). An EXTNAME template preserves ZONED(5:0) (5 bytes).

The [synthetic regression](../tests/pointer_storage.rs) demonstrates `link_modules(driver, &[service], &fixture.members)`. Supply the DDS under `DDS:STOCK`, rows in `fixture.tables`, named CHAR entry parameters in `fixture.context` using uppercase names, and the output buffer in `fixture.observe`. The driver exports an aligned structure containing pointers and indicators. The service imports the same ordered members and uses scalar templates. In this scenario `packed(%len(key):%decpos(key)) based(pk)` aligns the view with the driver. A zoned write over packed storage marks the target invalid until overwritten. The next numeric read reports MCH1202 at the consuming statement. This bounded model does not overwrite adjacent storage.

The CLI runs individual programs. Linked execution uses the Rust API. The [module storage tests](../tests/native_storage.rs) exercise the following observations from synthetic IBM i 7.5 listings.

| DDS | Unqualified input field | EXTNAME subfield (default DDS format) |
| --- | --- | --- |
| 9B 0 | Packed 9 digits, 5 bytes. With EXTBININT(*YES), packed 10 digits, 6 bytes | Binary 9 or integer 10, 4 bytes |
| 4B 0 | Packed 4 digits or 5 with EXTBININT(*YES), 3 bytes | Binary 4 or integer 5, 2 bytes |
| 11S 2 | Packed, 6 bytes | Zoned, 11 bytes |
| L with DATFMT(*USA) or DATFMT(*EUR) | 10 bytes with slashes or periods, respectively | ISO, 10 bytes with hyphens |
| L with DATFMT(*DMY) | 8 bytes, slash separator | ISO, 10 bytes |
| T with TIMFMT(*HMS) | 8 bytes, colon separator | ISO, 8 bytes with periods |
| Z | 26 bytes | 26 bytes |

For an EXTNAME subfield the checker reads DATFMT and TIMFMT on the DDS field line. An implicit input field uses the module options. For example, a TIME(*HMS) subfield and a TIME(*ISO) input both occupy eight bytes but use different separators. A LIKE declaration retains the selected layout. The checker handles the default separators for ISO, JIS, USA, EUR, DMY, MDY and YMD dates and ISO and HMS times. It does not resolve format keywords on continuation lines or custom separators.

The static checker compares date and time formats even at equal widths. A mismatch can cause an invalid date or time on access. This check does not validate the bytes. Linked execution uses the same format definitions when assigning `%DATE()` to an aligned structure member. Set `fixture.date` to a valid ISO calendar date. An explicit field format such as `date(*eur)` takes precedence over the module's DATFMT. For example, 2024-02-29 becomes 29.02.2024 in EUR and 02/29/2024 in USA. DMY, MDY and YMD reject dates outside [IBM's two-digit year range](https://www.ibm.com/docs/en/i/7.6.0?topic=formats-date-data-type) of 1940 through 2039. Reading a mismatched BASED view still exposes the underlying bytes without calendar conversion.

Each module resolves its own options. A pointer can read the beginning of the next field without an exception. For example, an ISO view of an eight-byte date followed by a time can read `24/12/2623`. In the linked runtime supply `fixture.date` as YYYY-MM-DD and `fixture.context` entries TIME (HH:MM:SS) and TIMESTAMP (26 characters). This models simple consecutive fields in an aligned structure. A wider read fails if the next field is unavailable.

The local `prototype-storage` finding compares same-name prototypes and exported interfaces, including reference, CONST, VALUE and return slots. It carries no native message ID. Use `storage_links(&provider, &consumer)` to inspect unambiguous layouts. The methods `read_temporal` and `transfer_numeric` replay individual transfers using caller-supplied bytes or a decimal string of the declared scale. A standalone transfer does not execute procedure bodies.

For a layout-only service file, use matching control options in both units and a unique prefix, for example `dcl-f meta usage(*input) usropn extdesc('EVENTS') prefix('m_');` and `dcl-s day like(m_day) template;`. Check the remaining file and template names for collisions (RNF0655). The verifier looks for OPEN (RNF7062) and CLOSE (RNF7534) in source, including uncalled procedures. Executing OPEN or CLOSE on these layout-only files is unsupported. Guard program-only control keywords for module builds (RNF1324). Deriving packed attributes directly from an input field can trigger RNF3320. A column-one free-form copy needs its own `**FREE` marker. Fixed H cards retain their columns.

Scope is limited to the tested direct bindings, simple declarations, ISO external temporal fields and the binary precisions above. Provide typed DDS in the members map at link time. Binary and temporal projections supply layout metadata only. General disk I/O on those formats, arbitrary ABI padding, indirect pointer flows, all compiler options and complete multi-file SQL workloads remain outside this model. Native statement numbers may differ from expanded source lines. A clean check cannot establish pointer safety.

### Local comparison with the supplied IBM i 7.5 observations

The 2026-12-24 comparison ran 68 synthetic linked scenarios locally. Four binary combinations failed on the packed read and two explicit packed controls passed. Six invalid zoned transfers failed and 18 decimal controls passed, including positive, negative and zero values. Of 32 prototype calls, eight incompatible transfers failed and 24 compatible controls passed. All six temporal scenarios completed, including the two silent date overreads. For a field with two decimal places, the zero value rendered by %CHAR was `.00`.

The six prefixed multi-file configurations were checked statically. Adding the SQL unit left the SQL precompiler check incomplete in each case. The full prefixed workload was not executed end to end. The local tests do not establish ABI compatibility beyond these cases.


### Procedure file parameters and explicit subfields

A LIKEFILE parameter on a procedure interface takes precedence over a global file of the same name when forwarding the parameter to another prototype. A different file parent can still trigger RNF7535.

An explicit unqualified subfield followed by a standalone template of the same name is a candidate for RNF3316. Repeating an explicit subfield in two unqualified template structures is a candidate for RNF3315. The checker reports conditional findings without assigning a native severity. These rules also apply after copy expansion.

For unqualified templates, an EXTNAME field followed by a scalar or written subfield can produce RNF3316 or RNF3315 respectively. When the written definition comes first, the collision is reported at the external declaration as RNF3804. The selected record format determines which fields participate.

For shared input names, a fixed character field followed by a DDS VARLEN field produces RNF7455. The opposite order produces RNF7456. The checker recognizes VARLEN on the DDS field line. This check does not simulate variable-length record storage.

The storage comparison also matches standalone global pointers by name with bare EXPORT and IMPORT. An exported pointer to a zoned EXTNAME subfield and an imported packed view of the same precision can produce a based-storage risk. The finding predicts a possible decimal data error, without executing the native instruction.

### Optional comparison with native evidence

The default suite includes a self-contained test of overlapping file and EXTNAME fields, direct pointers and LIKE copies. To compare a separate trusted synthetic bundle against the CLI, run the following from the repository root.

```sh
RPGIV_NATIVE_CASES=/path/to/bundle cargo test --locked --test native_evidence -- --ignored --nocapture
```

Each case directory supplies `src/`, `cat/` and `esperado.json`. The runner reads `define`, `copias` (member to source file) and `unidades` (source file to expectations). It compares each unit's `codigos` and the names in `vistas_con_otro_formato` against RV_ views. It permits missing secondary messages RNF7503, RNF7416, RNF7421 and RNF7536. It checks the reported names, not native severity, statement numbers or execution results. The counted format uses a map of message IDs to counts in `codigos` and checks `vistas_con_otro_atributo`. It uses system naming when `define` is absent. It also treats RNF7030 as secondary and checks exact counts for primary messages. The bundle stays outside the repository. The test runs the local CLI and requires no IBM i connection.
