//! `rpgiv check`: rules through the library, and directories, copies and trials through the CLI.
//! Every source is synthetic.
use rpgiv_rs::check::{Catalog, Certainty, Copy, Options, Preprocessor, Unit, check};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

fn unit_with(text: &str, copies: &[(&str, &str)], catalog: &str, options: &Options) -> Unit {
    let mut external = Catalog::default();
    external.add_json(catalog).unwrap();
    let resolve = |name: &str, _: &str| {
        let (file, text) = copies.iter().find(|c| c.0 == name)?;
        Some(Copy {
            file: (*file).into(),
            text: (*text).into(),
        })
    };
    check("unit.rpgle", text, &resolve, &external, options)
}
fn unit(text: &str) -> Unit {
    unit_with(text, &[], "{}", &Options::default())
}
/// Rule and line of every finding.
fn found(u: &Unit) -> Vec<(&str, usize)> {
    u.findings.iter().map(|f| (f.rule, f.at.line)).collect()
}
fn gaps(u: &Unit) -> Vec<&str> {
    u.incomplete.iter().map(|g| g.check).collect()
}
#[track_caller]
fn free(body: &str, expected: &[(&str, usize)]) -> Unit {
    let u = unit(&format!("**free\n{body}"));
    assert_eq!(found(&u), expected, "{body}\n{:#?}", u.findings);
    u
}

const TEMPLATES: &str = "dcl-ds tSku qualified template inz;
units packed(9:2);
end-ds;
dcl-s tList int(10) dim(3) template;
dcl-s tName char(10) template;
";

#[test]
fn templates_are_valid_in_definitions() {
    for line in [
        "dcl-c num %size(tSku);",
        "dcl-c num %size(tSku.units);",
        "dcl-c num %elem(tList);",
        "dcl-c num %len(tName);",
        "dcl-c num %decpos(tSku.units);",
        "dcl-c num const(%size(tSku));",
        "dcl-c num (2 * %size(tSku));",
        "dcl-s num int(10) inz(%size(tSku));",
        "dcl-s num char(%len(tName)) dim(%elem(tList));",
        "dcl-ds row likeds(tSku) inz(*likeds);",
        "dcl-s name like(tName);",
        "dcl-enum sizes;\nsku %size(tSku);\nend-enum;",
        "dcl-s num int(10);\nnum = %size(tSku) + %elem(tList);",
    ] {
        free(&format!("{TEMPLATES}{line}"), &[]);
    }
}
#[test]
fn templates_have_no_storage() {
    for line in [
        "dcl-c num tName;",
        "dcl-c num 2 + tList;",
        "dcl-c num const(tName);",
        "dcl-s other char(10) inz(tName);",
        "tName = 'A';",
        "if tSku.units = 1;\nendif;",
        "show(tName);",
        "num = %len(tName);",
        "num = %size(tSku) + tSku.units;",
        "exec sql set :tName = 'A';",
    ] {
        let u = unit(&format!("**free\n{TEMPLATES}{line}"));
        assert_eq!(u.findings.len(), 1, "{line} {:#?}", u.findings);
        assert_eq!(u.findings[0].at.line, 7, "{line}");
        assert_eq!(u.findings[0].certainty, Certainty::Definite);
        assert_eq!(
            u.findings[0].declared_at.as_ref().unwrap().file,
            "unit.rpgle"
        );
    }
}
#[test]
fn templates_follow_scope() {
    free(
        "dcl-s work char(10) template;
dcl-proc real;
  dcl-s work char(10);
  work = 'A';
end-proc;
dcl-proc bad;
  work = 'A';
end-proc;",
        &[("template-use", 8)],
    );
    free(
        "dcl-proc p;\ndcl-pi *n;\n tName char(1);\nend-pi;\ntName = 'A';\nend-proc;\ndcl-s tName char(1) template;",
        &[],
    );
}
#[test]
fn fixed_definitions_continue_on_later_cards() {
    let u = unit(
        "     D tSku            DS                  QUALIFIED TEMPLATE
     D  units                         9P 2
     D num             C                   %SIZE(
     D                                      tSku)
     D size            S             10I 0 INZ(
     D                                      %SIZE(tSku))
     D bad             C                   CONST(
     D                                      tSku)
",
    );
    assert_eq!(found(&u), [("template-use", 8)]);
}

#[test]
fn user_controlled_open() {
    let rule = "usropn-without-open";
    // USROPN alone, with no TEMPLATE anywhere, is the reported combination.
    let u = free(
        "dcl-f stock usropn;\ndcl-f bins usropn;\nopen bins;",
        &[(rule, 2)],
    );
    assert_eq!(u.findings[0].ibm_message, Some("RNF7062"));
    assert_eq!(u.findings[0].certainty, Certainty::Definite);
    // Implicitly opened, or opened with an extender.
    free("dcl-f stock;\nread stock;", &[]);
    free("dcl-f stock usropn;\nopen(e) stock;", &[]);
    // An SQL cursor, CLOSE or a local file with the same name do not open it.
    free(
        "dcl-f stock usropn;\nexec sql open stock;\nclose stock;",
        &[(rule, 2)],
    );
    free(
        "dcl-f stock usropn;\ndcl-proc p;\ndcl-f stock usropn;\nopen stock;\nend-proc;",
        &[(rule, 2)],
    );
    // A procedure that receives the file may open it.
    let u = free("dcl-f stock usropn;\nprepare(stock);", &[(rule, 2)]);
    assert_eq!(u.findings[0].certainty, Certainty::Conditional);

    let fixed = "     FSTOCK     IF   E             DISK    USROPN\n     FBINS      IF   E             DISK    USROPN\n     C                   OPEN      BINS\n";
    assert_eq!(found(&unit(fixed)), [(rule, 1)]);
}
#[test]
fn template_files() {
    // USROPN and TEMPLATE on one declaration is a different error from USROPN without OPEN.
    free(
        "dcl-f stock template usropn;",
        &[("template-file-keyword", 2)],
    );
    free(
        "dcl-f stock template rename(stockr: r) prefix(s_) block(*yes);\ndcl-f work likefile(stock) usropn;\nopen work;",
        &[],
    );
    free(
        "dcl-f stock template;\nread stock;",
        &[("template-file-use", 3)],
    );
}
#[test]
fn external_names() {
    let u = free(
        "dcl-ds a extname('stock') qualified end-ds;
dcl-ds b extname('STOCK') qualified end-ds;
dcl-ds c extname('\"stock\"') qualified end-ds;
dcl-c name 'stock';
dcl-ds d extname(name) qualified end-ds;
dcl-f e extdesc('stock');
dcl-ds f extname(stock) qualified end-ds;",
        &[
            ("external-name-case", 2),
            ("external-name-case", 6),
            ("external-name-case", 7),
            ("external-name-constant", 8),
        ],
    );
    let messages: Vec<_> = u.findings.iter().filter_map(|f| f.ibm_message).collect();
    assert_eq!(messages, ["RNF3523", "RNF3523", "RNF2120", "RNF0202"]);
    // Fixed-form names without quotes are folded to uppercase.
    let fixed = "     D a             E DS                  EXTNAME(stock) QUALIFIED\n";
    assert_eq!(found(&unit(fixed)), []);
}
#[test]
fn catalog_checks_fields_and_formats() {
    let catalog = r#"{"STOCK":{"STOCKR":["SKU","UNITS"]}}"#;
    let run = |body: &str| unit_with(body, &[], catalog, &Options::default());
    let collision = "**free\ndcl-f stock;\ndcl-s units packed(9:2) template;\nread stock;\n";
    let u = run(collision);
    assert_eq!(found(&u), [("file-field-is-template", 2)]);
    assert_eq!(u.findings[0].certainty, Certainty::Conditional);
    assert_eq!(gaps(&u), Vec::<&str>::new());
    // Without the description the tool must say so instead of passing.
    let blind = unit(collision);
    assert_eq!(found(&blind), []);
    assert_eq!(gaps(&blind), ["external-description"]);
    assert_eq!(
        found(&run(
            "**free\ndcl-f stock prefix(s_);\ndcl-s units packed(9:2) template;"
        )),
        []
    );
    // LIKEREC uses the internal format name.
    let renamed = "**free\ndcl-f stock template rename(stockr: row);\n";
    assert_eq!(found(&run(&format!("{renamed}dcl-ds a likerec(row);"))), []);
    assert_eq!(
        found(&run(&format!("{renamed}dcl-ds a likerec(stockr);"))),
        [("undefined-reference", 3)]
    );
    assert_eq!(
        found(&run("**free\ndcl-f stock rename(other: row);")),
        [("record-format", 2)]
    );
}

#[test]
fn sql_hosts() {
    let table = "dcl-ds rows qualified dim(5);\na int(10);\nend-ds;\ndcl-ds one qualified;\na int(10);\nend-ds;\n";
    let fetch = |s: &str| format!("{table}exec sql fetch next from c1 for 5 rows into :{s};");
    free(&fetch("rows"), &[]);
    let u = free(&fetch("one"), &[("host-structure-array", 8)]);
    assert_eq!(u.findings[0].ibm_message, Some("SQL5011"));
    free(
        &format!("{table}exec sql fetch next from c1 into :one;"),
        &[],
    );
    let u = free(
        "exec sql set :total = 1;",
        &[("undefined-host-variable", 2)],
    );
    assert_eq!(u.findings[0].ibm_message, Some("SQL0312"));
    // Text in literals and comments is not a host variable, and a quote in a comment opens nothing.
    free(
        "dcl-s a char(9);
exec sql set :a = ':b' /* DS's :c
  isn't here */ -- don't :d
  ;
if a = 'x';
endif;",
        &[],
    );
    let fixed = "     D a               S              9A
     C/EXEC SQL
     C+ SET :a = 'x' -- don't :b
     C+ /* it's :c */
     C/END-EXEC
     C                   EVAL      a = 'y'
";
    assert_eq!(found(&unit(fixed)), []);
}
#[test]
fn sql_preprocessor_levels() {
    let copies = [
        ("outer", "**free\n/copy inner\ndcl-s a int(10);\n"),
        ("inner", "**free\ndcl-s b int(10);\n"),
        ("late", "**free\ndcl-s c int(10);\n"),
    ];
    let source = "**free\n/copy outer\n/include late\nexec sql set :a = 1;\nexec sql set :b = 1;\nexec sql set :c = 1;\n";
    let run = |preprocessor| {
        unit_with(
            source,
            &copies,
            "{}",
            &Options {
                preprocessor,
                ..Options::default()
            },
        )
    };
    let rule = "sql-preprocessor";
    let u = run(None);
    assert_eq!(found(&u), []);
    assert!(gaps(&u).contains(&rule));
    assert_eq!(
        found(&run(Some(Preprocessor::None))),
        [(rule, 5), (rule, 6)]
    );
    assert_eq!(found(&run(Some(Preprocessor::Level1))), [(rule, 6)]);
    let u = run(Some(Preprocessor::Level2));
    assert_eq!((found(&u), gaps(&u)), (vec![], vec!["sql-precompiler"]));
}

#[test]
fn copies_keep_their_origin() {
    let copies = [
        ("outer", "**free\r\n\r\n/copy inner\r\n"),
        ("inner", "\u{feff}**free\r\ndcl-f stock usropn;\r\n"),
    ];
    let u = unit_with("**free\n/copy outer\n", &copies, "{}", &Options::default());
    assert_eq!(
        serde_json::to_value(&u.findings[0]).unwrap()["included_from"],
        json!([{"file":"outer","line":3},{"file":"unit.rpgle","line":2}])
    );
    assert_eq!(
        (u.findings[0].at.file.as_str(), u.findings[0].at.line),
        ("inner", 2)
    );
    // A missing copy is a gap, and claims of absence become conditional.
    let u = unit("**free\n/copy absent\ndcl-f stock usropn;\ndcl-s a like(b);\n");
    assert_eq!(found(&u), [("usropn-without-open", 3)]);
    assert_eq!(u.findings[0].certainty, Certainty::Conditional);
    assert!(gaps(&u).contains(&"copy-member") && gaps(&u).contains(&"undefined-names"));
    // A cycle ends with a diagnostic.
    let u = unit_with(
        "**free\n/copy a\n",
        &[("a", "**free\n/copy a\n")],
        "{}",
        &Options::default(),
    );
    assert_eq!(found(&u), [("directive", 2)]);
}
#[test]
fn conditional_directives() {
    let source =
        "**free\n/if defined(LAYOUT)\ndcl-f stock usropn;\n/else\ndcl-f stock template;\n/endif\n";
    let run = |defined: &[&str]| {
        let options = Options {
            defined: defined.iter().map(|s| s.to_string()).collect(),
            ..Options::default()
        };
        unit_with(source, &[], "{}", &options)
    };
    assert_eq!(found(&run(&[])), []);
    assert_eq!(found(&run(&["layout"])), [("usropn-without-open", 3)]);
    assert!(gaps(&unit("**free\n/if defined(*V7R6M0)\n/endif\n")).contains(&"condition"));
    free("/if defined(A)", &[("directive", 2)]);
    let u = unit("      /VENDOR option\n     D a               S              1A\n");
    assert_eq!((found(&u), gaps(&u)), (vec![], vec!["directive"]));
}
#[test]
fn structure_accepts_names_equal_to_operations() {
    free(
        "dcl-s if int(10);
dcl-s endif int(10);
dcl-s end int(10);
if = 1;
endif += 1;
end -= 1;
endif *= 2;
end **= 2;
if endif > end;
endif;
dow end < if;
end;",
        &[],
    );
    free("if 1 = 1;\nenddo;", &[("structure", 2), ("structure", 3)]);
    free(
        "dcl-ds a;\nb char(1);\ndcl-s c char(1);",
        &[("structure", 2)],
    );
    free("dcl-proc p;", &[("structure", 2)]);
    free(
        "dcl-s a char(1) inz('b);",
        &[("structure", 2), ("structure", 2)],
    );
}

struct Temp(PathBuf);
impl Temp {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rpgiv-check-{}-{label}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, file: &str) -> String {
        self.0.join(file).to_str().unwrap().to_owned()
    }
    fn write(&self, file: &str, data: impl AsRef<[u8]>) -> String {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        self.path(file)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const EXE: &str = env!("CARGO_BIN_EXE_rpgiv");
#[track_caller]
fn cli(directory: &str, args: &[&str], code: i32) -> Value {
    let out = Command::new(EXE)
        .args(["check", directory, "--json"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    if out.stdout.is_empty() {
        assert!(!out.stderr.is_empty());
        return Value::Null;
    }
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn example_before_and_after() {
    let catalog = ["--catalog", "examples/check/catalog", "--rpgppopt", "lvl2"];
    let before = cli("examples/check/before", &catalog, 1);
    let mut rules: Vec<_> = before["units"][0]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["ibm_message"].as_str().unwrap())
        .collect();
    rules.sort();
    assert_eq!(rules, ["RNF0655", "RNF3523", "RNF7062", "SQL5011"]);
    let after = cli("examples/check/after", &catalog, 3);
    assert_eq!(after["static_check"]["status"], "incomplete");
    assert_eq!(after["units"][0]["findings"], json!([]));
    assert_eq!(
        after["units"][0]["incomplete"][0]["check"],
        "sql-precompiler"
    );
    assert_eq!(after["native"]["compile"], "not_run");
}
#[test]
fn directories_resolve_copies_like_windows_and_ibm_i() {
    let tmp = Temp::new("copies");
    tmp.write(
        "src/Units/One.RPGLE",
        "**FREE\r\n/COPY '..\\Copies\\Outer.rpgleinc'\r\nx = y;\r\n",
    );
    // Single-byte text that is not UTF-8.
    tmp.write(
        "src/copies/outer.rpgleinc",
        b"**free\r\n// a\xf1o\r\n/copy INNER\r\n/copy *LIBL/COPYSRC,DATES\r\n",
    );
    tmp.write(
        "src/copies/inner.rpgle",
        "**free\r\ndcl-f stock disk(80) usropn;\r\n",
    );
    let dates = tmp.write(
        "other/dates.rpgleinc",
        "**free\r\ndcl-s x int(10);\r\ndcl-s y int(10);\r\n",
    );
    let root = tmp.path("src");
    let r = cli(&root, &[], 1);
    // inner.rpgle is copied, so it is not a unit.
    assert_eq!(r["static_check"]["units"], 1);
    assert_eq!(
        r["static_check"]["errors"],
        json!({"definite":0,"conditional":1,"locations":1})
    );
    assert_eq!(
        r["units"][0]["incomplete"][0]["items"],
        json!(["*LIBL/COPYSRC,DATES"])
    );
    let r = cli(
        &root,
        &["--member", &format!("*libl/copysrc,dates={dates}")],
        1,
    );
    let f = &r["units"][0]["findings"][0];
    assert_eq!(
        (&f["file"], &f["line"], &f["certainty"]),
        (&json!("copies/inner.rpgle"), &json!(2), &json!("definite"))
    );
    assert_eq!(
        f["included_from"][1],
        json!({"file":"Units/One.RPGLE","line":2})
    );
    assert_eq!(r["static_check"]["incomplete"], 0);
    cli(&root, &["--unit", "units\\one.rpgle"], 1);
    cli(&root, &["--unit", "units/absent.rpgle"], 2);
}
#[test]
fn trial_runs_after_the_check() {
    let tmp = Temp::new("trial");
    tmp.write("good/a.rpgle", "**free\ndcl-s a int(10);\na = 1;\n");
    tmp.write("bad/a.rpgle", "**free\ndcl-f stock usropn;\n");
    tmp.write("partial/a.rpgle", "**free\n/copy absent\n");
    let marker = tmp.write("pass.rpgle", "**free\n*inlr = *on;\n");
    let (good, bad, partial) = (tmp.path("good"), tmp.path("bad"), tmp.path("partial"));
    let pass = ["--", EXE, "check", "--help"];
    let fail = ["--", EXE, "check", &marker];
    assert_eq!(
        cli(&good, &[], 0)["trial"],
        json!({"status":"not_requested"})
    );
    let r = cli(&good, &pass, 0);
    assert_eq!(r["static_check"]["status"], "clean");
    assert_eq!(r["trial"], json!({"status":"passed","exit_code":0}));
    let r = cli(&good, &fail, 4);
    assert_eq!(r["static_check"]["status"], "clean");
    assert_eq!(r["trial"], json!({"status":"failed","exit_code":2}));
    // A passing trial never hides an incomplete or failed check.
    assert_eq!(cli(&partial, &pass, 3)["trial"]["status"], "passed");
    assert_eq!(cli(&bad, &pass, 1)["trial"]["status"], "not_run");
    let anyway = [&["--run-anyway"], &pass[..]].concat();
    let r = cli(&bad, &anyway, 1);
    assert_eq!(
        (&r["static_check"]["status"], &r["trial"]["status"]),
        (&json!("errors"), &json!("passed"))
    );
    cli(&good, &["--"], 2);
    let r = cli(&good, &["--", "rpgiv-no-such-program"], 2);
    assert_eq!(r["trial"]["status"], "not_started");
}
#[test]
fn reports_are_never_overwritten() {
    let tmp = Temp::new("report");
    tmp.write("src/a.rpgle", "**free\ndcl-s a int(10);\n");
    let (root, report) = (tmp.path("src"), tmp.path("report.json"));
    let printed = cli(&root, &["--report", &report], 0);
    let saved: Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(printed, saved);
    cli(&root, &["--report", &report], 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&report).unwrap()).unwrap(),
        saved
    );
    cli(&root, &["--unknown"], 2);
    cli(&tmp.path("absent"), &[], 2);
}

#[test]
fn fetch_with_a_host_count_checks_the_destination() {
    let prolog = "dcl-s qty int(10);\ndcl-ds res qualified;\namount int(10);\nend-ds;\n";
    for count in [":qty", "99"] {
        let stmt = format!("exec sql fetch next from colors for {count} rows into :res;");
        let result = free(&format!("{prolog}{stmt}"), &[("host-structure-array", 6)]);
        let issue = &result.findings[0];
        assert_eq!(issue.ibm_message, Some("SQL5011"));
        assert_eq!(issue.certainty, Certainty::Definite);
        assert!(issue.message.contains("reason 21"));
        assert_eq!(issue.declared_at.as_ref().unwrap().line, 3);
    }
    free(
        &format!("{prolog}exec sql select shade into :res from colors fetch first 1 row only;"),
        &[],
    );
}

#[test]
fn fetch_with_elem_dimension_reports_the_original_copy() {
    let decl = "**free\ndcl-ds t qualified dim(99) template;\n key int(10);\nend-ds;\ndcl-s p pointer;\ndcl-ds target likeds(t) dim(%elem(t)) based(p);\n";
    let run = |source: &str| unit_with(source, &[("defs", decl)], "{}", &Options::default());
    let head = "**free\n/copy defs\ndcl-s qty int(10);\n";
    for count in [":qty", "99"] {
        let result = run(&format!(
            "{head}exec sql fetch next from c for {count} rows into :target;"
        ));
        assert_eq!(found(&result), [("host-array-elem-dimension", 4)]);
        let issue = &result.findings[0];
        assert_eq!(issue.ibm_message, Some("SQL5011"));
        assert_eq!(issue.certainty, Certainty::Conditional);
        assert!(issue.message.contains("reason 22"));
        let at = issue.declared_at.as_ref().unwrap();
        assert_eq!(at.file, "defs");
        assert_eq!(at.line, 6);
        assert_eq!(at.included_from[0].line, 2);
    }
    assert!(found(&run(&format!("{head}exec sql values 3 into :qty;"))).is_empty());
}

#[test]
fn fetch_does_not_confuse_other_dimensions_or_local_shadows() {
    let head = "dcl-c lim 99;\ndcl-s qty int(10);\ndcl-ds t qualified dim(lim) template;\n  shade char(2);\nend-ds;\n";
    let fetch = "exec sql fetch next from c for :qty rows into :buf;";
    for dimension in ["lim", "99"] {
        for count in [":qty", "99"] {
            let stmt = fetch.replace(":qty", count);
            free(
                &format!("{head}dcl-ds buf likeds(t) dim({dimension});\n{stmt}"),
                &[],
            );
        }
    }
    free(
        &format!(
            "{head}dcl-ds buf likeds(t) dim(%elem(t));\ndcl-proc local;\ndcl-ds buf likeds(t) dim(99);\n{fetch}\nend-proc;"
        ),
        &[],
    );
    free(
        &format!("{head}dcl-ds buf likeds(t) dim(%elem(t));\nqty = %elem(buf);"),
        &[],
    );
}

#[test]
fn second_statement_is_not_silently_accepted() {
    let result = free(
        "dcl-s n int(10);\nn = 2; n = 3;",
        &[("trailing-statement", 3)],
    );
    assert_eq!(result.findings[0].ibm_message, Some("RNF5508"));
    assert_eq!(result.findings[0].at.column, 8);
    assert_eq!(result.findings[0].certainty, Certainty::Conditional);
    free(
        "dcl-s s char(5);\ns = 'a;b'; // allowed ; comment\nexec sql values 'a;b' into :s;",
        &[],
    );
}

#[test]
fn compound_sql_delimiters_are_not_rpg_statements() {
    free(
        "exec sql create procedure paint() language sql begin
       values 1;
       values 2; values 3;
       end;
       dsply 'ok';",
        &[],
    );
    free(
        "exec sql begin atomic
      values 'a;b'; values 2;
      begin atomic values 3; values 4; end;
      values 5; /* ; */ values 6;
    end;
    dsply 'done'; // ;",
        &[],
    );
    free(
        "exec sql begin declare section;
    dcl-s qty int(10);
    exec sql end declare section;
    qty=1; qty=2;",
        &[("trailing-statement", 5)],
    );
}

#[test]
fn compound_sql_returns_to_rpg_after_labeled_and_nested_blocks() {
    for body in [
        "outerBlock: begin declare n int; set n=1; end outerBlock;",
        "\"outer block\": begin declare n int; set n=1; end \"outer block\";",
        "begin begin declare n int; set n=1; end; insert into paints values(2); insert into paints values(3); end;",
        "begin declare n int default 1; lab: while n>0 do set n=n-1; end while lab; end;",
        "begin declare n int; set n=case when 1=2 then 1 else 2 end; if n=2 then set n=3; end if; end;",
    ] {
        let s = format!(
            "dcl-s qty int(10);\ndcl-ds palette qualified;\nid int(10);\nend-ds;\nexec sql create procedure paint() language sql\n{}\nqty=2; qty=3;\nexec sql fetch next from tones for :qty rows into :palette;",
            body.replace("; ", ";\n")
        );
        let n = s.lines().count();
        free(
            &s,
            &[("trailing-statement", n), ("host-structure-array", n + 1)],
        );
    }
}

#[test]
fn qualified_fetch_operands_are_resolved_separately() {
    let defs = "dcl-ds bounds qualified;\nlim int(10);\nend-ds;\ndcl-ds palette qualified;\nid int(10);\nend-ds;\ndcl-ds holder qualified;\ndcl-ds batch likeds(palette) dim(99);\ndcl-ds single likeds(palette);\nend-ds;";
    let check = |name: &str| {
        unit(&format!(
            "**free\n{defs}\nexec sql fetch next from tones for :bounds.lim rows into :{name};"
        ))
    };
    for (name, line) in [("palette", 5), ("holder.single", 10)] {
        let u = check(name);
        assert_eq!(found(&u), [("host-structure-array", 12)]);
        assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, line);
    }
    assert!(check("holder.batch").findings.is_empty());
    let unresolved = check("holder.unknown");
    assert!(unresolved.findings.is_empty());
    assert!(gaps(&unresolved).contains(&"fetch-target"));
}

#[test]
fn sql_terminator_before_rpg_is_not_a_compile_error() {
    free("exec sql values :while;", &[("undefined-host-variable", 2)]);
    free("exec sql values 1; -- ignored ; comment", &[]);
    for separator in [" ", "\n"] {
        let u = free(
            &format!("dcl-s qty int(10);\nexec sql values 1 into :qty;{separator}qty=2;\nqty=3;"),
            &[],
        );
        let gap = u.incomplete.iter().find(|g| g.check == "sql-trailing-code");
        assert_eq!(gap.is_some(), separator == " ");
        if let Some(gap) = gap {
            assert_eq!(gap.at.as_ref().unwrap().line, 3);
        }
    }
    free(
        "dcl-s qty int(10);\nqty=1; qty=2;\nqty=3;",
        &[("trailing-statement", 3)],
    );
    free(
        "exec sql values :missing;",
        &[("undefined-host-variable", 2)],
    );
}

#[test]
fn fetch_counts_require_the_same_array_for_simple_and_qualified_hosts() {
    for count in [":qty", ":bounds.lim"] {
        for dim in ["", " dim(9)"] {
            let code = format!(
                "dcl-s qty int(10);\ndcl-ds bounds qualified;\nlim int(10);\nend-ds;\ndcl-ds batch qualified{dim};\nid int(10);\nend-ds;\nexec sql fetch next from items for {count} rows into :batch;"
            );
            if dim.is_empty() {
                let u = free(&code, &[("host-structure-array", 9)]);
                assert_eq!(u.findings[0].ibm_message, Some("SQL5011"));
                assert!(u.findings[0].message.contains("reason 21"));
            } else {
                free(&code, &[]);
            }
        }
    }
}

#[test]
fn digits_is_an_invalid_rpg_token_in_both_source_types() {
    let tmp = Temp::new("digits");
    let decls = "**free\ndcl-s total int(10) inz(123);\ndcl-s answer char(6);\n";
    for (dir, file, sql, line) in [
        ("free", "demo.rpgle", "", 4),
        (
            "sql",
            "demo.sqlrpgle",
            "exec sql values 123 into :total;\n",
            5,
        ),
    ] {
        tmp.write(
            &format!("{dir}/{file}"),
            format!("{decls}{sql}answer=%digits(%dec(total:6:0));\n*inlr=*on;\nreturn;\n"),
        );
        tmp.write(
            &format!("{dir}-valid/{file}"),
            format!("{decls}{sql}answer=%editc(%dec(total:6:0):'X');\n*inlr=*on;\nreturn;\n"),
        );
        let valid = cli(
            &tmp.path(&format!("{dir}-valid")),
            &["--rpgppopt", "lvl2"],
            if sql.is_empty() { 0 } else { 3 },
        );
        assert_eq!(valid["units"][0]["findings"], json!([]));
        let r = cli(&tmp.path(dir), &["--rpgppopt", "lvl2"], 1);
        assert_eq!(r["static_check"]["status"], "errors");
        let u = &r["units"][0];
        assert_eq!(u["findings"].as_array().unwrap().len(), 1);
        let f = &u["findings"][0];
        assert_eq!(f["ibm_message"], "RNF0604");
        assert_eq!(f["line"], line);
        assert_eq!(f["column"], 8);
        assert_eq!(f["file"], file);
        assert_eq!(
            u["incomplete"]
                .as_array()
                .unwrap()
                .iter()
                .any(|g| g["check"] == "sql-precompiler"),
            !sql.is_empty()
        );
    }
}

#[test]
fn digits_check_does_not_infer_errors_from_interpreter_support() {
    free(
        "dcl-s label char(6) inz(%digits(1));",
        &[("invalid-rpg-digits", 2)],
    );
    free("dcl-s label char(7) inz('%DIGITS');", &[]);
    let head = "dcl-s total int(10);\ndcl-s answer char(32);\n";
    free(
        &format!("{head}answer='A:'+%char(total)+':'+%DiGiTs(%dec(total:6:0));"),
        &[("invalid-rpg-digits", 4)],
    );
    free(
        &format!(
            "{head}answer='A:'+%char(total)+':'+%editc(%dec(total:6:0):'X');\ntotal=%int(total);"
        ),
        &[],
    );
    free(
        &format!(
            "{head}// %digits(total)\nanswer='%DIGITS'; // %digits(1)\nexec sql values digits(123) into :answer;\nexec sql values '%digits' into :answer;"
        ),
        &[],
    );
}

#[test]
fn target_ccsid_distinguishes_evidence_from_unknown_options() {
    let tmp = Temp::new("ccsid");
    tmp.write(
        "src/test.rpgle",
        "**free\r\ndcl-s @amount int(10) inz(12);\r\ndcl-s temp_@amount like(@amount);\r\ntemp_@amount = @amount;\r\n*inlr=*on;\r\nreturn;\r\n",
    );
    let dir = tmp.path("src");
    let unknown = cli(&dir, &[], 3);
    assert_eq!(
        unknown["units"][0]["incomplete"][0]["check"],
        "target-ccsid"
    );
    let risk = cli(&dir, &["--tgtccsid", "273"], 1);
    assert_eq!(risk["static_check"]["errors"]["conditional"], 2);
    assert_eq!(risk["static_check"]["errors"]["definite"], 0);
    assert_eq!(risk["units"][0]["findings"][1]["line"], 3);
    cli(&dir, &["--tgtccsid", "37"], 0);
    cli(&dir, &["--tgtccsid", "*JOB"], 3);
    cli(&dir, &["--tgtccsid", "0"], 2);
    tmp.write(
        "src/test.rpgle",
        "**free\n// @ignored\ndcl-s $price int(10);\ndcl-s #code char(1) inz('@');\n",
    );
    cli(&dir, &["--tgtccsid", "273"], 0);
    cli(&dir, &[], 3);
}

#[test]
fn sql_local_resolution_does_not_prove_native_incdir() {
    let tmp = Temp::new("incdir");
    tmp.write("src/inc/defs.rpgleinc", "**free\ndcl-s @amount int(10);\n");
    tmp.write(
        "src/sub/test.sqlrpgle",
        "**free\n/copy 'inc/defs.rpgleinc'\nexec sql set :@amount = 1;\n",
    );
    let dir = tmp.path("src");
    let unknown = cli(&dir, &["--rpgppopt", "lvl2", "--tgtccsid", "37"], 3);
    assert!(
        unknown["units"][0]["incomplete"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["check"] == "compile-incdir")
    );
    let risk = cli(
        &dir,
        &[
            "--rpgppopt",
            "lvl2",
            "--compile-incdir",
            "none",
            "--tgtccsid",
            "273",
        ],
        1,
    );
    let findings = &risk["units"][0]["findings"];
    assert_eq!(risk["static_check"]["errors"]["conditional"], 2);
    assert_eq!(findings[0]["included_from"][0]["line"], 2);
    assert_eq!(findings[1]["ibm_message"], "RNF0273");
    assert_eq!(findings[1]["line"], 2);
    let ok = cli(
        &dir,
        &[
            "--rpgppopt",
            "lvl2",
            "--compile-incdir",
            "matched",
            "--tgtccsid",
            "37",
        ],
        3,
    );
    assert_eq!(ok["static_check"]["incomplete"], 1);
    assert_eq!(ok["units"][0]["incomplete"][0]["check"], "sql-precompiler");
    cli(&dir, &["--compile-incdir", "maybe"], 2);
}

#[test]
fn native_sql_copy_contrast_keeps_the_local_inputs_constant() {
    let tmp = Temp::new("native-copy");
    tmp.write("src/inc/test.rpgleinc", "**free\r\ndcl-s x int(10);\r\n");
    tmp.write("src/sub/read.sqlrpgle", "**free\r\n/copy 'inc/test.rpgleinc'\r\nexec sql values 7 into :x;\r\n*inlr=*on;\r\nreturn;\r\n");
    let dir = tmp.path("src");
    for (roots, code) in [("none", 1), ("matched", 3)] {
        let report = cli(
            &dir,
            &[
                "--rpgppopt",
                "lvl2",
                "--tgtccsid",
                "37",
                "--compile-incdir",
                roots,
            ],
            code,
        );
        let unit = &report["units"][0];
        assert_eq!(unit["copies"], json!(["inc/test.rpgleinc"]));
        assert_eq!(unit["interpreter"], "supported");
        assert_eq!(
            unit["findings"].as_array().unwrap().len(),
            usize::from(code == 1)
        );
    }
    tmp.write(
        "src/sub/read.sqlrpgle",
        "**free\n/copy 'inc/test.rpgleinc'\nx = 7;\n",
    );
    cli(&dir, &["--compile-incdir", "none"], 0);
}

#[test]
fn sql_naming_uses_the_effective_precompiler_option() {
    let tmp = Temp::new("naming");
    tmp.write("src/test.sqlrpgle", "**free\r\ndcl-s x int(10);\r\nexec sql select n into :x from QTEMP/T1;\r\n*inlr=*on;\r\nreturn;\n");
    let dir = tmp.path("src");
    let unknown = cli(&dir, &["--rpgppopt", "lvl2"], 3);
    assert!(
        unknown["units"][0]["incomplete"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["check"] == "sql-naming")
    );
    let sql = cli(&dir, &["--rpgppopt", "lvl2", "--naming", "*SQL"], 1);
    let f = &sql["units"][0]["findings"][0];
    assert_eq!(f["ibm_message"], "SQL5016");
    assert_eq!(f["certainty"], "definite");
    assert_eq!(f["line"], 3);
    assert_eq!(f["column"], 32);
    let sys = cli(&dir, &["--naming", "sys"], 3);
    assert_eq!(sys["static_check"]["incomplete"], 1);
    cli(&dir, &["--naming", "invalid"], 2);
}

#[test]
fn sql_naming_only_checks_table_positions() {
    let tmp = Temp::new("naming-context");
    let dir = tmp.path("src");
    tmp.write(
        "src/test.sqlrpgle",
        r#"**free
dcl-s x int(10);
exec sql select a/b, :x/:x, 'FROM A/B', "JOIN A/B",
  substring(s from a/b), c is distinct from a/b
  from QTEMP.T1 /* join A/B */ join T2 on a/b = 2
  where a is distinct from c/d order by a, b/c; -- from A/B
"#,
    );
    cli(&dir, &["--naming", "sql"], 3);
    tmp.write("src/test.sqlrpgle", "**free\nexec sql declare c cursor for select case when b<>0 then a/b end from lib/a, lib/b join\n lib/c on x=y where exists (select 1 from lib/d);\n");
    let report = cli(&dir, &["--naming", "sql"], 1);
    assert_eq!(report["static_check"]["errors"]["definite"], 4);
}

#[test]
fn sql_host_like_missing_catalog_is_conditional_and_resolves_with_inputs() {
    let source = "**free\ndcl-f inventory usage(*input);\ndcl-s ptr pointer;\ndcl-s fld like(absentName) based(ptr);\nexec sql values 'A' into :fld;\n";
    let opts = Options {
        preprocessor: Some(Preprocessor::Level2),
        ..Options::default()
    };
    let missing = unit_with(source, &[], "{}", &opts);
    assert_eq!(found(&missing), [("sql-host-like", 5)]);
    let f = &missing.findings[0];
    assert_eq!(f.ibm_message, Some("SQL0312"));
    assert_eq!(f.certainty, Certainty::Conditional);
    assert_eq!(f.declared_at.as_ref().unwrap().line, 4);
    assert!(f.message.contains("ABSENTNAME") && f.message.contains(":FLD"));
    assert!(gaps(&missing).contains(&"undefined-names"));
    let with_copy = source.replace("dcl-s ptr", "/include types\ndcl-s ptr");
    let restored = unit_with(
        &with_copy,
        &[("types", "**free\ndcl-s absentName char(7);\n")],
        "{}",
        &opts,
    );
    assert!(restored.findings.is_empty());
    assert!(gaps(&restored).contains(&"external-description"));
    let catalog = r#"{"INVENTORY":{"ITEM":["ABSENTNAME"]}}"#;
    let known = unit_with(source, &[], catalog, &opts);
    assert!(known.findings.is_empty());
    assert_eq!(gaps(&known), ["sql-precompiler"]);
}

#[test]
fn sql_host_like_tracks_const_parameters_and_local_shadowing() {
    let u = unit(
        "**free\n/copy missing\ndcl-s fld char(1);\ndcl-proc readItem;\ndcl-pi *n;\nfld like(missingType) const;\nend-pi;\nexec sql values :fld into :fld;\nend-proc;\ndcl-proc other;\nexec sql values 'A' into :fld;\nend-proc;\n",
    );
    assert_eq!(found(&u), [("sql-host-like", 8), ("sql-host-like", 8)]);
    assert!(u.findings.iter().all(
        |f| f.declared_at.as_ref().unwrap().line == 6 && f.certainty == Certainty::Conditional
    ));
    free(
        "dcl-s fld like(missingType);\nexec sql values 'A' into :fld;",
        &[("undefined-reference", 2), ("sql-host-like", 3)],
    );
    free(
        "/copy missing\ndcl-s fld char(1);\ndcl-s unused like(missingType);\nexec sql values ':unused' into :fld;",
        &[],
    );
}

#[test]
fn sql_host_like_follows_templates_between_copies_for_each_fetch() {
    let source = "**free
dcl-f inventory usage(*input);
dcl-s p pointer;
/copy shapes
/copy fields
exec sql fetch next from cur into :a, :b, :c, :d,
  :e;
exec sql fetch next from cur into :a, :b, :c, :d,
  :e;";
    let copies = [
        ("shapes", "**free\ndcl-s temp like(externalCode) template;"),
        (
            "fields",
            "**free\ndcl-s a int(10);\ndcl-s b int(10);\ndcl-s c int(10);\ndcl-s d int(10);\ndcl-s e like(temp) based(p);",
        ),
    ];
    let opts = Options {
        preprocessor: Some(Preprocessor::Level2),
        ..Options::default()
    };
    let missing = unit_with(source, &copies, "{}", &opts);
    assert_eq!(
        found(&missing),
        [("sql-host-like", 7), ("sql-host-like", 9)]
    );
    for f in &missing.findings {
        assert_eq!(f.ibm_message, Some("SQL0312"));
        assert_eq!(f.certainty, Certainty::Conditional);
        assert!(f.message.contains("EXTERNALCODE") && f.message.contains(":E "));
        let at = f.declared_at.as_ref().unwrap();
        assert_eq!((at.file.as_str(), at.line), ("fields", 6));
        assert_eq!(at.included_from[0].line, 5);
    }
    let restored = source.replace("/copy shapes", "dcl-s externalCode char(7);\n/copy shapes");
    let ok = unit_with(&restored, &copies, "{}", &opts);
    assert!(ok.findings.is_empty());
    assert!(gaps(&ok).contains(&"external-description"));
    let catalog = r#"{"INVENTORY":{"ITEM":["EXTERNALCODE"]}}"#;
    assert!(
        unit_with(source, &copies, catalog, &opts)
            .findings
            .is_empty()
    );
}

#[test]
fn sql_host_like_resolves_each_link_in_its_own_scope_and_stops_at_cycles() {
    let u = free(
        "/copy absent
dcl-s root like(missingType) template;
dcl-s middle like(root);
dcl-proc first;
dcl-s root char(1);
dcl-s missingType char(2);
dcl-s local like(middle);
exec sql values 'A' into :local;
end-proc;
dcl-proc second;
dcl-s middle char(1);
dcl-s local like(middle);
exec sql values 'A' into :local;
end-proc;",
        &[("sql-host-like", 9)],
    );
    assert!(u.findings[0].message.contains("MISSINGTYPE"));
    free(
        "dcl-s a like(b);\ndcl-s b like(a);\ndcl-s c like(a);\nexec sql values 1 into :c;",
        &[],
    );
}

#[test]
fn sql_host_like_handles_long_chains_without_recursion() {
    use std::fmt::Write;
    let mut src = String::from("**free\n/copy absent\ndcl-s t0 like(base) template;\n");
    for n in 1..=2048 {
        writeln!(src, "dcl-s t{n} like(t{});", n - 1).unwrap();
    }
    src.push_str("exec sql values 1 into :t2048;");
    let u = unit(&src);
    assert_eq!(found(&u), [("sql-host-like", 2052)]);
    assert!(u.findings[0].message.contains("LIKE(BASE)"));
}

#[test]
fn local_file_has_formats_but_no_implicit_fields() {
    let run = |body: &str| {
        unit_with(
            body,
            &[],
            r#"{"TFILE":{"TREC":["ID","LABEL"]}}"#,
            &Options::default(),
        )
    };
    let template = "**free\ndcl-ds shape extname('TFILE') template end-ds;";
    let file = "dcl-f tfile keyed rename(trec:rec2);";
    let body = format!(
        "{template}\ndcl-proc load;\n{file}\ndcl-ds row likerec(rec2) inz;\nchain 1 tfile row;\nend-proc;"
    );
    assert_eq!(found(&run(&body)), []);
    assert_eq!(
        found(&run(&format!("{template}\n{file}"))),
        [("file-field-is-template", 3); 2]
    );
    assert_eq!(
        found(&run(&body.replace("chain 1", "chain id"))),
        [("template-use", 6)]
    );
    assert_eq!(
        found(&run(&format!(
            "{body}\ndcl-proc other;\ndcl-ds bad likerec(rec2);\nend-proc;"
        ))),
        [("undefined-reference", 9)]
    );
}

#[test]
fn extpgm_and_unqualified_subfield_share_a_namespace() {
    let src = "dcl-pr TEST0190 extpgm('TEST0190');
 *n char(1);
end-pr;
dcl-pi TEST0190;
 arg char(1);
end-pi;
dcl-ds estado export;
 Test0190 pointer;
end-ds;
Test0190 = %addr(arg);
*inlr=*on;";
    let u = free(src, &[("prototype-field-collision", 9)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF0516"));
    assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 2);
    free(
        &src.replace("estado export", "estado qualified export")
            .replace("Test0190 =", "estado.Test0190 ="),
        &[],
    );
    free(&src.replace("Test0190", "ptr"), &[]);
    free(
        "dcl-ds row;\n runJob pointer;\nend-ds;\ndcl-pr RUNJOB extpgm('JOB');\nend-pr;",
        &[("prototype-field-collision", 5)],
    );
}

#[test]
fn missing_simple_decpos_and_io_keys_are_reported_at_use() {
    let src = "dcl-f stock keyed disk(80);\ndcl-s n int(10);\ndcl-c places %decpos(price);\nn = %decpos(price);\nchain(n) id stock;\nsetll (n:code) stock;";
    let u = free(
        src,
        &[
            ("undefined-field", 4),
            ("undefined-field", 5),
            ("undefined-field", 6),
            ("undefined-field", 7),
        ],
    );
    assert!(u.findings.iter().all(|f| f.ibm_message == Some("RNF7030")));
    free(
        &format!("dcl-s price packed(5:2);\ndcl-s id int(10);\ndcl-s code int(10);\n{src}"),
        &[],
    );
    free(
        "dcl-f stock keyed disk(80);\nsetll *loval stock;\nchain 1 stock;\nchain data.id stock;\nsetll %kds(keys) stock;",
        &[],
    );
    let partial = free(&src.replace("disk(80)", ""), &[]);
    assert!(gaps(&partial).contains(&"undefined-names"));
}

#[test]
fn likefile_checks_the_parent_of_direct_file_arguments() {
    let src = "**free
dcl-f myT keyed usage(*input) template block(*no) extdesc('TFILE') qualified;
dcl-pr consume;
 n int(10) value;
 f likefile(myT);
end-pr;
dcl-proc load;
dcl-f tfile keyed rename(trec:locrec) prefix(n);
consume(%int(1):tfile);
end-proc;";
    let run = |s: &str| unit_with(s, &[], r#"{"TFILE":{"TREC":["ID"]}}"#, &Options::default());
    for spec in [
        "keyed rename(trec:locrec) prefix(n)",
        "keyed usage(*input) block(*no) qualified",
    ] {
        let u = run(&src.replace("keyed rename(trec:locrec) prefix(n)", spec));
        assert_eq!(found(&u), [("file-parameter-parent", 9)]);
        assert_eq!(u.findings[0].ibm_message, Some("RNF7535"));
        assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 5);
    }
    let ok = src.replace("keyed rename(trec:locrec) prefix(n)", "likefile(myT)");
    assert_eq!(found(&run(&ok)), []);
    assert_eq!(
        found(&run(
            &ok.replace("consume(%int(1):tfile)", "consume(1:*omit)")
        )),
        []
    );
}

#[test]
fn decpos_is_valid_for_known_numeric_fields_and_in_expressions() {
    let src = "dcl-s amount packed(10:2);
dcl-ds temp qualified;
 n zoned(63:%decpos(amount));
end-ds;
dcl-s total packed(63:%decpos(amount));
total = %decpos(amount);";
    let known = free(src, &[]);
    assert!(!gaps(&known).contains(&"decimal-scale"));
    let absent = free(
        &src.replace("dcl-s amount packed(10:2);", "/copy missing"),
        &[],
    );
    let scales: Vec<_> = absent
        .incomplete
        .iter()
        .filter(|g| g.check == "decimal-scale")
        .collect();
    assert_eq!(scales.len(), 2);
    assert!(scales.iter().all(|g| g.reason.contains("RNF3320")));
}

#[test]
fn decpos_scale_distinguishes_global_and_local_operands() {
    let src = "ctl-opt nomain;
dcl-s x packed(12:2);
dcl-proc sample export;
dcl-pi *n;
end-pi;
dcl-ds buf qualified;
 n zoned(63:%decpos(x));
 c char(63) pos(1);
end-ds;
buf.n=x;
end-proc;";
    for kind in ["zoned", "packed"] {
        let body = src.replace("zoned", kind);
        let u = free(&body, &[("global-decpos-scale", 8)]);
        assert_eq!(u.findings[0].ibm_message, Some("RNF3320"));
        assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 3);
        free(
            &body
                .replace("%decpos(x)", "2")
                .replace("buf.n=x", "buf.n=%decpos(x)"),
            &[],
        );
        let local = body.replace("end-pi;", "end-pi;\ndcl-s x packed(12:2);");
        free(&local, &[]);
        free(&local.replacen("dcl-s x packed(12:2);", "", 1), &[]);
    }
}

#[test]
fn likefile_inherits_rename_and_prefix_but_allows_extfile() {
    let src = "**free
dcl-f myT keyed usage(*input) template block(*no) extdesc('TFILE') qualified;
dcl-pr consume;
 f likefile(myT);
end-pr;
dcl-proc load;
dcl-f tfile likefile(myT) extfile('TFILE');
consume(tfile);
end-proc;";
    let run = |s: &str| unit_with(s, &[], r#"{"TFILE":{"TREC":["ID"]}}"#, &Options::default());
    assert!(run(src).findings.is_empty());
    for spec in ["rename(trec:locrec)", "prefix(n)"] {
        let u = run(&src.replace("extfile('TFILE')", spec));
        assert_eq!(found(&u), [("likefile-keyword", 7)]);
        assert_eq!(u.findings[0].ibm_message, Some("RNF2577"));
    }
    let independent = src.replace(
        "likefile(myT) extfile('TFILE')",
        "keyed qualified block(*no)",
    );
    assert_eq!(found(&run(&independent)), [("file-parameter-parent", 8)]);
}

#[test]
fn decpos_local_template_does_not_hide_global_type_dependency() {
    let src = "ctl-opt nomain;
dcl-s x packed(12:2);
dcl-proc sample export;
dcl-s bufX like(x) template;
dcl-ds buf qualified;
 n zoned(63:%decpos(bufX));
end-ds;
end-proc;";
    let u = free(src, &[("global-decpos-scale", 7)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF3320"));
    assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 3);
    free(&src.replace("like(x)", "packed(12:2)"), &[]);
    free(
        &src.replace("dcl-s bufX", "dcl-s x packed(12:2);\ndcl-s bufX"),
        &[],
    );
    free(
        &src.replace(
            "dcl-proc sample",
            "dcl-c scaleX %decpos(x);\ndcl-proc sample",
        )
        .replace("63:%decpos(bufX)", "63:scaleX"),
        &[],
    );
}

#[test]
fn severity_ten_warnings_allow_a_clean_trial() {
    let tmp = Temp::new("severity-ten");
    tmp.write(
        "src/unit.rpgle",
        "**free
dcl-s fecha zoned(8:0);
dcl-f tfile keyed usage(*input);
test(de) *ymd fecha;
chain(n) (1) tfile;
read(n) tfile;
reade(ne) (1:2) tfile;
*inlr=*on;",
    );
    tmp.write("catalog/files.json", r#"{"TFILE":{"TREC":["ID"]}}"#);
    let dir = tmp.path("src");
    let catalog = tmp.path("catalog");
    let report = cli(
        &dir,
        &["--catalog", &catalog, "--", EXE, "check", "--help"],
        0,
    );
    assert_eq!(report["trial"]["status"], "passed");
    assert_eq!(report["static_check"]["status"], "clean");
    assert_eq!(report["static_check"]["warnings"], 4);
    assert_eq!(report["units"][0]["findings"], json!([]));
    for (i, w) in report["units"][0]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(w["severity"], 10);
        assert_eq!(w["line"], 4 + i);
        assert_eq!(w["ibm_message"], if i == 0 { "RNF5287" } else { "RNF5277" });
        assert_eq!(w["declared_at"]["line"], if i == 0 { 2 } else { 3 });
    }
    let text = Command::new(EXE)
        .args(["check", &dir, "--catalog", &catalog])
        .output()
        .unwrap();
    assert!(text.status.success());
    let summary = String::from_utf8(text.stdout).unwrap();
    assert!(
        summary.contains("WARNING") && summary.contains("RNF5277") && summary.contains("RNF5287")
    );
    let partial = cli(&dir, &[], 3);
    assert_eq!(partial["static_check"]["warnings"], 4);
}

#[test]
fn warnings_respect_file_and_date_scope_and_keep_real_errors() {
    let tmp = Temp::new("warning-shadow");
    tmp.write(
        "src/unit.rpgle",
        "**free
dcl-f data disk(40) usage(*input);
dcl-s stamp zoned(8:0);
read data;
test(de) *iso stamp;
dcl-proc readOne;
dcl-f data disk(40) usage(*update);
dcl-s stamp zoned(6:0);
read(n) data;
test(de) *ymd stamp;
end-proc;",
    );
    let dir = tmp.path("src");
    assert_eq!(cli(&dir, &[], 0)["static_check"]["warnings"], 0);
    tmp.write(
        "src/other.rpgle",
        "**free\ndcl-s d packed(8:0);\ntest(de) *ymd d;\ndcl-s bad like(missing);",
    );
    let report = cli(&dir, &[], 1);
    assert_eq!(report["static_check"]["warnings"], 1);
    assert_eq!(report["static_check"]["errors"]["definite"], 1);
}

#[test]
fn input_warning_tracks_file_parents_and_key_lists() {
    let u = unit(
        "**free
dcl-f source keyed usage(*input) template block(*no);
dcl-f items likefile(source);
dcl-f writer keyed usage(*update:*output);
chain(n) key.id items;
readp(n) items;
readpe(n) (%int(1):2) items;
chain(n) (1) writer;
chain (1) items;",
    );
    assert_eq!(
        u.warnings.iter().map(|w| w.at.line).collect::<Vec<_>>(),
        [5, 6, 7]
    );
    assert!(u.warnings.iter().all(|w| w.declared_at.line == 3));
}

#[test]
fn no_lock_warning_distinguishes_output_from_update() {
    let tmp = Temp::new("no-lock-output");
    tmp.write("catalog/files.json", r#"{"TFILE":{"TREC":["ID"]}}"#);
    let dir = tmp.path("src");
    let catalog = tmp.path("catalog");
    for (usage, count) in [
        ("*input:*output", 3),
        ("*update:*output", 0),
        ("*update", 0),
    ] {
        tmp.write(
            "src/test.rpgle",
            format!(
                "**free
dcl-f tfile keyed usage({usage});
chain(n) (1) tfile;
read(n) tfile;
reade(n) (1) tfile;
*inlr=*on;"
            ),
        );
        let report = cli(&dir, &["--catalog", &catalog], 0);
        assert_eq!(report["static_check"]["warnings"], count, "{usage}");
        for w in report["units"][0]["warnings"].as_array().unwrap() {
            assert_eq!(w["ibm_message"], "RNF5277");
            assert_eq!(w["severity"], 10);
        }
    }
}

#[test]
fn test_date_warning_follows_based_like_across_copies() {
    let src = "**free
ctl-opt nomain;
/copy shape
/copy vars
dcl-proc proc1 export;
dcl-s f zoned(6:0);
test(de) *ymd v;
test(de) *ymd f;
exec sql values 1 into :v;
end-proc;";
    let shape = "**free\ndcl-ds t inz template;\nf zoned(8:0) pos(1);\nend-ds;";
    let vars = "**free\ndcl-s p pointer;\ndcl-s v like(f) based(p);";
    let run = |shape: &str, vars: &str| {
        unit_with(
            src,
            &[("shape", shape), ("vars", vars)],
            "{}",
            &Options {
                preprocessor: Some(Preprocessor::Level2),
                ..Options::default()
            },
        )
    };
    let u = run(shape, vars);
    assert_eq!(found(&u), []);
    assert_eq!(gaps(&u), ["sql-precompiler"]);
    assert_eq!(u.warnings.len(), 1);
    let w = &u.warnings[0];
    assert_eq!((w.ibm_message, w.severity, w.at.line), ("RNF5287", 10, 7));
    assert_eq!(
        (w.declared_at.file.as_str(), w.declared_at.line),
        ("vars", 3)
    );
    assert!(run(&shape.replace("8:0", "6:0"), vars).warnings.is_empty());
    assert!(
        run(shape, &vars.replace("like(f)", "like(v)"))
            .warnings
            .is_empty()
    );
    assert_eq!(
        run(
            shape,
            &vars.replace("dcl-s v like(f)", "dcl-s mid like(f);\ndcl-s v like(mid)")
        )
        .warnings
        .len(),
        1
    );
}

#[test]
fn runtime_printer_readiness_is_independent_of_compile_status_and_catalog() {
    let tmp = Temp::new("runtime-printer");
    tmp.write("catalog/empty.json", "{}");
    let root = tmp.path("src");
    let catalog = tmp.path("catalog");
    tmp.write(
        "src/main.rpgle",
        "**free\nctl-opt dftactgrp(*no);\ndcl-f QPRINT printer(212) usage(*output);\n*inlr = *on;",
    );
    let base = cli(&root, &["--catalog", &catalog], 0);
    let printer = &base["units"][0]["printers"][0];
    assert_eq!(printer["name"], "QPRINT");
    assert_eq!(printer["line"], 3);
    assert_eq!(printer["opening"], "program_entry");
    assert_eq!(printer["availability"], "unverified");
    assert!(printer["risk"].is_null());
    assert_eq!(base["units"][0]["interpreter"], "supported");
    assert!(rpgiv_rs::parse("**free\nctl-opt dftactgrp(*yes) actgrp(*caller);").is_err());
    tmp.write("catalog/empty.json", r#"{"QPRINT":{"OUT":["TEXT"]}}"#);
    assert_eq!(
        cli(&root, &["--catalog", &catalog], 0)["units"][0]["printers"][0],
        *printer
    );
    for state in ["missing", "available", "redirected"] {
        let r = cli(
            &root,
            &[
                "--printer",
                &format!("qprint={state}"),
                "--",
                EXE,
                "check",
                "--help",
            ],
            0,
        );
        assert_eq!(r["static_check"], base["static_check"]);
        assert_eq!(r["trial"]["status"], "passed");
        let p = &r["units"][0]["printers"][0];
        assert_eq!(p["availability"], state);
        assert_eq!(
            p["risk"]
                .as_str()
                .is_some_and(|s| s.contains("CPF4101") && s.contains("RNX1216")),
            state == "missing"
        );
    }
    cli(&root, &["--printer", "qprint=maybe"], 2);
    cli(
        &root,
        &[
            "--printer",
            "qprint=missing",
            "--printer",
            "QPRINT=available",
        ],
        2,
    );
}

#[test]
fn runtime_printer_distinguishes_manual_local_fixed_and_template_files() {
    let tmp = Temp::new("printer-scope");
    let root = tmp.path("src");
    tmp.write(
        "src/main.rpgle",
        "**free
dcl-f paper printer(80) template;
dcl-f manual printer(80) usropn;
dcl-f stock disk(80);
open manual;
dcl-proc work;
dcl-f report likefile(paper);
end-proc;",
    );
    let r = cli(
        &root,
        &["--printer", "manual=missing", "--printer", "report=missing"],
        0,
    );
    let p = r["units"][0]["printers"].as_array().unwrap();
    assert_eq!(p.len(), 2);
    assert_eq!(p[0]["opening"], "explicit");
    assert!(p[0]["risk"].is_null());
    assert_eq!(p[1]["opening"], "procedure_entry");
    assert!(p[1]["risk"].is_string());
    tmp.write(
        "src/main.rpgle",
        format!("{:<35}PRINTER\n", "     FOUTFILE   O    F  132"),
    );
    let r = cli(&root, &[], 0);
    assert_eq!(r["units"][0]["printers"][0]["name"], "OUTFILE");
}

#[test]
fn printer_inventory_obeys_copy_origins_and_local_file_shadowing() {
    let u = unit_with(
        "**free\n/copy device\ndcl-proc work;\ndcl-f base disk(80);\ndcl-f local likefile(base);\nend-proc;",
        &[(
            "device",
            "**free\ndcl-f base printer(80) template;\ndcl-f report likefile(base);",
        )],
        "{}",
        &Options::default(),
    );
    assert_eq!(u.printers.len(), 1);
    let p = &u.printers[0];
    assert_eq!(p.name, "REPORT");
    assert_eq!(p.at.included_from[0].line, 2);
    assert_eq!(p.at.file, "device");
}

#[test]
fn runtime_program_requires_pgm_even_with_a_matching_file() {
    let tmp = Temp::new("program-object");
    tmp.write("catalog/files.json", r#"{"LABX0001":{"OUT":["TEXT"]}}"#);
    tmp.write(
        "src/main.rpgle",
        "**free
ctl-opt dftactgrp(*no);
dcl-pr evalua extpgm('LABX0001');
  dato char(10);
end-pr;
dcl-s n char(10);
evalua(n);
*inlr=*on;",
    );
    let root = tmp.path("src");
    let cat = tmp.path("catalog");
    let base = cli(&root, &["--catalog", &cat], 0);
    let p = &base["units"][0]["programs"][0];
    assert_eq!(p["name"], "LABX0001");
    assert_eq!(p["prototype"], "EVALUA");
    assert_eq!(p["line"], 7);
    assert_eq!(p["conditional"], false);
    assert_eq!(p["availability"], "unverified");
    assert!(p["risk"].is_null());
    for state in ["missing", "available"] {
        let r = cli(
            &root,
            &["--catalog", &cat, "--program", &format!("labx0001={state}")],
            0,
        );
        assert_eq!(r["static_check"], base["static_check"]);
        let p = &r["units"][0]["programs"][0];
        assert_eq!(p["availability"], state);
        assert_eq!(
            p["risk"]
                .as_str()
                .is_some_and(|s| s.contains("MCH3401") && s.contains("0201")),
            state == "missing"
        );
    }
    cli(&root, &["--program", "LABX0001=file"], 2);
    cli(
        &root,
        &["--program", "a=available", "--program", "A=missing"],
        2,
    );
}

#[test]
fn runtime_programs_only_report_call_sites_and_keep_dynamic_targets_unknown() {
    let tmp = Temp::new("program-calls");
    tmp.write(
        "src/main.rpgle",
        "**free
dcl-pr entry extpgm('MAIN') end-pr;
dcl-pi entry end-pi;
dcl-pr unused extpgm('NEVER') end-pr;
dcl-s target char(10);
dcl-pr runIt extpgm(target) end-pr;
dcl-pr post extpgm end-pr;
if *in01;
  callp(e) runIt();
else;
  post();
endif;
dcl-proc helper;
dcl-pr post extpgm('OTHER') end-pr;
post();
end-proc;",
    );
    let r = cli(
        &tmp.path("src"),
        &["--program", "target=available", "--program", "post=missing"],
        0,
    );
    let calls = r["units"][0]["programs"].as_array().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(calls[0]["name"].is_null());
    assert_eq!(calls[0]["dynamic_target"], "TARGET");
    assert_eq!(calls[0]["availability"], "unverified");
    assert_eq!(calls[0]["conditional"], true);
    assert_eq!(calls[1]["name"], "POST");
    assert_eq!(calls[1]["conditional"], true);
    assert_eq!(calls[1]["availability"], "missing");
    assert_eq!(calls[2]["name"], "OTHER");
    assert_eq!(calls[2]["in_procedure"], true);
}

#[test]
fn runtime_programs_fixed_calls_and_included_calls_keep_their_origins() {
    let u = unit(&format!(
        "{:<25}{:<10}'WORKER'\n{:<25}{:<10}TARGET\n{:<25}{:<10}'BOUND'\n",
        "     C   01", "CALL", "     C", "CALL", "     C", "CALLB"
    ));
    assert_eq!(u.programs.len(), 2);
    assert!(u.programs[0].conditional);
    assert_eq!(u.programs[0].name.as_deref(), Some("WORKER"));
    assert_eq!(u.programs[1].dynamic_target.as_deref(), Some("TARGET"));
    assert!(!u.programs[1].conditional);
    let u = unit_with(
        "**free\ndcl-pr ping extpgm('SERVICE') end-pr;\n/copy actions\n// ping();\ndsply 'ping()';",
        &[("actions", "**free\ncallp ping();\nping();")],
        "{}",
        &Options::default(),
    );
    assert_eq!(u.programs.len(), 2);
    assert_eq!(u.programs[0].at.file, "actions");
    assert_eq!(u.programs[1].at.included_from[0].line, 3);
}

#[test]
fn runtime_programs_inventory_both_stages_before_a_trial() {
    let tmp = Temp::new("program-chain");
    tmp.write(
        "src/main.rpgle",
        "**free
ctl-opt dftactgrp(*no);
dcl-pr firstStep extpgm('LABX0001');
  input char(10);
end-pr;
dcl-pr secondStep extpgm('LABX0002');
  mode char(4);
  input char(10);
  output char(20480);
end-pr;
dcl-s action char(4);
dcl-s item char(10);
dcl-s buffer char(20480);
if *in01;
  firstStep(item);
  callp secondStep(action:item:buffer);
endif;
*inlr=*on;",
    );
    let root = tmp.path("src");
    for first in ["missing", "available"] {
        let r = cli(
            &root,
            &[
                "--program",
                &format!("LABX0001={first}"),
                "--program",
                "LABX0002=missing",
            ],
            0,
        );
        assert_eq!(r["trial"]["status"], "not_requested");
        let calls = r["units"][0]["programs"].as_array().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|c| c["conditional"] == true));
        assert_eq!(calls[0]["name"], "LABX0001");
        assert_eq!(calls[0]["availability"], first);
        assert_eq!(calls[0]["risk"].is_string(), first == "missing");
        assert_eq!(calls[1]["name"], "LABX0002");
        assert_eq!(calls[1]["line"], 16);
        assert_eq!(calls[1]["availability"], "missing");
        assert!(calls[1]["risk"].as_str().unwrap().contains("MCH3401"));
    }
}

#[test]
fn nullable_sum_is_a_runtime_risk_only_for_unprotected_targets() {
    let tmp = Temp::new("sql-null");
    for (select, into, risk) in [
        ("sum(A)", ":total", true),
        ("sum(A)", ":total :ni", false),
        ("sum(A)", ":total indicator :ni", false),
        ("coalesce(sum(A),0)", ":total", false),
        ("count(*)", ":total", false),
        ("count(*), sum(A)", ":ni, :total", true),
    ] {
        tmp.write("src/test.sqlrpgle",format!("**free\ndcl-s total packed(15:2) inz(7);\ndcl-s ni int(5);\nexec sql select {select} into {into} from QTEMP/LABA where N=1;"));
        let r = cli(&tmp.path("src"), &["--naming", "sys"], 3);
        let u = &r["units"][0];
        assert_eq!(u["findings"], json!([]));
        assert_eq!(
            u["sql_risks"].as_array().unwrap().len(),
            usize::from(risk),
            "{select} {into}"
        );
        if risk {
            assert_eq!(u["sql_risks"][0]["ibm_message"], "SQL0305");
            assert_eq!(u["sql_risks"][0]["target"], "TOTAL");
        }
    }
}

#[test]
fn procedure_export_rejects_arguments_but_allows_extproc_on_the_prototype() {
    let tmp = Temp::new("procedure-export");
    let root = tmp.path("src");
    let src = "**free
ctl-opt nomain;
dcl-proc nombre export(*dclcase);
 dcl-pi *n;
 end-pi;
 return;
end-proc;";
    tmp.write("src/demo.rpgle", src);
    let r = cli(&root, &[], 1);
    let issues = r["units"][0]["findings"].as_array().unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["ibm_message"], "RNF1507");
    assert_eq!(issues[0]["certainty"], "definite");
    assert_eq!(issues[0]["line"], 3);
    assert_eq!(issues[0]["column"], 23);
    let plain = src.replace("export(*dclcase)", "export");
    tmp.write("src/demo.rpgle", &plain);
    cli(&root, &[], 0);
    for external in ["'nombre'", "*dclcase"] {
        tmp.write(
            "src/demo.rpgle",
            plain.replace(
                "dcl-proc",
                &format!("dcl-pr nombre extproc({external});\nend-pr;\ndcl-proc"),
            ),
        );
        cli(&root, &[], 0);
    }
    free(
        "ctl-opt nomain;\ndcl-s item char(1) export(*dclcase);\ndcl-proc demo export; // export(*dclcase)\ndsply 'export(*dclcase)';\nend-proc;",
        &[],
    );
    let u = unit_with(
        "**free\nctl-opt nomain;\n/copy helper",
        &[(
            "helper",
            "**free\ndcl-proc demo ExPoRt\n  ('alias');\nend-proc;",
        )],
        "{}",
        &Options::default(),
    );
    assert_eq!(found(&u), [("procedure-export-argument", 3)]);
    assert_eq!(u.findings[0].at.included_from[0].line, 3);
}

#[test]
fn binding_checks_selected_strong_providers_by_exact_external_name() {
    let tmp = Temp::new("bind-strong");
    let dir = tmp.path("src");
    tmp.write(
        "src/helper.rpgle",
        "**free
ctl-opt nomain;
dcl-pr JxSystem extproc('system');
end-pr;
dcl-pr unused extproc('never') end-pr;
dcl-proc JxSystem export;
dcl-pi *n;
end-pi;
return;
end-proc;",
    );
    let base = cli(&dir, &[], 0);
    assert_eq!(base["binding"]["status"], "unverified");
    let check = |symbols: Value| {
        let path = tmp.write(
            "inventory.json",
            json!({"providers":[{"name":"LAB/RUNTIME","strong":symbols}]}).to_string(),
        );
        let r = cli(&dir, &["--bind-inventory", &path], 0);
        assert_eq!(r["native"]["bind"], "not_run");
        assert_eq!(r["static_check"], base["static_check"]);
        r["binding"].clone()
    };
    let conflict = check(json!(["system"]));
    assert_eq!(conflict["status"], "issues");
    assert_eq!(
        conflict["symbols"]["system"]["providers"],
        json!(["module:helper.rpgle", "provider:LAB/RUNTIME"])
    );
    assert_eq!(conflict["symbols"]["system"]["ibm_message"], "CPD5D03");
    for other in [json!([]), json!(["SYSTEM"]), json!(["System"])] {
        let r = check(other);
        assert_eq!(r["status"], "no_conflicts");
        assert_eq!(r["symbols"]["system"]["status"], "unique");
        assert!(r["symbols"]["never"].is_null());
    }
}

#[test]
fn binding_references_require_use_and_an_explicit_inventory() {
    let tmp = Temp::new("bind-import");
    let dir = tmp.path("src");
    tmp.write(
        "src/main.rpgle",
        "**free
dcl-pr useIt extproc('Mixed') end-pr;
dcl-pr unused extproc('Absent') end-pr;
useIt();",
    );
    assert_eq!(cli(&dir, &[], 0)["binding"]["status"], "unverified");
    for (symbol, expected) in [("Mixed", "unique"), ("MIXED", "unresolved")] {
        let path = tmp.write(
            "links.json",
            json!({"providers":[{"name":"LAB/S","strong":[symbol]}]}).to_string(),
        );
        let r = cli(&dir, &["--bind-inventory", &path], 0);
        assert_eq!(r["binding"]["symbols"]["Mixed"]["status"], expected);
        assert!(r["binding"]["symbols"]["Absent"].is_null());
    }
    let invalid = tmp.write(
        "bad.json",
        r#"{"providers":[{"name":"X","strong":[]},{"name":"X","strong":[]}]}"#,
    );
    cli(&dir, &["--bind-inventory", &invalid], 2);
}

#[test]
fn binding_distinguishes_private_calls_and_two_selected_external_providers() {
    let tmp = Temp::new("bind-selected");
    let dir = tmp.path("src");
    tmp.write(
        "src/helper.rpgle",
        "**free
ctl-opt nomain;
dcl-pr localTask extproc('privateTask') end-pr;
dcl-proc mainTask export;
localTask();
end-proc;
dcl-proc localTask;
end-proc;",
    );
    let inventory=tmp.write("providers.json",r#"{"providers":[{"name":"A","strong":["same"]},{"name":"B","strong":["same"]}],"references":["other"]}"#);
    let r = cli(&dir, &["--bind-inventory", &inventory], 0);
    let s = &r["binding"]["symbols"];
    assert_eq!(s["same"]["status"], "duplicate_strong");
    assert_eq!(s["other"]["status"], "unresolved");
    assert_eq!(s["MAINTASK"]["status"], "unique");
    assert!(s["privateTask"].is_null());
}

#[test]
fn mixed_report_separates_definition_conflicts_and_repeated_key_uses() {
    let tmp = Temp::new("key-uses");
    let dir = tmp.path("src");
    tmp.write("catalog/STOCK.pf","     A          R RF\n     A            ID             9P 0\n     A            PRICE          7P 0\n     A          K ID");
    tmp.write(
        "src/demo.rpgle",
        "     FSTOCK     IF   E           K DISK
     DPRICE            S             10P 0
     DSEARCHID         S             12P 0
     C     LISTA         KLIST
     C                   KFLD                    SEARCHID
       chain lista stock;
       setll lista stock;
       reade(n) lista stock;",
    );
    let r = cli(&dir, &["--catalog", &tmp.path("catalog")], 1);
    assert_eq!(
        r["static_check"]["occurrences"],
        json!({"primary":2,"derived":1,"repeated":2})
    );
    assert_eq!(r["static_check"]["klist_mismatch_sites"], 3);
    let issues = r["units"][0]["findings"].as_array().unwrap();
    assert_eq!(issues.len(), 5);
    for (i, issue) in issues
        .iter()
        .filter(|f| f["ibm_message"] == "RNF7073")
        .enumerate()
    {
        assert_eq!(issue["line"], 5);
        assert_eq!(issue["used_at"]["line"], 6 + i);
        assert_eq!(
            issue["occurrence"],
            if i == 0 { "primary" } else { "repeated" }
        );
    }
}

#[test]
fn literal_array_indices_respect_bounds_and_scope() {
    let u = free(
        "dcl-s items char(4) dim(10) inz;
dcl-s n int(10);
ITEMS(11) = '';
items(1) = Items(0);
items(10) = items(1);
if n < 11;
  items(n) = items(n + 1);
endif;
dcl-proc local;
  dcl-s items char(4) dim(20);
  items(11) = '';
end-proc;",
        &[("array-index", 4), ("array-index", 5)],
    );
    for f in &u.findings {
        assert_eq!(f.ibm_message, Some("RNF0530"));
        assert_eq!(f.certainty, Certainty::Definite);
        assert_eq!(f.declared_at.as_ref().unwrap().line, 2);
    }
}

#[test]
fn literal_array_indices_follow_copies_and_mixed_cards() {
    let u = unit_with(
        "**free\n/copy defs\n/copy body\n",
        &[
            ("defs", "**free\ndcl-s slots int(10) dim(10);"),
            ("body", "**free\nslots(11) = 2;"),
        ],
        "{}",
        &Options::default(),
    );
    assert_eq!(found(&u), [("array-index", 2)]);
    assert_eq!(u.findings[0].at.file, "body");
    assert_eq!(u.findings[0].declared_at.as_ref().unwrap().file, "defs");
    let u = unit(
        "     DITEMS            S              4A   DIM(10)\n      /free\n       items(0) = '';\n      /end-free\n     C                   EVAL      ITEMS(11) = ''",
    );
    assert_eq!(found(&u), [("array-index", 3), ("array-index", 5)]);
}

#[test]
fn literal_array_indices_skip_unrelated_names_and_unknown_dimensions() {
    free(
        "dcl-s items int(10) dim(2);
dcl-s other int(10) dim(%elem(items));
dcl-ds row qualified;
  items int(10) dim(20);
end-ds;
row.items(11) = other(11);
dcl-s label char(20);
label = 'items(11)';",
        &[],
    );
}

#[test]
fn fixed_condition_requires_closure_after_all_continuations() {
    let src = "       ctl-opt dftactgrp(*no);
       dcl-s x int(10) inz;
     c                   if        (x = 1 or x = 2)
     c                             or (x = 3
     c                             and x <> 4
     c* ignored )
     c* ignored (
       x = 5;
       endif;
       *inlr = *on;";
    let u = unit(src);
    assert_eq!(found(&u), [("missing-right-parenthesis", 4)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF0312"));
    let valid = src.replace(
        "       x = 5;",
        "     c                             and x < 9)\n       x = 5;",
    );
    assert!(unit(&valid).findings.is_empty());
    assert!(
        unit("     C                   EVAL      msg = %trim('(')")
            .findings
            .is_empty()
    );
}

#[test]
fn date_width_warning_is_nonblocking_for_fixed_and_free_test() {
    for test in [
        "     c     *YMD          test(de)                fecha",
        "       TEST(DE) *YMD fecha;",
    ] {
        let src = format!(
            "       ctl-opt dftactgrp(*no);\n       dcl-s fecha zoned(8:0) inz(20240229);\n{test}\n       *inlr = *on;"
        );
        let u = unit(&src);
        assert!(u.findings.is_empty());
        assert_eq!(u.warnings.len(), 1, "{test}");
        let w = &u.warnings[0];
        assert_eq!((w.ibm_message, w.severity, w.at.line), ("RNF5287", 10, 3));
        assert!(
            unit(&src.replace("8:0", "6:0").replace("20240229", "240229"))
                .warnings
                .is_empty()
        );
        assert!(unit(&src.replace("*YMD", "*ISO")).warnings.is_empty());
    }
}

#[test]
fn fixed_positioned_date_uses_inclusive_width_and_explicit_decimals() {
    let member = |name: &str, from: usize, to: usize, ty: &str, scale: &str| {
        format!("     D  {name:<17}{from:7}{to:7}{ty:1}{scale:>2}")
    };
    let date = member("LABDATE", 1, 8, "", "0");
    assert_eq!(
        (&date[25..32], &date[32..39], &date[40..42]),
        ("      1", "      8", " 0")
    );
    let mut lines = vec![
        "     D                 DS".to_owned(),
        date,
        member("LABCHAR", 1, 8, "", ""),
        member("SHORT", 3, 8, "", "0"),
        member("LATER", 11, 18, "S", "0"),
        member("FRACTION", 1, 8, "", "2"),
        member("REVERSED", 9, 8, "", "0"),
    ];
    for field in [
        "LABDATE", "LABCHAR", "SHORT", "LABDATE", "FRACTION", "REVERSED", "LABDATE", "LATER",
    ] {
        lines.push(format!(
            "     c     *YMD          test(de)                {field}"
        ));
    }
    lines.push("       *inlr = *on;".into());
    let u = unit(&lines.join("\n"));
    assert!(u.findings.is_empty());
    assert_eq!(
        u.warnings
            .iter()
            .map(|w| (w.at.line, w.declared_at.line))
            .collect::<Vec<_>>(),
        [(8, 2), (11, 2), (14, 2), (15, 5)]
    );
    assert!(
        u.warnings.iter().all(|w| w.ibm_message == "RNF5287"
            && w.severity == 10
            && w.message.contains("8 digits"))
    );
}

#[test]
fn klist_report_preserves_all_bad_fields_and_counts_first_per_use() {
    let tmp = Temp::new("compound-uses");
    tmp.write("catalog/STOCK.pf","     A          R RF\n     A            ID             9P 0\n     A            PRICE          7P 0\n     A          K ID\n     A          K PRICE");
    tmp.write(
        "src/demo.rpgle",
        "     FSTOCK     IF   E           K DISK
     DSEARCHID         S             12P 0
     DCOST             S             10P 0
     C     LISTA         KLIST
     C                   KFLD                    SEARCHID
     C                   KFLD                    COST
       chain lista stock;
       setll lista stock;
       reade(n) lista stock;
       chain lista stock;",
    );
    let r = cli(&tmp.path("src"), &["--catalog", &tmp.path("catalog")], 1);
    assert_eq!(r["units"][0]["findings"].as_array().unwrap().len(), 8);
    assert_eq!(r["static_check"]["klist_mismatch_sites"], 4);
    assert_eq!(r["static_check"]["klist_mismatch_uses"], 4);
    assert_eq!(r["static_check"]["klist_additional_mismatches"], 4);
}

#[test]
fn repeated_copy_has_one_source_site_and_two_expanded_key_uses() {
    let tmp = Temp::new("copy-sites");
    tmp.write(
        "catalog/STOCK.pf",
        "     A          R RF\n     A            ID             9P 0\n     A          K ID",
    );
    tmp.write(
        "src/demo.rpgle",
        "     FSTOCK     IF   E           K DISK
     DSEARCHID         S             12P 0
     C     LISTA         KLIST
     C                   KFLD                    SEARCHID
      /copy probe.rpgleinc
      /copy probe.rpgleinc",
    );
    tmp.write("src/probe.rpgleinc", "       chain lista stock;\n");
    let r = cli(&tmp.path("src"), &["--catalog", &tmp.path("catalog")], 1);
    assert_eq!(r["static_check"]["klist_source_sites"], 1);
    assert_eq!(r["static_check"]["klist_mismatch_sites"], 2);
    assert_eq!(r["static_check"]["klist_mismatch_uses"], 2);
    assert_eq!(r["static_check"]["klist_additional_mismatches"], 0);
}

#[test]
fn nomain_nested_members_prioritize_dependencies_and_keep_both_declarations() {
    let src =
        "**free\nctl-opt nomain;\n/include 'inc/types.rpgleinc'\ndcl-proc run export;\nend-proc;";
    let head = "**free\n/copy *LIBL/QCPYSRC,ZTYPE\n/copy *LIBL/QCPYSRC,ATYPE\n/copy *LIBL/QCPYSRC,ROW\n/copy *LIBL/QCPYSRC,FIELDS\n/copy *LIBL/QCPYSRC,ENDT";
    let mut copies = vec![
        ("'inc/types.rpgleinc'", head),
        ("*LIBL/QCPYSRC,ATYPE", "**free\ndcl-s alias like(root);"),
        (
            "*LIBL/QCPYSRC,ROW",
            "**free\ndcl-ds row extname('ZFILE') qualified template end-ds;",
        ),
        ("*LIBL/QCPYSRC,FIELDS", "**free\ndcl-f afile keyed;"),
        ("*LIBL/QCPYSRC,ENDT", "**free\ndcl-s item like(sku);"),
    ];
    let scan = |copies: &[(&str, &str)], catalog: &str| {
        unit_with(src, copies, catalog, &Options::default())
    };
    let u = scan(&copies, "{}");
    assert_eq!(u.copy_trace.len(), 6);
    assert_eq!(u.copy_trace[0].directive, "INCLUDE");
    assert!(u.copy_trace[1].resolved.is_none());
    assert_eq!(u.copy_trace[1].operand, "*LIBL/QCPYSRC,ZTYPE");
    assert_eq!(
        u.copy_trace[2].resolved.as_deref(),
        Some("*LIBL/QCPYSRC,ATYPE")
    );
    assert_eq!(u.incomplete[0].check, "copy-member");
    let at = u.incomplete[0].at.as_ref().unwrap();
    assert_eq!((at.line, at.included_from[0].line), (2, 3));
    let missing = u
        .incomplete
        .iter()
        .filter(|g| g.check == "external-description")
        .map(|g| g.at.as_ref().unwrap().file.as_str())
        .collect::<Vec<_>>();
    assert_eq!(missing, ["*LIBL/QCPYSRC,ROW", "*LIBL/QCPYSRC,FIELDS"]);
    let cat = r#"{"ZFILE":{"RZ":["SKU"]},"AFILE":{"RA":["SKU"]}}"#;
    copies.push((
        "*LIBL/QCPYSRC,ZTYPE",
        "**free\ndcl-s root char(3) template;",
    ));
    let ok = scan(&copies, cat);
    assert!(
        ok.findings.is_empty() && ok.incomplete.is_empty(),
        "{:?} {:?}",
        ok.findings,
        ok.incomplete
    );
    copies[1].1 = "**free\ndcl-s ROOT char(4) template;";
    let duplicate = scan(&copies, cat);
    assert_eq!(found(&duplicate), [("duplicate-declaration", 2)]);
    let f = &duplicate.findings[0];
    assert_eq!(f.at.file, "*LIBL/QCPYSRC,ATYPE");
    assert_eq!(f.at.included_from[0].line, 3);
    let prior = f.declared_at.as_ref().unwrap();
    assert_eq!(prior.file, "*LIBL/QCPYSRC,ZTYPE");
    assert_eq!(prior.included_from[0].line, 2);
}

#[test]
fn shared_copy_is_scoped_per_unit_and_respects_guards() {
    let tmp = Temp::new("nomain-guards");
    tmp.write(
        "src/inc/types.rpgleinc",
        "**free\n/copy *LIBL/QCPYSRC,SHAPE\n",
    );
    for name in ["first", "second"] {
        tmp.write(&format!("src/{name}.rpgle"),"**free\nctl-opt nomain;\n/include 'inc/types.rpgleinc'\n/include 'inc/types.rpgleinc'\n");
    }
    let dir = tmp.path("src");
    let partial = cli(&dir, &[], 3);
    assert_eq!(partial["static_check"]["status"], "incomplete");
    let shape = tmp.write(
        "members/shape.rpgleinc",
        "**free\n/if not defined(SEEN)\n/define SEEN\ndcl-s note char(2);\n/endif\n",
    );
    let member = format!("*LIBL/QCPYSRC,SHAPE={shape}");
    let ok = cli(&dir, &["--member", &member], 0);
    for u in ok["units"].as_array().unwrap() {
        assert_eq!(u["copies"].as_array().unwrap().len(), 2);
        assert_eq!(u["copy_trace"].as_array().unwrap().len(), 4);
    }
    tmp.write("members/shape.rpgleinc", "**free\ndcl-s note char(2);\n");
    let bad = cli(&dir, &["--member", &member], 1);
    assert_eq!(bad["static_check"]["errors"]["definite"], 2);
    for u in bad["units"].as_array().unwrap() {
        let f = &u["findings"][0];
        assert_eq!(f["declared_at"]["included_from"][1]["line"], 3);
        assert_eq!(f["included_from"][1]["line"], 4);
    }
}

#[test]
fn nomain_extname_collisions_follow_visible_names_and_copy_order() {
    let run = |ty: &str, definition: &str, usage: &str| {
        let mut cat = Catalog::default();
        cat.add_dds("TABLE1","     A          R FIRST\n     A            COMMON         9P 0\n     A            OWN            4A").unwrap();
        if !ty.is_empty() {
            cat.add_dds("TABLE2",&format!("     A          R SECOND\n     A            COMMON     {ty}\n     A            EXTRA          6A\n     A          K EXTRA")).unwrap();
        }
        let resolver = |name: &str, _: &str| {
            Some(Copy {
                file: name.into(),
                text: match name {
                    "types" => "**free\n/copy zfirst\n/copy asecond".into(),
                    "zfirst" => "**free\ndcl-ds typeA extname('TABLE1') template end-ds;".into(),
                    "asecond" => format!("**free\ndcl-ds typeB {definition}"),
                    _ => return None,
                },
            })
        };
        check(
            "service.rpgle",
            &format!(
                "**free\nctl-opt nomain;\n/include types\n{usage}\ndcl-proc work export;\nend-proc;"
            ),
            &resolver,
            &cat,
            &Options::default(),
        )
    };
    let plain = "extname('TABLE2') template end-ds;";
    for ty in ["   12P 0", "    9P 0", "    9A"] {
        for usage in ["", "dcl-s result like(common);"] {
            let u = run(ty, plain, usage);
            assert_eq!(found(&u), [("external-subfield-collision", 2)]);
            let f = &u.findings[0];
            assert_eq!(f.ibm_message, Some("RNF3804"));
            assert_eq!(f.at.file, "asecond");
            assert_eq!(f.at.included_from[0].line, 3);
            let first = f.declared_at.as_ref().unwrap();
            assert_eq!(first.file, "zfirst");
            assert_eq!(first.included_from[0].line, 2);
            assert!(f.message.contains("COMMON"));
        }
    }
    for (definition, usage) in [
        (
            "extname('TABLE2') qualified template end-ds;",
            "dcl-s result like(common);",
        ),
        (
            "extname('TABLE2') prefix(B_) template end-ds;",
            "dcl-s result like(b_common);",
        ),
        (
            "extname('TABLE2') template;\nother extfld('COMMON');\nend-ds;",
            "dcl-s result like(other);",
        ),
        (
            "extname('TABLE2':*key) template end-ds;",
            "dcl-s result like(extra);",
        ),
    ] {
        let u = run("   12P 0", definition, usage);
        assert!(
            u.findings.is_empty() && u.incomplete.is_empty(),
            "{:?} {:?}",
            u.findings,
            u.incomplete
        );
    }
    let missing = run("", plain, "dcl-s result like(extra);");
    assert!(missing.findings.is_empty());
    assert_eq!(missing.incomplete[0].check, "external-description");
    assert_eq!(missing.incomplete[0].at.as_ref().unwrap().file, "asecond");
}

#[test]
fn external_members_are_scoped_and_incomplete_renames_do_not_pass() {
    let cat = r#"{"LEFTFILE":{"RL":["CODE"]},"RIGHTFILE":{"RR":["CODE"]}}"#;
    let run = |body: &str| {
        unit_with(
            &format!("**free\nctl-opt nomain;\n{body}"),
            &[],
            cat,
            &Options::default(),
        )
    };
    let separate = run("dcl-proc p;
dcl-ds a extname('LEFTFILE') template end-ds;
dcl-s v like(code);
end-proc;
dcl-proc q;
dcl-ds b extname('RIGHTFILE') template end-ds;
dcl-s v like(code);
end-proc;");
    assert!(separate.findings.is_empty() && separate.incomplete.is_empty());
    for declaration in ["renamed extfield('CODE');", "renamed extfld('UNKNOWN');"] {
        let u = run(&format!(
            "dcl-ds a extname('LEFTFILE') template;\n{declaration}\nend-ds;"
        ));
        assert_eq!(gaps(&u), ["external-rename"]);
    }
    let u = run("dcl-ds a extname('LEFTFILE':*key) template end-ds;");
    assert_eq!(gaps(&u), ["external-description"]);
    let u = run(
        "dcl-ds a extname('LEFTFILE') template end-ds;\ndcl-ds b extname('RIGHTFILE') template end-ds;",
    );
    assert_eq!(found(&u), [("external-subfield-collision", 4)]);
    let u = run("dcl-ds a extname('LEFTFILE') qualified template end-ds;\ndcl-s v like(code);");
    assert_eq!(found(&u), [("undefined-reference", 4)]);
}

#[test]
fn duplicate_like_reports_the_first_binding_across_copies_before_external_conflicts() {
    let catalog = r#"{"TX":{"RX":["CODE"]},"TY":{"RY":["CODE"]}}"#;
    for second in [
        "**free\ndcl-s value like(base);",
        "     C     *LIKE         DEFINE    BASE          VALUE",
        "**free\ndcl-ds row;\nvalue like(base);\nend-ds;",
    ] {
        let src = "**free\nctl-opt nomain;\n/include defs\n/copy aexternal";
        let copies = [
            (
                "defs",
                "**free\ndcl-s base char(3);\ndcl-s value like(base);\n/copy zrepeat",
            ),
            ("zrepeat", second),
            (
                "aexternal",
                "**free\ndcl-ds a extname('TX') template end-ds;\ndcl-ds b extname('TY') template end-ds;",
            ),
        ];
        let u = unit_with(src, &copies, catalog, &Options::default());
        assert_eq!(
            u.findings.iter().map(|f| f.ibm_message).collect::<Vec<_>>(),
            [Some("RNF3316"), Some("RNF3804")],
            "{second}"
        );
        let f = &u.findings[0];
        assert_eq!(f.at.file, "zrepeat");
        assert_eq!(f.at.included_from.len(), 2);
        let first = f.declared_at.as_ref().unwrap();
        assert_eq!((first.file.as_str(), first.line), ("defs", 3));
    }
}
#[test]
fn like_operands_qualified_members_and_file_fields_are_not_redefinitions() {
    let src = "**free
dcl-f items keyed;
dcl-s value like(code);
dcl-s other like(code);
dcl-ds row qualified;
value like(code);
end-ds;
dcl-proc work;
dcl-s value like(code);
end-proc;";
    let u = unit_with(
        src,
        &[],
        r#"{"ITEMS":{"R":["CODE","VALUE"]}}"#,
        &Options::default(),
    );
    assert!(u.findings.is_empty(), "{:?}", u.findings);
}

#[test]
fn catalog_expansion_exposes_only_shared_names_not_renamed_by_extfld() {
    let run = |left: &[&str], right: &[&str], qualified: bool| {
        let catalog = json!({"LEFTFILE":{"RL":left},"RIGHTFILE":{"RR":right}});
        let qualifier = if qualified { "qualified" } else { "" };
        let src = format!(
            "**free
ctl-opt nomain;
dcl-ds A extname('LEFTFILE') template;
  renamed extfld('OTHER');
end-ds;
dcl-ds B extname('RIGHTFILE') {qualifier} template end-ds;
dcl-s localValue like(renamed);"
        );
        unit_with(&src, &[], &catalog.to_string(), &Options::default())
    };
    let left = ["ID", "OTHER"];
    let reduced = run(&left, &["VALOR"], false);
    assert!(reduced.findings.is_empty() && reduced.incomplete.is_empty());

    let expanded = run(&left, &["VALOR", "ID"], false);
    assert_eq!(found(&expanded), [("external-subfield-collision", 6)]);
    let conflict = &expanded.findings[0];
    assert_eq!(conflict.ibm_message, Some("RNF3804"));
    assert_eq!(conflict.declared_at.as_ref().unwrap().line, 3);
    assert!(conflict.message.starts_with("ID "));
    assert!(run(&left, &["VALOR", "ID"], true).findings.is_empty());

    // OTHER occurs in both descriptions but is visible as RENAMED in A.
    let left = ["ID", "OTHER", "STATUS"];
    let right = ["VALOR", "ID", "STATUS", "OTHER"];
    let two = run(&left, &right, false);
    assert_eq!(two.findings.len(), 2);
    for (finding, name) in two.findings.iter().zip(["ID", "STATUS"]) {
        assert_eq!(finding.ibm_message, Some("RNF3804"));
        assert!(finding.message.starts_with(&format!("{name} ")));
        assert_eq!(finding.declared_at.as_ref().unwrap().line, 3);
        assert_eq!(finding.at.line, 6);
    }
    assert!(run(&left, &right, true).findings.is_empty());
}

#[test]
fn large_mixed_report_keeps_later_codes_even_when_the_rule_is_shared() {
    let tmp = Temp::new("mixed-codes");
    let fields: Vec<_> = (0..101).map(|n| format!("FIELD{n}")).collect();
    tmp.write(
        "catalog/templates.json",
        json!({"LEFTFILE":{"RL":fields},"RIGHTFILE":{"RR":fields}}).to_string(),
    );
    tmp.write(
        "catalog/STOCK.pf",
        "     A          R RF\n     A            ID             9P 0\n     A          K ID",
    );
    let mut source = String::from(
        "       ctl-opt nomain;
     FSTOCK     IF   E           K DISK
       dcl-s base char(1);
       dcl-s alias like(base);
       dcl-s alias like(base);
       dcl-ds a extname('LEFTFILE') template end-ds;
       dcl-ds b extname('RIGHTFILE') template end-ds;
       dcl-s searchid packed(12:0);
       dcl-proc work export;
     C     LISTA         KLIST
     C                   KFLD                    SEARCHID
",
    );
    source.push_str(&"       chain lista stock;\n".repeat(8));
    source.push_str("       chain searchid stock;\n       setll missing stock;\n       end-proc;");
    tmp.write("src/service.rpgle", source);
    let dir = tmp.path("src");
    let catalog = tmp.path("catalog");
    let report = cli(&dir, &["--catalog", &catalog], 1);
    let findings = report["units"][0]["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 112);
    assert_eq!(
        report["static_check"]["occurrences"],
        json!({"primary":105,"derived":0,"repeated":7})
    );
    let out = Command::new(EXE)
        .args(["check", &dir, "--catalog", &catalog])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(report["static_check"]["errors"]["locations"], 5);
    assert!(text.contains("105 primary, 0 derived, 7 repeated. Distinct rule locations: 5."));
    for (code, total) in [
        ("RNF3316", 1),
        ("RNF3804", 101),
        ("RNF7073", 8),
        ("RNF7078", 1),
        ("RNF7030", 1),
    ] {
        assert_eq!(
            findings.iter().filter(|f| f["ibm_message"] == code).count(),
            total,
            "{code}"
        );
        assert_eq!(
            text.lines()
                .filter(|line| line.starts_with("  ERROR ") && line.contains(code))
                .count(),
            total.min(5),
            "{code}"
        );
        if total > 5 {
            assert!(text.contains(&format!("{} more {code} errors", total - 5)));
        }
    }
}

#[test]
fn target_284_only_leaves_hash_declarations_unverified() {
    let tmp = Temp::new("ccsid-284");
    let dir = tmp.path("src");
    let run = |names: &[&str], code| {
        let mut src = String::from("**free\nctl-opt nomain;\n");
        for name in names {
            src.push_str(&format!("dcl-s {name} char(10);\n"));
        }
        src.push_str("dcl-proc Prueba export;\nreturn;\nend-proc;");
        tmp.write("src/example.rpgle", src);
        cli(&dir, &["--tgtccsid", "284"], code)
    };
    for names in [vec!["@dato"], vec!["$otro"], vec!["@dato", "$otro"]] {
        assert_eq!(run(&names, 0)["static_check"]["status"], "clean");
    }
    for names in [vec!["#tercero"], vec!["@dato", "$otro", "#tercero"]] {
        let report = run(&names, 3);
        let u = &report["units"][0];
        assert_eq!(u["findings"], json!([]));
        assert_eq!(u["incomplete"].as_array().unwrap().len(), 1);
        let gap = &u["incomplete"][0];
        assert_eq!(gap["check"], "target-ccsid");
        assert_eq!(gap["items"], json!(["#TERCERO"]));
        assert_eq!(gap["at"]["line"], names.len() + 2);
        let reason = gap["reason"].as_str().unwrap();
        assert!(reason.contains("284") && reason.contains("#") && !reason.contains("unmodeled"));
    }
    let u = run(&["@a$b#c"], 3);
    assert_eq!(u["units"][0]["incomplete"][0]["items"], json!(["@A$B#C"]));
    cli(&dir, &["--tgtccsid", "37"], 0);
    cli(&dir, &["--tgtccsid", "500"], 3);
}

#[test]
fn invalid_external_names_are_checked_before_qualification_and_excluded_from_scope() {
    let run = |field: &str, definition: &str, tail: &str| {
        unit_with(
            &format!("**free\nctl-opt nomain;\n/include types\n{tail}"),
            &[(
                "types",
                &format!("**free\ndcl-ds shape extname('DATA') template {definition}"),
            )],
            &json!({"DATA":{"REC":[field]}}).to_string(),
            &Options::default(),
        )
    };
    for name in ["A.B", "2CODE", "_CODE", "A-B", "UDATE"] {
        for body in ["end-ds;", "qualified end-ds;"] {
            let u = run(name, body, "");
            assert_eq!(
                found(&u),
                [("invalid-external-subfield", 2)],
                "{name} {body}"
            );
            let f = &u.findings[0];
            assert_eq!(f.ibm_message, Some("RNF3804"));
            assert_eq!(f.at.included_from[0].line, 3);
            assert!(f.message.contains(name));
        }
    }
    let ignored = run("_CODE", "end-ds;", "dcl-s result like(_code);");
    assert_eq!(
        found(&ignored),
        [("invalid-external-subfield", 2), ("undefined-reference", 4)]
    );
    for (name, body, tail) in [
        (
            "A.B",
            ";\nsafe extfld('A.B');\nend-ds;",
            "dcl-s result like(safe);",
        ),
        ("A.B", "qualified;\nsafe extfld('A.B');\nend-ds;", ""),
        ("2CODE", "prefix(P_) end-ds;", "dcl-s result like(p_2code);"),
        ("A.B", "prefix(P_:2) end-ds;", "dcl-s result like(p_b);"),
        ("GOOD_1", "end-ds;", "dcl-s result like(good_1);"),
    ] {
        let u = run(name, body, tail);
        assert!(
            u.findings.is_empty() && u.incomplete.is_empty(),
            "{:?}",
            u.findings
        );
    }
}

#[test]
fn external_alias_precedes_prefix_and_extfld() {
    let mut cat = Catalog::default();
    cat.add_dds(
        "DATA",
        &format!(
            "     A          R REC\n{:<44}ALIAS(LONG_NAME)\n{:<44}ALIAS(\"Mixed\")",
            "     A            A.B            9P 0", "     A            XYOTHER        6A"
        ),
    )
    .unwrap();
    let run = |body: &str| {
        check(
            "probe.rpgle",
            &format!("**free\ndcl-ds shape extname('DATA') alias {body}"),
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    for src in [
        "prefix(P_:2) end-ds;\ndcl-s a like(p_long_name);\ndcl-s b like(p_other);",
        "prefix(P_);\nsafe extfld('LONG_NAME');\nend-ds;\ndcl-s a like(safe);",
    ] {
        let u = run(src);
        assert!(
            u.findings.is_empty() && u.incomplete.is_empty(),
            "{:?} {:?}",
            u.findings,
            u.incomplete
        );
    }
}

#[test]
fn external_names_under_284_only_report_unverified_hash_after_renaming() {
    let tmp = Temp::new("external-284");
    tmp.write(
        "catalog/names.json",
        r##"{"DATA":{"REC":["@FIELD","$FIELD","#FIELD"]}}"##,
    );
    let dir = tmp.path("src");
    let catalog = tmp.path("catalog");
    let args = ["--catalog", catalog.as_str(), "--tgtccsid", "284"];
    tmp.write(
        "src/test.rpgle",
        "**free\ndcl-ds shape extname('DATA') qualified end-ds;",
    );
    let r = cli(&dir, &args, 3);
    assert_eq!(r["units"][0]["incomplete"][0]["items"], json!(["#FIELD"]));
    tmp.write(
        "src/test.rpgle",
        "**free\ndcl-ds shape extname('DATA') qualified;\nsafe extfld('#FIELD');\nend-ds;",
    );
    cli(&dir, &args, 0);
}

#[test]
fn missing_alias_metadata_and_national_names_are_uncertain() {
    for (keyword, field, expected) in [
        ("alias", "A.B", "external-alias"),
        ("qualified", "ÑFIELD", "external-name-ccsid"),
    ] {
        let u = unit_with(
            &format!("**free\ndcl-ds shape extname('DATA') {keyword} end-ds;"),
            &[],
            &json!({"DATA":{"REC":[field]}}).to_string(),
            &Options::default(),
        );
        assert_eq!(gaps(&u), [expected]);
        assert!(u.findings.is_empty());
    }
}

#[test]
fn qualified_like_resolves_only_the_selected_structure() {
    let run = |fields: &str, before: &str, body: &str| {
        unit_with(
            &format!(
                "**free\n{before}\ndcl-ds t extname('TESTPF') qualified template {body}\ndcl-s p like(t.p) template;"
            ),
            &[],
            &format!(r#"{{"TESTPF":{{"REC":[{fields}]}}}}"#),
            &Options::default(),
        )
    };
    for before in ["", "dcl-ds other qualified;\np char(1);\nend-ds;"] {
        let u = run("\"OTHER\"", before, "end-ds;");
        assert_eq!(u.findings.len(), 1, "{before} {:?}", u.findings);
        let f = &u.findings[0];
        assert_eq!(f.ibm_message, Some("RNF7030"));
        assert!(f.message.contains("T.P"));
        assert_eq!(f.declared_at.as_ref().unwrap().line + 1, f.at.line);
        assert_eq!(f.occurrence, rpgiv_rs::check::Occurrence::Primary);
    }
    for (fields, body) in [
        ("\"P\"", "end-ds;"),
        ("\"XP\"", "prefix('':1) end-ds;"),
        ("\"A.B\"", ";\np extfld('A.B');\nend-ds;"),
    ] {
        let u = run(fields, "", body);
        assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
    }
    let u = run("", "", "end-ds;");
    assert!(u.findings.is_empty() && gaps(&u).contains(&"qualified-like"));
    let u = run("\"P\"", "", "prefix(X_) end-ds;");
    assert_eq!(found(&u), [("qualified-like", 4)]);
}

#[test]
fn qualified_like_ignored_member_and_sql_are_derived() {
    let u = unit_with(
        "**free\ndcl-ds t extname('TESTPF') qualified template end-ds;\ndcl-s a like(t._bad);\ndcl-s b like(a);\nexec sql values 1 into :b;",
        &[],
        r#"{"TESTPF":{"REC":["_BAD"]}}"#,
        &Options::default(),
    );
    assert_eq!(
        found(&u),
        [
            ("invalid-external-subfield", 2),
            ("qualified-like", 3),
            ("dependent-like", 4),
            ("sql-host-like", 5)
        ]
    );
    assert!(
        u.findings[1..]
            .iter()
            .all(|f| f.occurrence == rpgiv_rs::check::Occurrence::Derived)
    );
    assert!(u.findings[2..].iter().all(|f| f.message.contains("T._BAD")));
}

#[test]
fn qualified_like_counts_declarations_and_respects_local_shadowing() {
    let u = unit(
        "**free\ndcl-s p char(2);\ndcl-ds t qualified template;\np char(2);\nend-ds;\ndcl-s valid like(t.p);\ndcl-proc test;\ndcl-ds t qualified template;\nother char(1);\nend-ds;\ndcl-s a like(t.p);\nend-proc;",
    );
    assert_eq!(found(&u), [("qualified-like", 11)]);
    assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 8);
    let src = "**free\ndcl-ds t extname('TESTPF') qualified template end-ds;\ndcl-s p like(t.p) template;\ndcl-s q like(t.q) template;\ndcl-s r like(t.r) template;\ndcl-s s like(t.s) template;";
    let u = unit_with(
        src,
        &[],
        r#"{"TESTPF":{"REC":["OTHER"]}}"#,
        &Options::default(),
    );
    assert_eq!(
        found(&u),
        [
            ("qualified-like", 3),
            ("qualified-like", 4),
            ("qualified-like", 5),
            ("qualified-like", 6),
        ]
    );
    assert!(
        u.findings
            .iter()
            .all(|f| f.ibm_message == Some("RNF7030") && f.certainty == Certainty::Conditional)
    );
    let u = unit(src);
    assert!(u.findings.is_empty() && gaps(&u).contains(&"qualified-like"));
}

#[test]
fn like_result_after_external_subfield_is_a_conditional_conflict() {
    let mut cat = Catalog::default();
    for file in ["A", "B"] {
        cat.add_dds(
            file,
            "     A          R REC\n     A            IMPORTE        9P 2",
        )
        .unwrap();
    }
    let run = |body: &str, tail: &str| {
        let copy = format!("**free\ndcl-ds fuente extname('A') {body}");
        check(
            "main.rpgle",
            &format!(
                "**free\ndcl-ds base extname('B') qualified template end-ds;\n/copy fields\n{tail}"
            ),
            &|_: &str, _: &str| {
                Some(Copy {
                    file: "fields".into(),
                    text: copy.clone(),
                })
            },
            &cat,
            &Options::default(),
        )
    };
    let reverse = check(
        "reverse.rpgle",
        "**free\ndcl-ds base extname('B') qualified template end-ds;\ndcl-s importe like(base.importe) template;\ndcl-ds fuente extname('A') template end-ds;",
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert!(reverse.findings.is_empty());
    let result = "dcl-s importe like(base.importe) template;";
    let u = run("template end-ds;", result);
    assert_eq!(found(&u), [("external-like-collision", 4)]);
    let f = &u.findings[0];
    assert_eq!(f.ibm_message, Some("RNF3316"));
    assert_eq!(f.certainty, Certainty::Conditional);
    assert_eq!(f.at.column, 7);
    let prior = f.declared_at.as_ref().unwrap();
    assert_eq!(
        (prior.file.as_str(), prior.line, prior.included_from[0].line),
        ("fields", 2, 3)
    );
    for body in [
        "qualified template end-ds;",
        "prefix(x_) template end-ds;",
        "template;\nold extfld('IMPORTE');\nend-ds;",
    ] {
        let u = run(body, result);
        assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
    }
    for tail in [
        "dcl-s other like(importe);",
        "dcl-s other like(base.importe);",
        "dcl-ds view qualified;\nimporte like(base.importe);\nend-ds;",
        "dcl-proc worker;\ndcl-s importe like(base.importe);\nend-proc;",
    ] {
        let u = run("template end-ds;", tail);
        assert!(u.findings.is_empty(), "{u:?}");
    }
    let u = run(
        "prefix(x_) template end-ds;",
        "dcl-s x_importe like(base.importe);",
    );
    assert_eq!(found(&u), [("external-like-collision", 4)]);
    let u = run("template end-ds;", &format!("{result}\n{result}"));
    assert_eq!(
        found(&u),
        [("external-like-collision", 4), ("duplicate-declaration", 5)]
    );
    assert_eq!(u.findings[1].certainty, Certainty::Definite);
}

#[test]
fn identical_external_fields_collide_by_visible_name_not_position_or_file_input() {
    let dds = |rec: &str, count: usize, unique: bool| {
        let mut text = format!("     A          R {rec}\n");
        for n in 1..=count {
            let prefix = if unique && n == 5 { 'Z' } else { 'F' };
            text.push_str(&format!("     A            {prefix}{n:05}         9P 2\n"));
        }
        text
    };
    let mut cat = Catalog::default();
    cat.add_dds("FIRST", &dds("RONE", 56, false)).unwrap();
    cat.add_dds("SECOND", &dds("RTWO", 7, true)).unwrap();
    cat.add_dds("THIRD", &dds("RTHREE", 56, false)).unwrap();
    let run = |body: &str| {
        check(
            "test.rpgle",
            &format!("**free\ndcl-ds x extname('FIRST') template end-ds;\n{body}"),
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let partial = run("dcl-ds y extname('SECOND') template end-ds;\ndcl-s v like(z00005);");
    let names = |u: &Unit| {
        u.findings
            .iter()
            .map(|f| {
                assert_eq!(f.rule, "external-subfield-collision");
                assert_eq!(f.ibm_message, Some("RNF3804"));
                assert_eq!(f.certainty, Certainty::Conditional);
                assert_eq!(f.message.matches("PACKED(9:2)").count(), 2, "{}", f.message);
                assert_eq!(f.declared_at.as_ref().unwrap().line, 2);
                f.message.split_whitespace().next().unwrap().to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&partial),
        ["F00001", "F00002", "F00003", "F00004", "F00006", "F00007"]
    );
    let renamed = run(
        "dcl-ds y extname('SECOND') template;\nnewname extfld('F00003');\nend-ds;\ndcl-s v like(newname);\ndcl-s w like(f00003);",
    );
    assert_eq!(
        names(&renamed),
        ["F00001", "F00002", "F00004", "F00006", "F00007"]
    );
    assert_eq!(
        names(&run("dcl-ds y extname('THIRD') template end-ds;")),
        (1..=56).map(|i| format!("F{i:05}")).collect::<Vec<_>>()
    );
    let qualified = run(
        "dcl-ds y extname('SECOND') qualified template end-ds;\ndcl-s v like(y.f00001);\ndcl-s w like(f00001);",
    );
    assert!(qualified.findings.is_empty() && qualified.incomplete.is_empty());
    let files = check(
        "test.rpgle",
        "**free\ndcl-f first;\ndcl-f third;\ndcl-s v like(f00001);",
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert!(files.findings.is_empty(), "{files:?}");
}

#[test]
fn qtemp_qualified_extname_matches_native_diagnostic_locations_at_284() {
    use rpgiv_rs::check::{Target, check_with_target};
    let src = "**free
ctl-opt nomain;
dcl-ds PatternA extname('QTEMP/ZTTONE') template end-ds;
dcl-ds PatternB extname('QTEMP/ZTTTWO') template end-ds;
dcl-ds PatternC extname('QTEMP/ZTTTWO') qualified template end-ds;
dcl-s FXNUM like(PatternC.FXNUM) template;
dcl-s TestBad like(PatternC.FXTWO) template;
dcl-proc Probe export;
  return;
end-proc;";
    let run = |cat: &Catalog, source: &str| {
        check_with_target(
            "probe.rpgle",
            source,
            &|_: &str, _: &str| None,
            cat,
            &Options::default(),
            &Target {
                ccsid: Some(284),
                ..Target::default()
            },
        )
    };
    let mut cat = Catalog::default();
    for prefix in ["", "QTEMP/"] {
        cat.add_dds(&format!("{prefix}ZTTONE"),"     A          R ZTTONE\n     A            FXONE          7A\n     A            FXTWO          6P 2").unwrap();
        cat.add_dds(&format!("{prefix}ZTTTWO"),"     A          R ZTTTWO\n     A            FXONE          7A\n     A            FXNUM          3A").unwrap();
        let u = run(&cat, src);
        assert!(u.incomplete.is_empty(), "{:?}", u.incomplete);
        // EVFEVENT repeated RNF7030 three times for the single broken LIKE.
        assert_eq!(
            u.findings
                .iter()
                .map(|f| (f.at.line, f.ibm_message))
                .collect::<Vec<_>>(),
            [
                (4, Some("RNF3804")),
                (6, Some("RNF3316")),
                (7, Some("RNF7030"))
            ]
        );
        assert_eq!(u.findings[0].message.matches("CHAR(7)").count(), 2);
        assert!(u.findings[1].message.contains("FXNUM"));
        assert!(u.findings[2].message.contains("PATTERNC.FXTWO"));
    }
    cat.add_json(r#"{"OTHER/ZTTTWO":{"REC":["FXTWO"]}}"#)
        .unwrap();
    let u = run(&cat, &src.replace("QTEMP/ZTTTWO", "OTHER/ZTTTWO"));
    assert_eq!(
        found(&u),
        [("external-subfield-collision", 4), ("qualified-like", 6)]
    );
    assert!(u.findings[0].message.contains("FXTWO"));
    let u = run(&cat, &src.replace("QTEMP/ZTTTWO", "MISSING/ZTTTWO"));
    assert!(gaps(&u).contains(&"external-description"));
    assert!(u.findings.is_empty());
}

#[test]
fn qtemp_six_groups_count_locations_and_dependent_views() {
    use rpgiv_rs::check::{Occurrence, Target, check_with_target};
    use std::fmt::Write;
    let mut cat = Catalog::default();
    let mut table = |name: &str, fields: &[String]| {
        let mut dds = format!("     A          R R{name}\n");
        for field in fields {
            writeln!(dds, "     A            {field:<10}     7A").unwrap();
        }
        cat.add_dds(&format!("QTEMP/{name}"), &dds).unwrap();
    };
    let mut all = vec![];
    let mut before = String::new();
    let mut after = String::new();
    for (i, n) in [1, 10, 6, 5, 1, 56].into_iter().enumerate() {
        let fields: Vec<_> = (1..=n).map(|j| format!("G{i}{j:04}")).collect();
        table(&format!("SET{i}"), &fields);
        let ds = format!("dcl-ds group{i} extname('QTEMP/SET{i}')");
        writeln!(before, "{ds} template end-ds;").unwrap();
        if i == 5 {
            writeln!(after, "{ds} qualified template end-ds;").unwrap();
        } else {
            writeln!(after, "{ds} template;").unwrap();
            for f in &fields {
                writeln!(after, "new{f} extfld('{f}');").unwrap();
            }
            after.push_str("end-ds;\n");
        }
        all.extend(fields);
    }
    table("COMMON", &all);
    table("LEFTS", &["ITEM".into()]);
    table(
        "RIGHTS",
        &(1..=4).map(|i| format!("VAL{i}")).collect::<Vec<_>>(),
    );
    for fixed in [false, true] {
        for views in [false, true] {
            let mut src = String::from(
                "**free\nctl-opt nomain;\ndcl-ds original extname('QTEMP/COMMON') template end-ds;\n",
            );
            src.push_str(if fixed { &after } else { &before });
            src.push_str("dcl-ds lhs extname('QTEMP/LEFTS') qualified template end-ds;\ndcl-ds rhs extname('QTEMP/RIGHTS') qualified template end-ds;\ndcl-s ptr pointer;\n");
            src.push_str("dcl-ds raw extname('QTEMP/LEFTS') template end-ds;\n");
            if fixed {
                src.push_str("dcl-s viewItem like(lhs.item) based(ptr);\n");
            } else {
                src.push_str("dcl-s item like(lhs.item) template;\n");
            }
            let provider = if fixed { "rhs" } else { "lhs" };
            for i in 1..=4 {
                writeln!(src, "dcl-s alias{i} like({provider}.val{i}) template;").unwrap();
                if views {
                    writeln!(src, "dcl-s ref{i} like(alias{i}) based(ptr);").unwrap();
                }
            }
            src.push_str("dcl-proc probe export;\nreturn;\nend-proc;");
            let u = check_with_target(
                "groups.rpgle",
                &src,
                &|_: &str, _: &str| None,
                &cat,
                &Options::default(),
                &Target {
                    ccsid: Some(284),
                    ..Target::default()
                },
            );
            assert!(u.incomplete.is_empty(), "{:?}", u.incomplete);
            if fixed {
                assert!(u.findings.is_empty(), "{:?}", u.findings.first());
                continue;
            }
            let count = |rule| u.findings.iter().filter(|f| f.rule == rule).count();
            assert_eq!(count("external-subfield-collision"), 79);
            assert_eq!(count("external-like-collision"), 1);
            assert_eq!(count("qualified-like"), 4);
            assert_eq!(count("dependent-like"), if views { 4 } else { 0 });
            assert_eq!(u.findings.len(), if views { 88 } else { 84 });
            assert!(
                u.findings
                    .iter()
                    .filter(|f| f.rule == "dependent-like")
                    .all(|f| f.occurrence == Occurrence::Derived
                        && f.ibm_message == Some("RNF7030")
                        && f.message.contains("LHS.VAL"))
            );
        }
    }
}

#[test]
fn unqualified_ds_dot_access_requires_qualification() {
    let src = "**free\nctl-opt nomain;\ndcl-ds ModCtx align import;\npp pointer dim(8);\nready ind;\nend-ds;\ndcl-proc UnitA export;\nModCtx.ready = *on;\nend-proc;";
    let u = unit(src);
    assert_eq!(found(&u), [("unqualified-ds-access", 8)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF7591"));
    assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 3);
    for fixed in [
        src.replace("ModCtx.ready", "ready"),
        src.replace("align import", "qualified align import"),
        src.replace(
            "ModCtx.ready = *on;",
            "dcl-ds ModCtx qualified;\nready ind;\nend-ds;\nModCtx.ready = *on;",
        ),
    ] {
        assert!(unit(&fixed).findings.is_empty());
    }
}

#[test]
fn module_control_keyword_depends_on_explicit_object_type() {
    let tmp = Temp::new("module-option");
    tmp.write(
        "src/main.sqlrpgle",
        "**free\nctl-opt dftactgrp(*no);\n*inlr=*on;",
    );
    let root = tmp.path("src");
    let r = cli(&root, &["--objtype", "*MODULE", "--rpgppopt", "lvl2"], 1);
    assert_eq!(r["units"][0]["findings"][0]["ibm_message"], "RNF1324");
    cli(&root, &["--objtype", "pgm"], 0);
    cli(&root, &[], 0);
    cli(&root, &["--objtype", "unknown"], 2);
    tmp.write(
        "src/main.sqlrpgle",
        "**free\nctl-opt nomain;\ndcl-proc work export;\nreturn;\nend-proc;",
    );
    cli(&root, &["--objtype", "module"], 0);
}

#[test]
fn eval_checks_known_character_numeric_families_only() {
    let src = "**free\ndcl-s txt char(8);\ndcl-s amt packed(7:2);\ndcl-s copy like(amt);\ndcl-s seq int(10);\neval txt = amt;\ncopy = txt;\nseq = '12';\ntxt = 42;\ntxt = %char(copy);\ncopy = %dec(txt:7:2);\nseq = 2;\ntxt = 'OK';\nif txt = 'A';\nendif;";
    let u = unit(src);
    assert_eq!(
        found(&u),
        [
            ("eval-type", 6),
            ("eval-type", 7),
            ("eval-type", 8),
            ("eval-type", 9)
        ]
    );
    let src = "**free\ndcl-ds data extname('ITEMS') qualified template end-ds;\ndcl-s amount like(data.qty);\ndcl-s txt char(8);\namount = txt;";
    let u = unit(src);
    assert!(u.findings.is_empty() && gaps(&u).contains(&"external-description"));
    let mut cat = Catalog::default();
    cat.add_dds(
        "ITEMS",
        "     A          R REC\n     A            QTY            7P 2",
    )
    .unwrap();
    let u = check(
        "eval.rpgle",
        src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert_eq!(found(&u), [("eval-type", 5)]);
}

#[test]
fn native_time_assignment_controls() {
    for (ty, rhs, bad) in [
        ("time", "%dec(%time():*hms)", true),
        ("timestamp", "%dec(%time():*hms)", true),
        ("date", "%dec(%time():*hms)", true),
        ("packed(6:0)", "%dec(%time():*hms)", false),
        ("time", "%time()", false),
        ("time", "123456", true),
        ("time", "%time(123456:*hms)", false),
    ] {
        for op in ["", "eval "] {
            let u = unit(&format!(
                "**free\nctl-opt nomain;\ndcl-proc work export;\ndcl-s result {ty};\n{op}result = {rhs};\nend-proc;"
            ));
            if bad {
                assert_eq!(found(&u), [("eval-type", 5)], "{ty} {rhs}");
                assert_eq!(u.findings[0].ibm_message, Some("RNF7416"));
            } else {
                assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
            }
        }
    }
}

#[test]
fn external_time_assignment_follows_renames_and_derived_types() {
    let mut cat = Catalog::default();
    cat.add_dds(
        "CLOCKS",
        &format!(
            "     A          R REC\n{:<34}T\n{:<34}L\n{:<34}Z\n     A            HMS            6P 0",
            "     A            STIME", "     A            SDATE", "     A            STAMP"
        ),
    )
    .unwrap();
    let src = "**free\ndcl-ds rec extname('CLOCKS') qualified;\nstart extfld('STIME');\nend-ds;\ndcl-s a like(rec.start);\ndcl-s b like(a);\nb = %dec(%time():*hms);\nrec.sdate = 123456;\neval rec.stamp = 1;\nrec.start = %time();";
    let run = |src| {
        check(
            "clock.rpgle",
            src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let direct = run(
        "**free\ndcl-ds clock extname('CLOCKS') qualified end-ds;\nclock.stime = %dec(%time():*hms);\nclock.stime = %time();\nclock.hms = %dec(%time():*hms);\neval clock.stime = clock.hms;",
    );
    assert_eq!(found(&direct), [("eval-type", 3), ("eval-type", 6)]);
    assert!(direct.incomplete.is_empty());
    assert_eq!(
        found(&run(src)),
        [("eval-type", 7), ("eval-type", 8), ("eval-type", 9)]
    );
    assert_eq!(
        found(&run("**free\ndcl-f clocks;\nstime = 123456;")),
        [("eval-type", 3)]
    );
    assert_eq!(
        found(&run(
            "**free\ndcl-ds ctx extname('CLOCKS') end-ds;\nstime = 123456;"
        )),
        [("eval-type", 3)]
    );
}

#[test]
fn qualified_like_locations_do_not_depend_on_structure_sort_order() {
    for name in ["WType", "ZType", "WrongType", "ZrongType"] {
        let src = format!(
            "**free\ndcl-ds {name} extname('SOURCE') qualified template end-ds;\ndcl-ds valid extname('OTHER') qualified template end-ds;\n"
        );
        let src = (1..=4).fold(src, |s, i| {
            format!("{s}dcl-s XREF{i} like({name}.PART{i}) template;\n")
        });
        let u = unit_with(
            &src,
            &[],
            r#"{"SOURCE":{"R":["ID"]},"OTHER":{"R":["PART1","PART2","PART3","PART4"]}}"#,
            &Options::default(),
        );
        assert_eq!(
            found(&u),
            [
                ("qualified-like", 4),
                ("qualified-like", 5),
                ("qualified-like", 6),
                ("qualified-like", 7)
            ]
        );
        assert!(u.findings.iter().all(|f| f.ibm_message == Some("RNF7030")
            && f.occurrence == rpgiv_rs::check::Occurrence::Primary));
    }
}

#[test]
fn time_to_decimal_requires_explicit_conversion() {
    let mut cat = Catalog::default();
    cat.add_dds(
        "SLOTS",
        &format!(
            "     A          R SLOT\n{:<34}T\n     A            DIGITS         6P 0",
            "     A            STARTAT"
        ),
    )
    .unwrap();
    let run = |statement: &str| {
        check(
            "slots.rpgle",
            &format!(
                "**free\ndcl-ds slot extname('SLOTS') qualified end-ds;\ndcl-s clock time;\ndcl-s n packed(6:0);\ndcl-s copy like(slot.digits);\n{statement}"
            ),
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    for statement in [
        "n = %time();",
        "eval slot.digits = %time();",
        "copy = slot.startat;",
        "n = clock;",
    ] {
        let u = run(statement);
        assert_eq!(found(&u), [("eval-type", 6)], "{statement}");
        assert_eq!(u.findings[0].ibm_message, Some("RNF7416"));
    }
    for statement in [
        "slot.startat = %time();",
        "slot.digits = %dec(%time():*hms);",
        "n = %dec(clock:*hms);",
        "copy = slot.digits;",
    ] {
        let u = run(statement);
        assert!(
            u.findings.is_empty() && u.incomplete.is_empty(),
            "{statement}"
        );
    }
    let u = run("slot.startat = %dec(%time():*hms);");
    assert_eq!(found(&u), [("eval-type", 6)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF7416"));
}

#[test]
fn inverse_eval_native_matrix_at_284() {
    use rpgiv_rs::check::{ObjectType, Target, check_with_object_type};
    for (ty, expr, bad) in [
        ("packed(6:0)", "%time()", true),
        ("packed(8:0)", "%date()", true),
        ("packed(20:0)", "%timestamp()", true),
        ("char(8)", "%time()", true),
        ("char(6)", "%dec(%time():*hms)", true),
        ("packed(6:0)", "'123456'", true),
        ("time", "'12.34.56'", true),
        ("time", "%date()", true),
        ("time", "%timestamp()", true),
        ("timestamp", "%date()", true),
        ("date", "%date()", false),
        ("time", "t'12.34.56'", false),
        ("date", "D'2026-01-01'", false),
        ("packed(6:0)", "T'12.34.56'", true),
        ("timestamp", "%timestamp()", false),
    ] {
        for op in ["", "eval "] {
            let src = format!(
                "**free\nctl-opt nomain;\ndcl-proc work export;\ndcl-s result {ty};\n{op}result = {expr};\nend-proc;"
            );
            let u = check_with_object_type(
                "probe.rpgle",
                &src,
                &|_: &str, _: &str| None,
                &Catalog::default(),
                &Options::default(),
                &Target {
                    ccsid: Some(284),
                    ..Target::default()
                },
                Some(ObjectType::Module),
            );
            assert!(u.incomplete.is_empty());
            if bad {
                assert_eq!(found(&u), [("eval-type", 5)], "{ty} {expr}");
                assert_eq!(u.findings[0].ibm_message, Some("RNF7416"));
            } else {
                assert!(u.findings.is_empty(), "{ty} {expr}");
            }
        }
    }
}

#[test]
fn based_pointer_array_element_reports_one_primary_finding() {
    let src = "**free\nctl-opt nomain;\ndcl-ds box align import;\npp pointer dim(17);\nend-ds;\ndcl-s marks char(8) based(pp(1));";
    let u = unit(src);
    assert_eq!(found(&u), [("based-index", 6)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF3453"));
    assert_eq!(
        u.findings[0].occurrence,
        rpgiv_rs::check::Occurrence::Primary
    );
    for keyword in ["import", "export"] {
        let copy = format!("**free\ndcl-s pFirst pointer {keyword};");
        let u = unit_with(
            "**free\n/copy ptrs\ndcl-s marks char(8) based(pFirst);",
            &[("ptrs", &copy)],
            "{}",
            &Options::default(),
        );
        assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
    }
}

#[test]
fn eval_time_and_timestamp_are_distinct_for_local_and_external_receivers() {
    use rpgiv_rs::check::{ObjectType, Target, check_with_object_type};
    let mut cat = Catalog::default();
    cat.add_dds(
        "EVENTS",
        &format!(
            "     A          R REC\n{:<34}Z\n{:<34}T",
            "     A            STAMP", "     A            STARTAT"
        ),
    )
    .unwrap();
    let run = |statement: &str| {
        check_with_object_type(
            "probe.rpgle",
            &format!(
                "**free\nctl-opt nomain;\ndcl-s t timestamp(6);\ndcl-s h time;\ndcl-ds row extname('EVENTS') qualified end-ds;\ndcl-proc Example export;\n{statement}\nend-proc;"
            ),
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
            &Target {
                ccsid: Some(284),
                ..Target::default()
            },
            Some(ObjectType::Module),
        )
    };
    for op in ["", "eval "] {
        for (lhs, rhs, bad) in [
            ("t", "%time()", true),
            ("row.stamp", "%time()", true),
            ("row.stamp", "h", true),
            ("t", "row.startat", true),
            ("row.startat", "%timestamp()", true),
            ("h", "row.stamp", true),
            ("row.stamp", "%date()", true),
            ("t", "%dec(%time():*hms)", true),
            ("t", "%timestamp(*sys:3)", false),
            ("row.stamp", "%timestamp()", false),
            ("row.startat", "%time()", false),
            ("h", "row.startat", false),
        ] {
            let statement = format!("{op}{lhs} = {rhs};");
            let u = run(&statement);
            assert!(u.incomplete.is_empty(), "{statement}");
            if bad {
                assert_eq!(found(&u), [("eval-type", 7)], "{statement}");
                assert_eq!(u.findings[0].ibm_message, Some("RNF7416"));
                assert_eq!(u.findings[0].certainty, Certainty::Conditional);
            } else {
                assert!(u.findings.is_empty(), "{statement}");
            }
        }
    }
}

#[test]
fn native_timestamp_six_controls_match_at_line_five() {
    use rpgiv_rs::check::{ObjectType, Target, check_with_object_type};
    let mut catalog = Catalog::default();
    catalog
        .add_dds(
            "QTEMP/ZTEXAM",
            &format!(
                "     A          R ZTEXAM\n{:<34}Z",
                "     A            CLOCKFIELD"
            ),
        )
        .unwrap();
    for declaration in [
        "dcl-s ClockField timestamp(6);",
        "dcl-ds LocalRow extname('QTEMP/ZTEXAM') end-ds;",
    ] {
        for (rhs, rejected) in [
            ("%time()", true),
            ("%timestamp(*sys:3)", false),
            ("%dec(%time():*hms)", true),
        ] {
            let src = format!(
                "**free\nctl-opt nomain;\n{declaration}\ndcl-proc Example export;\nClockField = {rhs};\nend-proc;"
            );
            let u = check_with_object_type(
                "clock.rpgle",
                &src,
                &|_: &str, _: &str| None,
                &catalog,
                &Options::default(),
                &Target {
                    ccsid: Some(284),
                    ..Target::default()
                },
                Some(ObjectType::Module),
            );
            assert!(u.incomplete.is_empty(), "{src}");
            if rejected {
                assert_eq!(found(&u), [("eval-type", 5)], "{src}");
                assert_eq!(u.findings[0].ibm_message, Some("RNF7416"));
            } else {
                assert!(u.findings.is_empty(), "{src}");
            }
        }
    }
}

#[test]
fn subst_receiver_requires_string_storage() {
    let run = |declaration: &str, target: &str, cat: &Catalog| {
        check(
            "slice.rpgle",
            &format!("**free\n{declaration}\n%subst({target}:1:2) = '12';"),
            &|_: &str, _: &str| None,
            cat,
            &Options::default(),
        )
    };
    let empty = Catalog::default();
    let u = run("dcl-s n packed(6:0);", "n", &empty);
    assert_eq!(found(&u), [("subst-operand", 3)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF0361"));
    let mut cat = Catalog::default();
    cat.add_dds("PARTS","     A          R REC\n     A            AMOUNT         6P 0\n     A            LABEL          6A").unwrap();
    let ds = "dcl-ds part extname('PARTS') qualified end-ds;";
    assert_eq!(found(&run(ds, "part.amount", &cat)), [("subst-operand", 3)]);
    for u in [
        run(ds, "part.label", &cat),
        run("dcl-s n char(6);", "n", &empty),
    ] {
        assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
    }
    let mut partial = Catalog::default();
    partial.add_json(r#"{"PARTS":{"REC":["AMOUNT"]}}"#).unwrap();
    let u = run(ds, "part.amount", &partial);
    assert!(u.findings.is_empty() && gaps(&u).contains(&"subst-operand"));
}

#[test]
fn const_parameter_checks_array_elements_and_nested_calls() {
    let run = |decl: &str, arg: &str, cat: &Catalog| {
        check(
            "args.rpgle",
            &format!(
                "**free\ndcl-pr conv packed(31:0);\nx varchar(50) const;\nm int(10) const;\na packed(31:0) const;\nend-pr;\n{decl}\ndcl-s total packed(7:0);\ntotal = conv({arg}:%len(total):%div(total:1));"
            ),
            &|_: &str, _: &str| None,
            cat,
            &Options::default(),
        )
    };
    let empty = Catalog::default();
    let decl = "dcl-s code packed(6:0) dim(2);";
    let u = run(decl, "code(1)", &empty);
    assert_eq!(found(&u), [("argument-type", 9)]);
    assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 3);
    let mut cat = Catalog::default();
    cat.add_dds("PARTS","     A          R REC\n     A            AMOUNT         6P 0\n     A            LABEL          6A").unwrap();
    let ds = "dcl-ds part extname('PARTS') qualified end-ds;";
    assert_eq!(found(&run(ds, "part.amount", &cat)), [("argument-type", 9)]);
    let derived = format!("{ds}\ndcl-s code like(part.amount) dim(2);");
    assert_eq!(
        found(&run(&derived, "code(1)", &cat)),
        [("argument-type", 10)]
    );
    for u in [
        run(decl, "%char(code(1))", &empty),
        run("dcl-s code char(6) dim(2);", "code(1)", &empty),
        run(ds, "part.label", &cat),
    ] {
        assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
    }
    let mut partial = Catalog::default();
    partial.add_json(r#"{"PARTS":{"REC":["AMOUNT"]}}"#).unwrap();
    let u = run(ds, "part.amount", &partial);
    assert!(u.findings.is_empty() && gaps(&u).contains(&"argument-type"));
}

#[test]
fn div_checks_scale_independently_of_const_parameter() {
    let mut cat = Catalog::default();
    cat.add_dds("PARTS","     A          R REC\n     A            COST           7P 2\n     A            QTY            6S 0").unwrap();
    let src = "**free\ndcl-ds row extname('PARTS') qualified end-ds;\ndcl-s total int(10);\ndcl-s ratio packed(8:2);\ntotal = %div(row.qty:1);\ntotal = %div(row.cost:1);\ntotal = %div(1:ratio);";
    let u = check(
        "div.rpgle",
        src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert_eq!(found(&u), [("div-operand", 6), ("div-operand", 7)]);
    assert!(u.incomplete.is_empty());
    let u = unit(src);
    assert!(gaps(&u).contains(&"div-operand"));
    assert_eq!(found(&u), [("div-operand", 7)]);
}

#[test]
fn native_subst_and_div_in_unreachable_branch_follow_declared_types() {
    let run = |decl: &str, cat: &Catalog| {
        check(
            "probe.rpgle",
            &format!(
                "**free\ndcl-s txt char(4);\n{decl}\n%subst(a:1:4) = txt;\nif 1=0;\nb = %div(b:1);\nendif;"
            ),
            &|_: &str, _: &str| None,
            cat,
            &Options::default(),
        )
    };
    for (ty, code) in [("packed", "P"), ("zoned", "S")] {
        let local = run(
            &format!("dcl-s a packed(4:0);\ndcl-s b {ty}(7:2);"),
            &Catalog::default(),
        );
        let mut cat = Catalog::default();
        cat.add_dds("VALUES1",&format!("     A          R REC\n     A            A              4P 0\n     A            B              7{code} 2")).unwrap();
        let external = run("dcl-ds data extname('VALUES1') end-ds;", &cat);
        for (u, line) in [(local, 5), (external, 4)] {
            assert!(u.incomplete.is_empty());
            assert_eq!(
                found(&u),
                [("subst-operand", line), ("div-operand", line + 2)]
            );
            assert_eq!(u.findings[0].ibm_message, Some("RNF0361"));
            assert_eq!(u.findings[1].ibm_message, Some("RNF0551"));
        }
    }
    let mut cat = Catalog::default();
    cat.add_dds("VALUES1","     A          R REC\n     A            A              4A\n     A            B              7S 0").unwrap();
    let valid = run("dcl-ds data extname('VALUES1') end-ds;", &cat);
    assert!(valid.findings.is_empty() && valid.incomplete.is_empty());
    let u = unit(
        "**free\ndcl-pr conv packed(31:0);\nx varchar(50) const;\nm int(10) const;\na packed(31:0) const;\nend-pr;\ndcl-s code char(6) dim(2);\ndcl-s total packed(7:2);\nif 1=1;\nreturn;\nelse;\ntotal = conv(code(1):%len(total):%div(total:1));\nendif;",
    );
    assert_eq!(found(&u), [("div-operand", 12)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF0551"));
}

#[test]
fn based_like_missing_base_and_if_are_one_root_and_two_consequences() {
    use rpgiv_rs::check::Occurrence::{Derived, Primary};
    let src = "**free\nctl-opt nomain;\ndcl-s p pointer;\ndcl-s aliasX like(campoX) based(p);\ndcl-proc revisar export;\nif aliasX = 'L';\nreturn;\nendif;\nend-proc;";
    let catalog = r#"{"PARTS":{"REC":["CAMPOX"]}}"#;
    for cat in ["{}", catalog] {
        let u = unit_with(src, &[], cat, &Options::default());
        assert_eq!(
            found(&u),
            [
                ("undefined-reference", 4),
                ("based-like", 4),
                ("based-like-if", 6)
            ]
        );
        assert_eq!(
            u.findings
                .iter()
                .map(|f| (f.ibm_message, f.occurrence))
                .collect::<Vec<_>>(),
            [
                (Some("RNF7030"), Primary),
                (Some("RNF7030"), Derived),
                (Some("RNF7503"), Derived)
            ]
        );
        assert_eq!(u.findings[0].at.column, 19);
        assert_eq!(u.findings[1].at.column, 7);
        assert_eq!(u.findings[1].declared_at.as_ref(), Some(&u.findings[0].at));
        assert_eq!(u.findings[2].declared_at.as_ref(), Some(&u.findings[1].at));
        assert!(u.incomplete.is_empty());
    }
    let with_ds = src.replace(
        "dcl-s p pointer;",
        "dcl-ds shape extname('PARTS') qualified template end-ds;\ndcl-s p pointer;",
    );
    let run = |text: &str| unit_with(text, &[], catalog, &Options::default());
    assert_eq!(run(&with_ds).findings.len(), 3);
    for fixed in [
        with_ds.replace("like(campoX)", "like(shape.campoX)"),
        with_ds.replace("qualified template", "template"),
    ] {
        let u = run(&fixed);
        assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
    }
    let shadow = run(&src.replace("if aliasX", "dcl-s aliasX char(1);\nif aliasX"));
    assert_eq!(
        found(&shadow),
        [("undefined-reference", 4), ("based-like", 4)]
    );
    for missing in ["/copy types", "dcl-f unknown usage(*input);"] {
        let u = run(&src.replace("dcl-s p pointer;", &format!("{missing}\ndcl-s p pointer;")));
        assert!(u.findings.is_empty() && gaps(&u).contains(&"undefined-names"));
    }
    let plain = run(&src.replace(" based(p)", ""));
    assert_eq!(found(&plain), [("undefined-reference", 4)]);
    assert_eq!(plain.findings[0].ibm_message, None);
}

#[test]
fn based_like_copy_trace_and_repeated_if_operand_count_one_cascade() {
    let tmp = Temp::new("based-copy");
    tmp.write("src/probe.rpgle","**free\nctl-opt nomain;\n/copy views\ndcl-proc probe export;\nif flag='A' or flag='B';\nreturn;\nendif;\nend-proc;");
    tmp.write(
        "src/views.rpgleinc",
        "**free\ndcl-s ptr pointer;\ndcl-s flag like(code) based(ptr);",
    );
    let report = cli(&tmp.path("src"), &[], 1);
    assert_eq!(
        report["static_check"]["occurrences"],
        json!({"primary":1,"derived":2,"repeated":0})
    );
    let issues = &report["units"][0]["findings"];
    assert_eq!(issues[2]["line"], 5);
    assert_eq!(issues[2]["declared_at"]["included_from"][0]["line"], 3);
    assert_eq!(issues[2]["declared_at"]["file"], "views.rpgleinc");
}

#[test]
fn based_like_native_qtemp_positions_and_visibility() {
    use rpgiv_rs::check::{
        ObjectType,
        Occurrence::{Derived, Primary},
        Target, check_with_object_type,
    };
    let run = |qualified: bool, look_width: Option<usize>, use_width: Option<usize>| {
        let mut cat = Catalog::default();
        for (file, width) in [("ZTLOOK", look_width), ("ZTUSE", use_width)] {
            let mut dds = format!("     A          R {file}\n     A            STATUSX        1A");
            if let Some(n) = width {
                dds.push_str(&format!("\n     A            VALUEX     {n:>5}A"));
            }
            cat.add_dds(&format!("QTEMP/{file}"), &dds).unwrap();
        }
        let extra = if qualified {
            "dcl-ds TypeData extname('QTEMP/ZTUSE') qualified template end-ds;\n"
        } else {
            ""
        };
        let operand = if qualified {
            "TypeData.VALUEX"
        } else {
            "VALUEX"
        };
        let src = format!(
            "**free
ctl-opt nomain;
dcl-ds Reference extname('QTEMP/ZTLOOK') template end-ds;
{extra}dcl-s ps pointer;
dcl-s pv pointer;
dcl-s AliasS like(STATUSX) based(ps);
dcl-s AliasV like({operand}) based(pv);
dcl-proc review export;
dcl-pi *n;
end-pi;
  if aliasS = 'J' or aliasV = 'J';
    return;
  endif;
end-proc;"
        );
        check_with_object_type(
            "views.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
            &Target {
                ccsid: Some(284),
                ..Target::default()
            },
            Some(ObjectType::Module),
        )
    };
    for qualified in [false, true] {
        let u = run(qualified, None, (!qualified).then_some(1));
        let line = if qualified { 8 } else { 7 };
        assert!(u.incomplete.is_empty());
        assert_eq!(
            u.findings
                .iter()
                .map(|f| (f.ibm_message, f.at.line, f.at.column, f.occurrence))
                .collect::<Vec<_>>(),
            [
                (Some("RNF7030"), line, 19, Primary),
                (Some("RNF7030"), line, 7, Derived),
                (Some("RNF7503"), line + 4, 22, Derived)
            ]
        );
        assert_eq!(u.findings[1].declared_at.as_ref(), Some(&u.findings[0].at));
        assert_eq!(u.findings[2].declared_at.as_ref(), Some(&u.findings[1].at));
        assert!(u.findings[2].message.contains("ALIASV"));
        for width in [1, 7] {
            let u = run(qualified, (!qualified).then_some(width), Some(width));
            assert!(u.findings.is_empty() && u.incomplete.is_empty(), "{u:?}");
        }
    }
}

#[test]
fn div_checks_each_inherited_scale_even_in_unreachable_length_branches() {
    let source = "**free
dcl-s amount zoned(5:2);
dcl-s cost packed(5:2);
dcl-s a like(amount);
dcl-s b like(cost);
dcl-s cents int(10);
dcl-s result packed(5:2);
dcl-s tag char(2);
result = %div(a:1);
result = %div(b:1);
if %len(tag) = 7;
result = %div(a:1);
result = %div(b:1);
endif;";
    let report = unit(source);
    assert_eq!(
        found(&report),
        [
            ("div-operand", 9),
            ("div-operand", 10),
            ("div-operand", 12),
            ("div-operand", 13)
        ]
    );
    assert!(
        report
            .findings
            .iter()
            .all(|f| f.ibm_message == Some("RNF0551"))
    );
    let corrected = source
        .replace(
            "result = %div(a:1);",
            "cents = a * 100;\nresult = %div(cents:1) / 100;",
        )
        .replace(
            "result = %div(b:1);",
            "cents = b * 100;\nresult = %div(cents:1) / 100;",
        );
    let clean = unit(&corrected);
    assert!(clean.findings.is_empty(), "{:?}", found(&clean));
    assert!(clean.incomplete.is_empty(), "{:?}", gaps(&clean));
}

#[test]
fn prototype_result_assignments_are_independent_of_arguments() {
    let mut c = Catalog::default();
    for (file, format) in [("INPUTA", "FIRST"), ("INPUTB", "SECOND")] {
        c.add_dds(
            file,
            &format!("     A          R {format}\n     A            RAW           12A"),
        )
        .unwrap();
    }
    c.add_dds("FIELDS","     A          R REC\n     A            LABEL         12A\n     A            COUNT          8P 0").unwrap();
    let source = "**free
dcl-f inputA usage(*input);
dcl-ds row extname('FIELDS') inz;
end-ds;
dcl-pr convert packed(63:0);
  text varchar(32767) const;
  width int(10) const;
  prior packed(63:0) const;
end-pr;
dcl-s total packed(8:0);
dcl-s local char(12);

one();
two();
three();
*inlr=*on;
return;

dcl-proc one;
  label = convert(raw:8:0);
end-proc;

dcl-proc two;
  local = convert('123':8:0);
end-proc;

dcl-proc three;
  count = convert(raw:8:0);
  total = convert(raw:8:0);
end-proc;";
    let scan = |text: &str| {
        check(
            "probe.rpgle",
            text,
            &|_: &str, _: &str| None,
            &c,
            &Options::default(),
        )
    };
    for s in [
        source.to_owned(),
        source.replace("dcl-ds row", "dcl-f inputB usage(*input);\ndcl-ds row"),
        source.replace("convert(raw", "convert(unresolved"),
    ] {
        let u = scan(&s);
        let offset = usize::from(s.contains("inputB"));
        assert_eq!(
            found(&u),
            [("eval-type", 20 + offset), ("eval-type", 24 + offset)]
        );
        assert!(
            u.findings
                .iter()
                .all(|f| f.ibm_message == Some("RNF7416") && f.at.column == 11)
        );
        assert_eq!(
            gaps(&u).contains(&"argument-type"),
            s.contains("unresolved"),
            "{:?}",
            u.incomplete
        );
    }
}
#[test]
fn prototype_result_checks_require_a_complete_unambiguous_call() {
    let u = unit(
        "**free
dcl-s text char(8);
dcl-s n packed(5);
dcl-pr render like(text) end-pr;
dcl-pr nextValue int(10) end-pr;
dcl-pr wrap varchar(30);
 arg int(10) const;
end-pr;
eval n=render();
n=wrap(nextValue());
text=nextValue();
text=render();
n=nextValue();
text=%char(nextValue());
n=render()+1;
n=unknown();
dcl-proc shadow;
dcl-s render packed(5) dim(2);
n=render(1);
end-proc;",
    );
    assert_eq!(
        found(&u),
        [("eval-type", 9), ("eval-type", 10), ("eval-type", 11)]
    );
}

#[cfg(unix)]
#[test]
fn catalog_reports_skipped_dds_links_without_reading_them() {
    let tmp = Temp::new("catalog-symlink");
    tmp.write("src/demo.rpgle", "**free\ndcl-f parts usage(*input);");
    let target = tmp.write(
        "parts.dds",
        "     A          R RPARTS\n     A            ITEM           8A",
    );
    fs::create_dir(tmp.path("dds")).unwrap();
    std::os::unix::fs::symlink(target, tmp.path("dds/parts.dds")).unwrap();
    let run = Command::new(EXE)
        .args([
            "check",
            &tmp.path("src"),
            "--catalog",
            &tmp.path("dds"),
            "--json",
        ])
        .output()
        .unwrap();
    let msg = String::from_utf8(run.stderr).unwrap();
    assert!(msg.contains("symbolic link") && msg.contains("parts.dds"));
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(
        report["units"][0]["incomplete"][0]["check"],
        "external-description"
    );
}

#[test]
fn local_file_can_reuse_prefixed_global_file_and_format() {
    let mut catalog = Catalog::default();
    catalog
        .add_dds(
            "FILEX",
            "     A          R RECX\n     A            FIELDX        12A",
        )
        .unwrap();
    let scan = |source: &str| {
        check(
            "sample.rpgle",
            source,
            &|_, _| None,
            &catalog,
            &Options::default(),
        )
    };
    let source = "**free
dcl-f FILEX usage(*input) usropn prefix('X70_');
dcl-s FIELDX like(X70_FIELDX) template;
dcl-proc P;
  dcl-pi *n;
  end-pi;
  dcl-f FILEX usage(*input);
end-proc;";

    // A local declaration neither introduces implicit input fields nor opens the global file.
    let u = scan(source);
    assert_eq!(found(&u), [("usropn-without-open", 2)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF7062"));
    assert!(u.incomplete.is_empty());

    let opened = source.replace("dcl-proc P;", "open FILEX;\nclose FILEX;\ndcl-proc P;");
    let u = scan(&opened);
    assert!(u.findings.is_empty() && u.warnings.is_empty() && u.incomplete.is_empty());

    // An unprefixed global file really does clash with the template.
    let conflict = source
        .replace(" usropn prefix('X70_')", "")
        .replace("like(X70_FIELDX)", "char(12)");
    let u = scan(&conflict);
    assert_eq!(found(&u), [("file-field-is-template", 2)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF0655"));
}

#[test]
fn catalog_v2_repeated_fixed_define_distinguishes_bases() {
    for (base, certainty, code) in [
        ("field", Certainty::Conditional, None),
        ("other", Certainty::Definite, Some("RNF3316")),
    ] {
        let report = unit(&format!(
            "     D field           S              9P 0\n     D other           S              3P 0\n     C     *LIKE         DEFINE    FIELD         KEYVAL\n     C     *LIKE         DEFINE    {base:<14}keyval\n     C                   EVAL      keyval = 1"
        ));
        assert_eq!(found(&report), [("duplicate-declaration", 4)]);
        let f = &report.findings[0];
        assert_eq!(f.certainty, certainty);
        assert_eq!(f.ibm_message, code);
        assert_eq!(f.declared_at.as_ref().unwrap().line, 3);
    }
}

#[test]
fn catalog_v2_fixed_char_reference_requires_minimum_storage() {
    for (width, mode, short) in [
        (5, "", true),
        (10, "", false),
        (11, "", false),
        (5, "const", false),
        (5, "value", false),
        (5, "options(*varsize)", false),
        (5, "options(*nopass)", true),
    ] {
        let body = format!(
            "dcl-pr send extproc('SEND');\n id int(10) value;\n data char(10) {mode};\nend-pr;\ndcl-s buf char({width});\nsend(1:buf);"
        );
        let u = free(
            &body,
            if short {
                &[("short-reference-argument", 7)]
            } else {
                &[]
            },
        );
        if short {
            assert_eq!(u.findings[0].certainty, Certainty::Definite);
            assert_eq!(u.findings[0].declared_at.as_ref().unwrap().line, 4);
        }
    }
    free(
        "dcl-pr other extpgm('OTHER');\n data char(10);\nend-pr;\ndcl-s buf char(5);\nother(buf);",
        &[("short-reference-argument", 6)],
    );
}

#[test]
fn forwarded_file_parameter_shadows_global_file() {
    let src = "**free
dcl-f stock keyed;
dcl-f parent extdesc('STOCK') keyed template qualified;
dcl-f other extdesc('STOCK') keyed template qualified;
dcl-pr consume;
 file likefile(parent);
end-pr;
dcl-proc relay;
dcl-pi *n;
 stock likefile(parent);
end-pi;
consume(stock);
end-proc;";
    let run = |s: &str| unit_with(s, &[], r#"{"STOCK":{"ITEM":["ID"]}}"#, &Options::default());
    assert_eq!(found(&run(src)), []);
    assert_eq!(
        found(&run(
            &src.replace("stock likefile(parent)", "stock likefile(other)")
        )),
        [("file-parameter-parent", 12)]
    );
}

#[test]
fn explicit_unqualified_members_collide_across_copies_and_templates() {
    let ds = "dcl-ds first;\n label char(3);\nend-ds;";
    for (source, copies) in [
        (format!("**free\n{ds}"), vec![]),
        (
            "**free\n/copy defs".into(),
            vec![("defs", "**free\ndcl-ds first;\n label char(3);\nend-ds;")],
        ),
    ] {
        let u = unit_with(
            &format!("{source}\ndcl-s label char(3) template;"),
            &copies,
            "{}",
            &Options::default(),
        );
        assert_eq!(
            u.findings.iter().map(|f| f.ibm_message).collect::<Vec<_>>(),
            [Some("RNF3316")]
        );
    }
    let body = "dcl-ds a template;\n label char(3);\nend-ds;\ndcl-ds b template;\n label char(3);\nend-ds;";
    let u = free(body, &[("duplicate-declaration", 6)]);
    assert_eq!(u.findings[0].ibm_message, Some("RNF3315"));
    free(&body.replace("b template", "b qualified template"), &[]);
}

#[test]
fn global_input_prefix_limit_applies_after_replacement_even_without_references() {
    let scan = |body: &str| {
        unit_with(
            &format!("**free\n{body}"),
            &[],
            r#"{"GOODS":{"ROW":["ITEMCODE9","ITEMCODE10"]}}"#,
            &Options::default(),
        )
    };
    let file = "dcl-f goods usage(*input) prefix('WARE_');";
    for header in ["", "ctl-opt nomain;\n"] {
        let u = scan(&format!("{header}{file}"));
        assert_eq!(
            found(&u),
            [("input-prefix-length", 2 + header.lines().count())]
        );
        assert_eq!(u.findings[0].ibm_message, Some("RNF4307"));
        assert!(u.findings[0].message.contains("WARE_ITEMCODE10"));
    }
    let u = scan(&format!(
        "{file}\ndcl-s good like(ware_itemcode9);\ndcl-s ptr pointer;\ndcl-s bad like(ware_itemcode10) based(ptr);"
    ));
    assert_eq!(
        u.findings
            .iter()
            .map(|f| (f.ibm_message, f.at.line))
            .collect::<Vec<_>>(),
        [
            (Some("RNF4307"), 2),
            (Some("RNF7030"), 5),
            (Some("RNF7030"), 5)
        ]
    );
    for prefix in ["'WH1_'", "'WARE_':1", "'Ñ01_'"] {
        let u = scan(&file.replace("'WARE_'", prefix));
        assert_eq!(found(&u), [], "{prefix}");
    }
    let u = scan(&file.replace("WARE_", "LONGER_"));
    assert_eq!(
        u.findings
            .iter()
            .filter(|f| f.ibm_message == Some("RNF4307"))
            .count(),
        2
    );
}

#[test]
fn external_template_conflicts_follow_expanded_declaration_order() {
    let cat = r#"{"PARTS":{"FIRST":["OTHER"],"SECOND":["LABEL"]}}"#;
    let ext = "dcl-ds layout extname('PARTS':'SECOND') template end-ds;";
    let run = |body: &str| unit_with(&format!("**free\n{body}"), &[], cat, &Options::default());
    for (decl, code, line) in [
        ("dcl-s label char(8) template;", "RNF3316", 3),
        (
            "dcl-ds localRow template;\n label char(8);\nend-ds;",
            "RNF3315",
            4,
        ),
    ] {
        for (body, id, at) in [
            (format!("{ext}\n{decl}"), code, line),
            (
                format!("{decl}\n{ext}"),
                "RNF3804",
                2 + decl.lines().count(),
            ),
        ] {
            let u = run(&body);
            assert_eq!(
                u.findings
                    .iter()
                    .map(|f| (f.ibm_message, f.at.line))
                    .collect::<Vec<_>>(),
                [(Some(id), at)],
                "{body}"
            );
            assert!(u.findings[0].declared_at.is_some());
        }
        for alt in [
            ext.replace("SECOND", "FIRST"),
            ext.replace("template", "qualified template"),
            ext.replace("template", "prefix('LONG_EXTERNAL_PREFIX_') template"),
        ] {
            assert!(run(&format!("{alt}\n{decl}")).findings.is_empty());
        }
    }
}

#[test]
fn prefix_counts_all_rejected_inputs_but_allows_long_external_subfields() {
    let catalog = r#"{"STOCK":{"ITEM":["ID","COLOR","WEIGHT","BINCODE","LOCATION","WAREHOUSE","PRODUCTKEY"]}}"#;
    let run = |s: &str| unit_with(&format!("**free\n{s}"), &[], catalog, &Options::default());
    for (header, prefix, count) in [
        ("", "'INVENT_1'", 4),
        ("ctl-opt nomain;\n", "'INVENT_1'", 4),
        ("", "'INVENT_1':1", 3),
    ] {
        let u = run(&format!(
            "{header}dcl-f stock usage(*input) prefix({prefix});"
        ));
        assert_eq!(
            u.findings.iter().map(|f| f.ibm_message).collect::<Vec<_>>(),
            vec![Some("RNF4307"); count]
        );
    }
    for template in ["", "template"] {
        let prefix = "A".repeat(36);
        let u = run(&format!(
            "dcl-ds detail extname('STOCK') {template} prefix({prefix}) end-ds;\ndcl-s ref like({prefix}productkey);"
        ));
        assert!(u.findings.is_empty(), "{:?}", u.findings);
    }
}

#[test]
fn like_arrays_preserve_element_family_without_scalarizing_arrays() {
    let sample = |ty: &str, target: &str| {
        unit(&format!(
            "**free\ndcl-s src {ty} dim(4);\ndcl-s dest like(src) dim(%elem(src));\n%subst({target}:1:1) = 'a';"
        ))
    };
    assert!(sample("char(5)", "dest(1)").incomplete.is_empty());
    assert_eq!(
        found(&sample("packed(5)", "dest(1)")),
        [("subst-operand", 4)]
    );
    assert!(gaps(&sample("char(5)", "dest")).contains(&"subst-operand"));
}

#[test]
fn likeds_fields_are_resolved_in_their_declaring_scope() {
    let sample = |target: &str| {
        unit(&format!(
            "**free\ndcl-ds shape qualified template;\nlabel char(5);\namount packed(5);\nend-ds;\ndcl-ds row likeds(shape);\ndcl-ds rows likeds(row) dim(4);\n%subst({target}:1:1)='a';"
        ))
    };
    for name in ["row", "row.label", "rows(2).label"] {
        let u = sample(name);
        assert!(u.incomplete.is_empty() && u.findings.is_empty(), "{u:?}");
    }
    assert_eq!(found(&sample("rows(2).amount")), [("subst-operand", 8)]);
    for name in ["rows", "rows.label", "row(2).label", "row.nonexistent"] {
        assert!(gaps(&sample(name)).contains(&"subst-operand"), "{name}");
    }
}

#[test]
fn formatted_concat_checks_every_term() {
    let sample = |text: &str| {
        unit(&format!(
            "**free\ndcl-pr log;\nvalue varchar(50) const;\nend-pr;\ndcl-s n packed(5);\nlog({text});"
        ))
    };
    for arg in ["%editc(n:'X')", "%trim(%editw(n:'  0'))+' '+%trim('X')"] {
        let u = sample(arg);
        assert!(u.incomplete.is_empty() && u.findings.is_empty(), "{u:?}");
    }
    assert_eq!(found(&sample("%size(n)")), [("argument-type", 6)]);
    for arg in [
        "%editc(n:'X')+n",
        "%trim('x')+unknown",
        "unknown+%trim('x')",
    ] {
        assert!(gaps(&sample(arg)).contains(&"argument-type"));
    }
}

#[test]
fn shared_input_family_must_agree_with_all_sources() {
    let run = |last: &str| {
        let mut cat = Catalog::default();
        for (file, ty) in [("FIRST", "5A"), ("SECOND", last)] {
            cat.add_dds(
                file,
                &format!("     A          R R{file}\n     A            LABEL          {ty}"),
            )
            .unwrap();
        }
        check(
            "same.rpgle",
            "**free\ndcl-f first usage(*input);\ndcl-f second usage(*input);\ndcl-s label char(5);\ndcl-s alias like(label);\n%subst(alias:1:2)='xx';",
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let valid = run("5A");
    assert!(
        valid.incomplete.is_empty() && valid.findings.is_empty(),
        "{valid:?}"
    );
    assert!(gaps(&run("5P 0")).contains(&"subst-operand"));
}

#[test]
fn message_opcode_is_not_a_reference_to_either_name() {
    free(
        "dcl-s msg char(20) template;
dcl-s snd int(10) template;
dcl-s line like(msg);
monitor;
  SnD-MsG *info ('Note ' + line);
on-error;
endmon;",
        &[],
    );
}

#[test]
fn message_operands_still_check_template_uses() {
    let u = free(
        "dcl-s msg char(20) template;
snd-msg *info ('Note ' + msg);",
        &[("template-use", 3)],
    );
    assert_eq!(u.findings[0].at.column, 26);
}

#[test]
fn subtraction_inside_an_expression_is_not_an_opcode() {
    free(
        "dcl-s snd int(10);
dcl-s msg int(10) template;
dcl-s result int(10);
result = snd-msg;
result = snd - msg;",
        &[("template-use", 5), ("template-use", 6)],
    );
}
