# Require independent catalog evidence for every migration

A local checker trusts the field descriptions it receives. For example, a stale
`PACKED(7:0)` description makes `%div(row.qty:1)` look valid. The approved
`PACKED(7:2)` description exposes RNF0551. Both fields occupy four bytes.
Counting files, comparing lengths or requiring zero diagnostics misses the problem.

## Try the synthetic case

Build this unreleased command from the repository root. The example uses a
public test digest. Never reuse it as a production policy.

```sh
cargo build --locked
export RPGIV_ENVIRONMENT=LAB
export RPGIV_APPROVED_SHA256=f27bbe72bc29e2ad2bb8a3232bcbf85873a806c02f0e91afbbf36b3e98befb99
target/debug/rpgiv approve examples/approval/candidate examples/approval/reference.json > report.json
```

Expect exit 0, one analyzed unit, one copy, provider `LAB/PARTS` and three
verified files. The example explicitly converts the quantity with `%int`
before division. Use that correction only if truncation is intended.
To exercise rejection, copy the candidate directory elsewhere and change
`scale` from 2 to 0 in its catalog. Keep the reference and pin unchanged.
Expect exit 3 and a difference at `/objects/0/fields/0/scale`.
Run `cargo test --locked trusted_scale_drives_division` for the original
expression, the misleading clean result, the diagnostic and the corrected case.

## Prepare the reference outside the candidate job

1. Have an independent reviewer obtain DSPFFD and DSPFD *RCDFMT evidence from
   the intended compilation environment. Preserve the original listings, job,
   extraction time, effective library order, overrides, compiler options and
   source revision in a protected evidence store. Resolve homonyms there.
   Reject inferred fields and missing metadata. Refresh evidence on any
   environment change, even before expiration.
2. Normalize the confirmed descriptions using the [sample catalog](../examples/approval/candidate/catalog.json).
   Record the environment, job, extraction time in Unix seconds, target CCSID
   (37, 273 or 284), naming (SYS or SQL), preprocessor (NONE, LVL1 or LVL2)
   and conditional definitions. List applicable overrides as
   `{"file":"PARTS","target":"LAB/PARTS"}`. An override selects a qualified
   provider for an unqualified request. Otherwise the first library wins.
3. Include each consumed object once, qualified by library, with one record
   format, its 13 hexadecimal level characters, ordered fields and key names.
   Use uppercase system names. For each field supply a one-based byte position,
   byte count, digits, scale and CCSID. A means fixed character with zero
   digits and scale. P uses floor(digits / 2) + 1 bytes and S uses one byte
   per digit. Include the optional field `alias` where applicable. A logical
   file may specify a qualified `base` with an identical inherited layout.
   Include every such ancestor. Do not flatten joins or discard attributes
   the model cannot express.
4. Review the complete build inventory independently. Populate the
   [reference manifest](../examples/approval/reference.json) with that catalog,
   reviewer, expiration in Unix seconds, every unit and each unit's expected
   request-to-provider mappings. Record every active copy edge by including
   file (`from`), exact operand, resolved file and digest. Multiple edges can
   share one member. Use empty arrays for absent dependencies. The checker
   still analyzes the unit and requires the catalog and environment evidence.
5. In the independent review job, compute lowercase SHA-256 over the exact
   approved bytes of each source, member and normalized catalog. Record them
   in the manifest. Review the finished manifest, hash its exact bytes and
   store that digest and environment in protected CI variables. Keep the
   approved manifest outside the candidate directory. Never generate the
   trust anchor from a candidate during validation. Whitespace and line
   endings affect digests.

## Enforce the result in CI

Use a protected job definition, trusted executable, read-only inputs and
a fresh report path outside the snapshot. Supply the two variables from
protected policy. The candidate cannot select a second catalog directory,
include path or replacement member through command options.

```sh
set -eu
rpgiv approve "$SNAPSHOT" "$REFERENCE" > "$REPORT"
jq -e --arg pin "$RPGIV_APPROVED_SHA256" --arg env "$RPGIV_ENVIRONMENT" '
  .scope == "local_catalog_gate" and .approved == true and .rc == 0
  and .stable == true and .reference_sha256 == $pin and .environment == $env
  and .coverage.analyzed_units == .coverage.expected_units
  and .issues == []' "$REPORT" > /dev/null
```

Retain the report on failure too. Exit 3 blocks approval, including incomplete
checks. Exit 2 indicates incorrect invocation. Treat missing, malformed or
stale reports and every nonzero exit as failures. The Rust API is
`rpgiv_rs::check::approval::audit(root, reference, pin, environment)`.
The report records the tool version and executable digest, input hashes,
reference, options, provider chains, copy trace, diagnostics and local verdict
when available. Protect it as build metadata. Early failures can omit coverage.

Make this job mandatory alongside scenario checks and native validation.
Bind all jobs to the same immutable source revision and inputs. Reject a
changed executable against your own approved binary digest. A successful
`check`, `diff`, `verify` or generated test run cannot substitute for this job.

## Trust and scope

The checker reads a flat snapshot into memory and checks the file set and
bytes again at the end, including the separate reference and executable.
It uses approved descriptions for diagnostics even when candidate metadata
differs. A transient edit restored between reads cannot change the captured
bytes used for analysis. The digest establishes integrity. The protected
review process establishes provenance. The tool cannot authenticate a reviewer,
query the live library list, detect an omitted unit absent from both inventories
or enforce external CI branch rules. It trusts the runner, clock and policy.

This gate targets the common subset of the static checker and RPG IV parser
for module builds. Use regular UTF-8 files with ASCII filenames, `.rpgle`
units, `.rpgleinc` members and `catalog.json`. Limits include 4,096 files,
32 MiB total, one million bytes per unit and eight logical inheritance edges.
The gate blocks unresolved keys, gaps, warnings and unsupported dependencies.
RPG III, embedded SQL, dynamic providers, external calls, device files,
multi-format files and complex inherited layouts need separate validation.
Do not omit them to get a pass. Local approval covers catalog checks only.
The report records `native: "not_run"`. Compile and test on IBM i before
claiming target compatibility.
