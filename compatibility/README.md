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

## Executable examples and boundaries

Run `cargo test --locked --test expansion` for the focused regression suite.
Its inputs are synthetic. For example, this program displays `2` and `9`.

```rpgle
**free
dcl-c threshold 4;
dcl-s scores int(10) dim(3) ascend;
scores(1) = 9;
scores(2) = 2;
scores(3) = 5;
sorta scores;
dsply %lookupge(threshold : scores);
dsply %max(scores(1) : scores(3));
```

- Use literal constants and explicit enumeration values of the same type and
  width. Qualified enumerators are read-only fields. Whole enumeration
  operations and compile-time expression folding are outside this subset.
  A prototype without an explicit target resolves an exported symbol with
  the same name. Parameter metadata covers required procedure arguments.
- The member expander shares user definitions across in-memory copies. Each
  member balances its own conditional blocks. It understands `DEFINED(name)`,
  `NOT DEFINED(name)` and `*ILERPG`, with up to 64 nested conditions.
  Listing controls affect no runtime output. No listing is produced.
- Numeric conversions use exact rational arithmetic and 32-bit integer
  destinations. Length and decimal metadata apply to declared numeric fields.
  User dates use the fixture job date and default month-day-year order.
- Calendar arithmetic supports ISO dates and timestamps with exactly six
  fractional digits. Use integer durations on the right of addition or
  subtraction. Month and year shifts clamp to the last valid day. Clock
  durations require timestamps. No timezone conversion is performed.
- String operations use ASCII byte positions, with one-based starts.
  Logical bit operations work on equal-width byte images. They do not
  transcode ASCII into EBCDIC. Collation, character sets and varying-length
  storage can differ from IBM i.
- Use scalar arrays for sorting and relative lookups. Declare ASCEND or
  DESCEND after DIM and keep the array ordered before a relative lookup.
  Searches scan the selected range. They do not validate the entire array.
  The interpreter charges sorting work before writing the sorted values.
- Fixed comparisons support explicit factors, contiguous ANDxx and ORxx
  cards, and CASxx groups ending with ENDCS. The RPG/400 reader has separate
  card widths and uses SELEC, WHxx and END. Result attributes and indicator
  combinations outside the tested forms can be rejected.
- READPE and RPG/400 REDPE use synthetic keyed rows. A key mismatch leaves
  the next group available to READP. File permissions and feedback come
  from the fixture. %OPEN tracks automatic and explicit disk file opens.

- Use `DCL-F bins KEYED USROPN` to start with a closed disk file. The
  fixture still supplies the DDS and rows at setup. OPEN and CLOSE reset
  the cursor and release the current record. Reopening retains local writes.
  This does not model job-level shared open data paths or device sessions.
- `SELECT expression` evaluates its subject once. Use WHEN-IS for equality
  and WHEN-IN for membership. The IN operator accepts an inclusive %RANGE,
  %LIST, scalar array, %SUBARR or %SPLIT. FOR-EACH snapshots the collection
  on entry and charges the execution and storage budgets. Array-valued
  expressions are limited to these contexts. Empty split tokens are skipped.
- Fixed DO supports an explicit counter and limit or an unbounded *HIVAL
  loop subject to the step limit. SQRT and %SQRT reject negative values
  and truncate irrational roots at 63 decimal places before assignment.
  Fixed ADDDUR and SUBDUR use the ISO arithmetic described above.
- For %CHAR and %DEC date conversions with *JOBRUN or *LONGJOBRUN, supply
  `context.DATFMT` such as `"*DMY"`. Supply `context.SHTDN` as `"0"` or
  `"1"` for SHTDN and %SHTDN. %PROC returns the local procedure name.
- BITON, BITOFF (BITOF in RPG/400) and TESTB use one-byte fields and bit
  numbers 0 through 7 from the most significant bit. Zone moves copy the
  high nibble of the specified end byte. *ALLX repeats hexadecimal bytes in
  fixed CHAR fields. %CHARCOUNT is limited to ASCII text. RPG/400 TESTN
  recognizes decimal digits and a final ASCII overpunch.

- Free-form ASSERT-T and ASSERT-F accept a condition and optional
  `%MSG('text')`. A failure raises a local 00461 error that MONITOR can
  catch. Use `ctl-opt assert(*warn);` to count failed assertions in
  `diagnostics` and continue. The (A) extender forces exception behavior.
  Both outcomes count toward branch coverage. Calls to external assertion
  handlers and message-file lookup are unsupported.

```rpgle
**free
ctl-opt assert(*excp);
dcl-s count int(10) inz(0);
dcl-s item char(8);
for-each item in %split('red,,blue':',');
  count += 1;
endfor;
assert-t count = 2 %msg('Unexpected item count');
assert-f count in %range(3:9);
```

Review individual tests and the unmapped rows before relying on a feature.
The listing bundles compare diagnostics and layouts only. Use a target
system for native runtime confirmation.

## Stateful local scenarios

The examples in `tests/stateful.rs` use invented records. Run them with
`cargo test --locked --test stateful`. Each program run owns its data areas,
file snapshots and heap. Reusing a fixture starts a fresh run.

- Declare an independent disk file with `DCL-F bins KEYED USAGE(*UPDATE) COMMIT`.
  COMMIT saves all enrolled file images and positions. ROLBK restores the last
  saved images and positions, initially those at declaration. Both release
  the current records. The ordered effect log retains attempted changes and
  includes explicit commit and rollback boundaries. An update in this log
  can have been rolled back. RPG/400 supports the KCOMIT continuation and
  COMIT and ROLBK cards. Read views and injected concurrent changes on these
  files are rejected. The simulator has no journaling or cross-job locks.
- `DCL-S tag CHAR(3) DTAARA('SHELF')` reads its initial external value from
  `context["DTAARA:SHELF"]` on IN. Use `IN *LOCK tag` before OUT. Plain OUT
  releases the lock, OUT *LOCK retains it, and UNLOCK discards the lock.
  OUT records a data-area effect. The fixture remains unchanged. Use global
  CHAR or decimal declarations. RPG/400 uses DEFN *NAMVAR.
- RESET restores the declaration value of a standalone scalar or a legacy
  result field. A local declaration shadows its global namesake. Changes in
  an initialization subroutine are outside this model.
- LIKEREC accepts a previously declared, unambiguous disk record format,
  optionally qualified by its file, with default or *INPUT fields. A
  TEMPLATE can supply a layout to LIKEDS. Other field subsets are rejected.
  SETLL *START and *END position for forward and reverse reads.
- A standalone POINTER can hold a local allocation. %ALLOC and %REALLOC
  use positive byte counts. %STR writes reserve one byte for the terminator.
  Reallocation preserves the common prefix and invalidates old aliases.
  Uninitialized reads and released handles produce errors. DEALLOC(N) also
  nulls the named variable. Allocation consumes the cumulative run budget.
  Host addresses, pointer arithmetic and arbitrary BASED views are unsupported.
- TIMESTAMP uses ISO text with six fractional digits. TEST(DE) *ISO checks
  dates and sets %ERROR. Parameterless %STATUS covers this test and selected
  monitored exceptions, including division by zero and assertion failures.
  File-specific status codes are outside this subset.
- %EDITC accepts declared PACKED and ZONED fields with combination codes
  1–4, A–D, J–M and N–Q, Z and nonnegative X. DECEDIT accepts period or
  comma with an optional leading zero. CURSYM supplies the optional floating
  currency symbol. Linked units must agree on these options. TESTZ tests
  the first byte using ASCII overpunch equivalents or raw C and D zones.

The inventory counts a passing example once per dialect and category.
Static evidence for ACTGRP, DFTACTGRP, USRPRF and EXPROPTS covers compiler
diagnostics only. It does not simulate activation groups or user profiles.

Local scalar reference and CONST parameters can specify `OPTIONS(*OMIT)`,
`OPTIONS(*NOPASS)` or both. All parameters after a *NOPASS parameter must
also allow *NOPASS. %PARMS counts explicit *OMIT arguments. %OMITTED is
true only for an explicit *OMIT, and %PASSED is true only for a supplied
value. Reading an absent argument fails even if a global has the same name.
External call doubles, VALUE and record parameters reject these options.

## Compile-time data, layouts and procedure arguments

Run the synthetic examples with `cargo test --locked --test language`.
The following program displays `03`. The second physical record supplies
the final key and its value.

```rpgle
**free
dcl-s tabkey char(2) dim(3) ascend ctdata perrcd(2);
dcl-s tabval char(2) dim(3) alt(tabkey);
if %tlookupge('BC':tabkey:tabval);
  dsply tabval;
endif;
**CTDATA tabkey
AA01BB02
CC03
```

* Named CTDATA blocks accept fixed-width ASCII CHAR records, one optional
  alternating array and up to 65,535 elements total. Supply every element
  including trailing spaces. Table names start with TAB. A successful
  lookup changes the current element in the search table and the optional
  second table. A miss preserves both positions. Relative searches other
  than NE require ASCEND or DESCEND. Ordering uses local byte values.
* RPG/400 E cards also accept unsigned digit input with implied decimals
  in the first array, with the scale in column 44. LOKUP supports equality
  on a table with an EQ indicator. XFOOT sums numeric arrays. Fixed ILE
  CAB compares both operands and branches to a TAG unconditionally.
* In a global DS with LEN, OVERLAY references an earlier field and accepts
  a one-based position or *NEXT. SAMEPOS shares its start. UNS accepts
  precisions 3, 5, 10 and 20 with 1, 2, 4 and 8 bytes in big-endian order.
  Standalone CHAR VARYING uses the existing VARCHAR representation.
* Local scalar STATIC values persist across calls within one run. CONST
  and VALUE text arguments support OPTIONS(*TRIM) and fixed CHAR also
  supports *RIGHTADJ. Local POINTER VALUE arguments support *STRING for
  text and *CONVERT for text and numbers. Temporary strings use local
  bytes and a zero terminator. Their addresses expire on return.
* Put `ctl-opt copynest(2);` on its own line before the first copy to
  limit in-memory member expansion. The local ceiling is 16.

These examples do not establish support for full IBM i collating sequences,
CCSID conversion, activation groups, native pointer interoperation or
arbitrary externally loaded table formats.

## Selecting record occurrences and handling exceptions

Declare a global positional structure with `dcl-ds rec len(3) occurs(2);`
and define subfields with POS. Each occurrence has a separate image.
`%occur(rec) = 2;` switches images, `%occur(rec)` reads the current index
and `%elem(rec)` returns the count. The initial index is 1. An invalid
index leaves all images intact. Fixed OCCUR and RPG/400 OCUR accept a
numeric selector or a result field. RPG/400 I cards specify the count in
columns 44 through 47. The runtime storage and step budgets apply to
initialization. External, qualified and local DS occurrences are unsupported.

Fixed standalone D cards accept a pointer type with PROCPTR. A MONITOR
block can have one ON-EXCP clause for literal RNX0100 or RNX0112 message
IDs, followed by an optional ON-ERROR fallback. Other IDs, patterns and
message queues are unsupported. Branch coverage records whether the
monitor caught an error, regardless of which clause handled it.

## Scoped calendar defaults

Use `/set datfmt(*dmy) timfmt(*hms)` before a group of declarations
and `/restore datfmt timfmt` afterward. Date and time defaults have
independent stacks with a maximum depth of 64. Explicit DATE and TIME
formats override those defaults. Fixed standalone D cards accept DATFMT
on D fields and TIMFMT on T fields. Assign %DATE() and %TIME() using
the scenario date and TIME context. These scalar fields carry formatted
text images. Native calendar arithmetic, custom separators and arbitrary
temporal conversions are outside this subset.

## Local messages, snapshots and file diagnostics

SND-MSG with plain character text records an ordered message effect.
The default and *INFO continue execution. *ESCAPE raises CPF9898, which
ON-EXCP can catch alongside the two RNX IDs above. No host job log,
message file, queue, routing or substitution service is used.

DUMP records only the fields selected in the fixture's observe list at
that statement. DEBUG(*YES) enables ordinary ILE dumps. DUMP(A) forces
one even with DEBUG(*NO). RPG/400 DUMP requires 1 in H column 15.
Snapshots participate in diff and consume the run's work and storage
budgets. They do not create a spool file or include a host memory image.

The template keyword tests check forbidden file options on TEMPLATE
declarations. They provide static evidence only. They do not establish
workstation, printer or device behavior.

## Compiler option diagnostics

`rpgiv check` validates selected literal operands on H cards and CTL-OPT,
plus free-form file, field and procedure declarations. For example,
`GENLVL(21)` is outside 0 through 20 and `FIXNBR(*ZONED:*NOZONED)`
contains contradictory choices. The checker also flags a printer overflow
line above the form length and conflicting INCLUDE and IGNORE lists.

These are checks of individual operands. A valid operand does not guarantee
that a keyword is legal in its enclosing declaration or supported by the
runtime. Named constants, expressions, missing operands, version-specific
options and interactions between options are only partially checked.
The checker does not generate objects, configure threads, change authority
or load external devices. The matrix keeps these tests in the check column.

## Scalar initialization and null indicators

With `ctl-opt alwnull(*usrctl);`, declare a standalone scalar with
`dcl-s amount packed(7:2) nullind;` or use `nullind(flag)` after declaring
a writable IND in the same scope. Assign and read `%nullind(amount)`
independently of the value. Local scalar reference parameters can use
`options(*nullind)`. CONST prevents writes. This implementation excludes
arrays, record maps, external calls and database null propagation.

Global qualified typed enumerations accept literal members and one optional
DFT. A standalone LIKE field starts with the default (first member if DFT
is absent) unless INZ overrides it. CLEAR restores the default and RESET
restores the initial value. This does not enforce enum membership at assignment.
Global DATE and TIME fields can use INZ(*SYS) with fixture date and context
TIME. DATE INZ(*JOB) requires a separate ISO date in context JOBDATE.
The interpreter never reads the host clock for these initializers.

Fixed ILE C cards support a leading *ENTRY PLIST with up to 32 distinct
PARM names declared beforehand. Supply each input in fixture context
under `ENTRY:NAME`. Named reusable lists and implicit field definitions
are outside this subset. The static model computes positioned packed
precision as twice the byte width minus two with PACKEVEN, minus one
otherwise. This affects the width diagnostic for TEST(D).

## Additional local scenarios

- FEOD requires repositioning a disk file before another sequential read.
  Reopen, SETLL, SETGT or a successful CHAIN restores positioning. POST
  consumes a scripted INFDS event. ACQ and REL track attachment per device
  and workstation and record effects, with fixture permissions. They do not
  connect to devices or route physical terminal input.
- ON-EXIT runs after normal or exceptional procedure completion with an
  optional IND status. Execution limits still apply. Returning from cleanup
  is rejected. Nested cleanup failures can replace the original error.
- %FLOAT converts finite numbers or decimal strings through binary64.
  Subsequent arithmetic uses the interpreter's rational model. %EDITFLT
  produces the 23-character representation. Four-byte FLOAT storage and
  hardware floating-point arithmetic are outside this subset.
- Fixed EXTRCT shares %SUBDT extraction for ISO dates, times and six-digit
  timestamps. %INFO reads explicitly supplied text in fixture context under
  PGM, LIB, OBJ, OBJTYPE, MODULE, ACTGRP, JOB, USER or JOBTYPE.
- The checker validates /OVERLOAD and /CHARCOUNT operands, page field
  decimal places and selected document helper argument counts and positions.
  It does not run external document processors, load Java classes or
  implement graphic conversion, listing generation or native spooling.

## Interpreting the remaining evidence

A row with only a static check does **not** have verified execution.
`inspect-rpg3` reports line numbers and migration risks for DEBUG, FREE,
EXCPT, FORCE and NEXT. It checks cycle and workstation declarations in
the supplied source. The report omits user-defined names and values.
These operations remain unsupported for RPG/400 execution. In particular
FREE cannot be replaced safely with a no-op because subsequent calls may
depend on program reinitialization. See the [IBM ILE RPG Programmer's
Guide, section on converting unsupported RPG III features](https://www.ibm.com/docs/hu/ssw_ibm_i_74/pdf/sc092507.pdf).

`check` checks selected operands for EXCEPT, FORCE, NEXT and *PLACE,
the byte delimiters for *ALLG and hexadecimal groups for *ALLU. It also
checks hexadecimal pairs in named **ALTSEQ and **FTRANS sections, including
*EQUATE records. The table checks are structural. They do not translate
files, compare EBCDIC sort keys or validate the target CCSID.

`%EDITW` runs on a declared PACKED or ZONED field and a literal edit word.
Supported masks use digit spaces, zero or asterisk suppression stops,
periods, commas, slashes, ampersands and a trailing minus or CR. Currency
symbols, arbitrary text and computed numeric expressions are unsupported.

Each report includes `without-execution.csv`. This file retains all entries
without a passing execution example, even if every inventory row has a
static, migration or listing test. The inventory is a finite selection of
language concepts. One successful scenario does not establish support for
all variants of an entry.

## In-memory documents

The local `ROWJSON` adapter represents a flat qualified structure as a JSON
object with uppercase keys and string values. This preserves exact decimal
text without converting through floating point. The generator emits sorted
keys. Missing, duplicate or extra keys, nested structures, arrays and
oversized text cause errors. No plugin is loaded and no file is opened.

```rpgle
**free
dcl-ds product qualified;
  sku char(2);
  cost packed(7:2);
end-ds;
dcl-s doc varchar(128);
xml-into product %xml('<PRODUCT><SKU>AB</SKU><COST>12.34</COST></PRODUCT>');
data-gen product %data(doc) %gen('ROWJSON');
clear product;
data-into product %data(doc) %parser('ROWJSON');
dsply product.cost;
```

XML-INTO accepts a matching uppercase root with plain ASCII child elements.
Inputs are limited to 65,535 bytes. Options, namespaces, attributes, empty
element shorthand, entities, DTDs and nested elements are rejected. The
document helper diagnostics above cover additional forms such as XML-SAX,
which still lack an execution adapter.

## Local exception output

Program-described PRINTER(n) files produce ordered Print effects with file,
page, line and a space-padded ASCII record. Use fixed O cards with E in
column 17 and the group in 30–39, then EXCEPT with the same group in fixed
or mixed source. Free source can use WRITE with a matching ASCII data structure. An unnamed EXCEPT selects unnamed records. RPG III accepts
a subset of F and O cards with EXCPT. Use explicit space or skip values,
or PRTCTL with a qualified structure of four CHAR(3) fields followed by a
ZONED(3:0) line count. The local default form is 66 lines with overflow at
60. Specify FORMLEN and FORMOFL together to change it. An OFLIND numeric
indicator or named flag remains set until the program clears it.

Implicit PAGE and PAGE1 through PAGE7 count output occurrences separately.
Blank-after resets the counter. CHAR fields, quoted literals, absolute end
positions and *PLACE are supported. The adapter does not emulate spool
queues, device overrides, automatic overflow routines, conditional O cards,
numeric editing, external printer formats or PRTCTL(*COMPAT).

## Module contracts

Program::modules() returns one ModuleInfo per source unit, starting with
the entry unit. Use interfaces() for the locally selected PCML procedure
names and warnings() for missing prototypes under REQPREXP(*WARN).
GENLVL below 10 rejects these warnings. REQPREXP(*REQUIRE) rejects missing
prototypes unless the procedure has REQPROTO(*NO). Selection covers named
MAIN and exported procedures. No PCML document or IBM object is generated.

DFTNAME supplies a fallback for %INFO(*MODULE) and %INFO(*PGM). Fixture
context takes precedence. Linking rejects conflicting explicit storage
models. ALLOC resolves a requested model in metadata only. AUT, BNDDIR,
TEXT, INDENT and COPYRIGHT are retained by attributes(). The interpreter
does not change authorities, load binding directories or generate listings.

THREAD(*SERIALIZE) serializes calls sharing a compiled module. With
THREAD(*CONCURRENT), SERIALIZE on DCL-PROC gives each marked procedure
its own lock. Recursion is allowed. A contended nested lock returns an
error to avoid deadlock. Each run keeps isolated fields and fixtures.

Use fixture observations *PROFILE.ENTRY, *PROFILE.PROCEDURES and
*PROFILE.EXTERNAL for local ENBPFRCOL entry, procedure and external call
counts. PRFDTA(*COL) requires explicit OPTIMIZE(*FULL) and enables
*PROFILE.STEPS for dispatched statements. These counters provide local
instrumentation only. No optimizer or IBM performance collector runs.

## Routed messages and SAX events

SND-MSG with %TARGET records a RoutedMessage containing kind, destination
and text. Targets resolve against active local procedures, a cycle main
(default *MAIN), and a synthetic *PEP boundary. *PGMBDY and *CTLBDY share
that boundary. *EXT records an external destination without sending a
message. Escape messages still use the local CPF9898 error path.

XML-SAX %HANDLER(visit:area) %XML(text) calls a local INT(10) procedure.
Pass the communication area by reference, followed by INT(10), POINTER,
INT(20) and INT(10) by value. The pointer expires after each callback.
Use *XML_START_DOCUMENT, *XML_START_ELEMENT, *XML_CHARS, *XML_END_ELEMENT
and *XML_END_DOCUMENT for comparisons. Numeric event codes are local.
A nonzero return stops parsing. Plain ASCII tags and empty elements are
supported to depth 64. Unsupported content and malformed documents raise
local errors. There is no DTD, entity, attribute, namespace, external I/O,
CCSID conversion or native XML exception handler.

## Additional binary fields

BINDEC(p:s) stores a signed, scaled big-endian integer in two bytes up
to precision four and four bytes up to precision nine. FLOAT(4) and
FLOAT(8) round at assignment and store finite IEEE values in big-endian
order. Arithmetic between assignments remains rational. Negative zero
normalizes to zero. Special floating values are rejected. Contiguous
fixed D subfields with explicit From and To positions can use PACKEVEN
for a packed precision of twice the byte width minus two. Unsupported
subfield options are rejected.

## Prerun arrays

Use program-described SEQ or DISK with a numeric record width and a
global array in the entry unit. The fixture table contains one DATA
string per row, including padding in the last row. Each input record
must match the declared width and PERRCD. The adapter requires enough
records for the full array. For example, with two records containing
`-123+456` and `+789    `, the first element below is -12.3.

```rpgle
**free
dcl-f source seq(8);
dcl-f result disk(8) usage(*output);
dcl-s nums packed(3:1) dim(3) fromfile(source) tofile(result)
      perrcd(2) extfmt(L);
nums(1) = 1.2;
*inlr = *on;
```

With LR on and normal completion, TOFILE emits ordered Write effects with
one DATA field. A combined input and output device uses
`usage(*input:*output)`. CHAR arrays and numeric L, R and synthetic ASCII
zoned S formats are supported. FTRANS(*SRC) accepts an ASCII subset of
**FTRANS records with file names, *FILES or one *EQUATE group. It maps
external bytes to internal bytes on read and reverses the explicit pairs
on write. Unmapped bytes pass through. This applies only to the prerun
array adapter. CTDATA output, alternate array pairs on disk and arbitrary
binary file transfers remain outside this subset.

Double-byte fields use big-endian code units. The local UCS-2 and graphic
subset uses CCSID 13488. Graphic literals use synthetic shift-delimited
byte pairs, without host DBCS translation. UCS2 with CCSID(1200) also
supports surrogate pairs in record images. CHARCOUNTTYPES(*UTF16) enables
natural indexing for free-form %SUBST expressions via CHARCOUNT(*NATURAL)
or /CHARCOUNT NATURAL. Standard indexing rejects a split surrogate pair.
%LEN counts code units and %CHARCOUNT counts scalar values.

For disk input, a fixture member named `DDS:WOOD` may contain several
formats when INCLUDE or IGNORE selects exactly one. Supply rows for
that format only, with original DDS column names. ALIAS maps unquoted
field aliases to program variables. EXTMBR('RED') selects the table
`WOOD(RED)`. RECNO reports one-based physical row numbers on successful
reads and positioning. Random writes by number are unsupported.
BLOCK(*YES) prevalidates groups of 16 rows on independent sequential
input. This local batch size makes conversion errors reproducible.

For character comparisons, a final **ALTSEQ section maps local bytes to
sort weights. ALTSEQ(*NONE) on a standalone character operand bypasses
the mapping. External sorting supports *HEX and an ASCII case-folding
subset of ENU *LANGIDSHR. These weights do not change database key order.
OPTIONS(*EXACT) checks character field and literal widths for CONST and
VALUE. FLTDIV casts division operands and results to binary64. FIXNBR
supports *ZONED on local decimal images. TRUNCNBR(*YES) keeps low decimal
digits on fixed ADD, SUB, MULT, Z-ADD and DIV. EVAL still checks overflow.

Workstation events may specify a `device` name for MAXDEV(*FILE). Use
ACQ before sending input from a named device. EXFMT updates DEVID and
switches SAVEIND and positional SAVEDS state. New devices start with
the initial snapshot. INDDS maps response keys to a positional 99-byte
structure. SLN emits a StartLine effect for an ordinary format. The
fixture models logical events, without terminal rendering or scheduling.

A cycle-main `DCL-PI *N REQPROTO(*NO)` takes scalar inputs from
`context["ENTRY:NAME"]`. PSDS exposes initial program, status, job
(number/user/name) and date fields at documented positions. Other
positions are rejected. EXT resolves DDS by structure name. Trailing
NOOPT disables the compact arithmetic shortcut for standalone fields.
DATEDIT selects numeric date order and Y editing with a slash. DATEYY
diagnoses explicit short dates and UDATE/UYEAR. DECPREC and INTPREC
control %LEN and %DECPOS metadata on arithmetic trees of numeric fields,
without changing the exact rational evaluator.

OVERLOAD dispatch supports scalar fields and literals with unambiguous
types and compatible return values. /OVERLOAD DETAIL records candidate
names in ModuleInfo::overload_listing(). Local RTNPARM counts the hidden
return slot in %PARMS and %PARMNUM. OPDESC records synthetic parameter
lengths as Descriptor effects. Neither feature provides a native ABI.

Fixed ILE and RPG/400 input cycles support one primary and one secondary
sequential input. FORCE selects the next cycle file with EOF fallback.
This subset excludes matching fields and total calculations. NEXT checks
the next scripted READ by workstation name against the acquired device.
EXFMT, READC and subfile CHAIN cancel the request. An operand-free RPG/400
DEBUG captures only fixture-observed fields. FREE deactivates a previously
called local stub. Neither operation changes host resources.

### Fixture-backed devices

See the executable cases in `tests/language.rs`. Program-described input uses
`DISK(n)` and a character receiver of the same width. A table row supplies
`RECORD` (ASCII), `CCSID37` (hex, conversion limited to letters, digits and
spaces), `UTF16` (big endian), or formatted `DATE` and/or `TIME`. Character
keys have one component with a one-based KEYLOC. DATA overrides OPENOPT.
VALIDATE(*NODATETIME) passes through fixed-width ISO input. CVTOPT(*DATETIME)
exposes external temporal fields as character data. RAFDATA uses four-byte
hex addresses. SPECIAL and HANDLER use scripted calls. No driver is loaded.
STATIC preserves the local file cursor across calls within one run.

Program-described WORKSTN(n) with PASS(*NOIND) uses fixture fields of total
width n. Events transfer data without setting function-key indicators.
For a printer H record conditioned by 1P, FORMSALIGN(*YES) uses the simulated
copy count in context key `ALIGN:filename` (uppercase file name, 1 to 100).
DCLOPT(*NOCHGDSLEN) permits a declaration width from %SIZE of an earlier
positional structure. These cases do not model a physical terminal, printer,
all CCSIDs or all compiler layout rules.

### Assembly and instance fixtures

The local model searches a directly supplied procedure stub before the
declared BNDDIR entries (fixture call key `directory/SYMBOL`). The heap
records allocation counts under `*HEAP.SNGLVL` and `*HEAP.TERASPACE`.
These are logical pools with the same safety bounds. No host address space
is selected. Observe `*MODULE.TEXT` and `*MODULE.COPYRIGHT` for build metadata.
`Program::statement_listing()` emits line numbers and nesting markers.
`Program::update_local` checks ALWUPD before replacing an in-memory assembly.
Set fixture context `AUTHORITY` to `*PUBLIC` to exercise AUT, with `CRTAUT`
for library defaults or `AUTL:name` for a scripted grant. These checks are
test scenarios and do not enforce operating system permissions.

For an instance prototype such as `extproc(*java:'Shape':'inspect')`, supply
the context entry `"JAVA:Shape:inspect": "7"` and a matching exported
RPG procedure. The fixture substitutes for the Java caller. %THIS returns
a typed opaque identity in that invocation. Fixed D type O with CLASS and
free OBJECT support null, assignment and equality for matching classes.
There is no JVM, JNI, inheritance, static method or constructor dispatch.

### File contracts and job simulation

A qualified input TEMPLATE can supply EXTDESC and RENAME to a LIKEFILE
instance. EXTFILE selects a literal input table. Supply the DDS in
`members["DDS:description"]`. A local LIKEFILE parameter borrows the
same cursor and supports reading qualified fields. The model checks
the declared template identity and does not infer compatibility between
unrelated templates. It does not provide a general file-handle ABI.
For external DS fields, ALIAS selects the DDS alias, an explicit EXTFLD
overrides PREFIX, and prefix replacement skips characters on non-aliased
names. Duplicate or unknown mappings are rejected.

The fixed *LIKE DEFINE form derives a standalone field. OPTIONS(*VARSIZE)
accepts fixed CHAR references of differing widths in local calls and limits
access to the actual field. EXPROPTS(*STRICTKEYS) checks scalar key fields
against the file type and rejects untyped expressions. Observe
`*MODULE.ACTGRP` to inspect a local activation-group label, with context
`ACTGRP` for *CALLER. DFTACTGRP(*YES) selects the default group. Each run
remains isolated. USRPRF selects a fixture denial namespace, for example
`*USER:CALL:SEND`. Unqualified denials always apply. The model does not
provide adopted authority or persistent IBM i job state.

The report command writes the matrix and then fails if any inventory entry
has lost all passing execution examples. This protects the example count.
It does not measure branch coverage, all operand combinations or native
compatibility.
