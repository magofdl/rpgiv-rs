use rpgiv_rs::{Fixture, Report, parse, parse_rpg3};
fn run(code: &str) -> Report {
    let f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    parse(&format!("**free\n{code}")).unwrap().run(&f)
}
#[test]
fn lifecycle() {
    let r = run(
        "dcl-f bins keyed usropn usage(*update); dsply %open(bins); open bins; read bins; qty=14; update binrec; read bins; dsply num; close bins; dsply %open(bins); open bins; read bins; dsply qty;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0", "10", "0", "14"]);
    for body in [
        "read bins;",
        "close bins;",
        "open bins; open bins;",
        "open bins; read bins; close bins; open bins; update binrec;",
    ] {
        assert!(
            run(&format!("dcl-f bins keyed usropn usage(*update); {body}"))
                .error
                .is_some()
        )
    }
    let r = run(
        "dcl-f bins keyed usropn; read(e) bins; dsply %error; open bins; read bins; dsply %error;",
    );
    assert_eq!(r.output(), ["1", "0"]);
}
#[test]
fn old_files() {
    let f = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    let src = "     FBINS    UF  E           K        DISK
     C                     READ BINS
     C                     CLOSEBINS
     C                     OPEN BINS
     C                     READ BINS
     C           NUM       DSPLY";
    let r = parse_rpg3(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2"]);
}
#[test]
fn numeric() {
    let r = run("dsply %sqrt(2.25); dsply %sqrt(0); dsply %dec(%sqrt(2):5:4);");
    assert_eq!(r.output(), ["1.5", "0", "1.4142"]);
    assert!(run("dsply %sqrt(-1);").error.is_some());
    let src = "     DN                S              4P 0
     DR                S              4P 0
     C     19            DIV       4             N
     C                   MVR                     R
     C     R             DSPLY
     C                   SQRT      81            R
     C     R             DSPLY";
    assert_eq!(
        parse(src).unwrap().run(&Fixture::default()).output(),
        ["3", "9"]
    );
    let old = "     C                     SQRT 81        N       40
     C           N         DSPLY";
    assert_eq!(
        parse_rpg3(old).unwrap().run(&Fixture::default()).output(),
        ["9"]
    );
}
#[test]
fn converted_dates() {
    let date = "d'2024-02-29'";
    for (fmt, want) in [
        ("*CYMD", "124/02/29"),
        ("*CMDY", "102/29/24"),
        ("*CDMY", "129/02/24"),
        ("*YYMD", "2024/02/29"),
        ("*MDYY", "02/29/2024"),
        ("*DMYY", "29/02/2024"),
        ("*JUL", "24/060"),
        ("*LONGJUL", "2024/060"),
    ] {
        let r = run(&format!(
            "dsply %char({date}:{fmt}); dsply %dec({date}:{fmt});"
        ));
        assert_eq!(
            r.output(),
            [
                want,
                &want.replace('/', "").parse::<u32>().unwrap().to_string()
            ]
        );
    }
    let mut f = Fixture::default();
    f.context.insert("DATFMT".into(), "*DMY".into());
    let r = parse(
        "**free\ndsply %char(d'2024-02-29':*jobrun); dsply %char(d'2024-02-29':*longjobrun);",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.output(), ["29/02/24", "29/02/2024"]);
    assert!(run("dsply %char(d'2040-01-01':*jul);").error.is_some());
}
#[test]
fn fixed_calendar() {
    let s = "     DTEXT             S             10A
     C                   EVAL      TEXT=D'2024-01-31'
     C                   ADDDUR    1:*MONTHS     TEXT
     C     TEXT          DSPLY
     C                   SUBDUR    1:*DAYS       TEXT
     C     TEXT          DSPLY";
    assert_eq!(
        parse(s).unwrap().run(&Fixture::default()).output(),
        ["2024-02-29", "2024-02-28"]
    );
}
#[test]
fn byte_cards() {
    for legacy in [false, true] {
        let mut lines = if legacy {
            vec![
                "     C                     MOVEL'@'       CH      1".to_string(),
                "     C                     MOVEL'Aq'      SRC     2".into(),
                "     C                     MOVEL'12'      DST     2".into(),
            ]
        } else {
            vec!["      /free".into(),"dcl-s ch char(1) inz('@'); dcl-s src char(2) inz('Aq'); dcl-s dst char(2) inz('12');".into(),"      /end-free".into()]
        };
        let mut card = |a: &str, op: &str, b: &str, r: &str, flags: &str| {
            lines.push(if legacy {
                format!("     C           {a:10}{op:5}{b:10}{r:6}     {flags}")
            } else {
                format!("     C     {a:14}{op:10}{b:14}{r:14}       {flags}")
            })
        };
        for (op, ind) in [
            ("", "02"),
            ("BITON", "03"),
            (if legacy { "BITOF" } else { "BITOFF" }, "01"),
        ] {
            if !op.is_empty() {
                card("", op, "'17'", "CH", "")
            }
            card("", "TESTB", "'17'", "CH", "010203");
            card(&format!("*IN{ind}"), "DSPLY", "", "", "");
        }
        for op in ["MHHZO", "MHLZO", "MLHZO", "MLLZO"] {
            card("", op, "SRC", "DST", "");
            card("DST", "DSPLY", "", "", "")
        }
        let src = lines.join("\n");
        let r = if legacy {
            parse_rpg3(&src)
        } else {
            parse(&src)
        }
        .unwrap()
        .run(&Fixture::default());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["1", "1", "1", "A2", "AB", "qB", "qr"]);
    }
}
#[test]
fn selections() {
    let r = run(
        "dcl-s i int(10); for i=0 to 5; select i; when-is 0; dsply 'zero'; when-in %range(1:2); dsply 'low'; when-in %list(2:4:3); dsply 'high'; other; dsply 'other'; endsl; endfor; dsply 'a ' in %list('b':'a'); dsply 0 in %range(1:3);",
    );
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["zero", "low", "low", "high", "high", "other", "1", "0"]
    );
    for bad in [
        "select; when-is 1; endsl;",
        "select 1; when *on; endsl;",
        "dsply 2 in %range(1);",
        "dsply 1 in %list();",
    ] {
        assert!(parse(&format!("**free\n{bad}")).is_err())
    }
}
#[test]
fn loops() {
    let code = "     DI                S              4P 0
     C     2             DO        4             I
     C                   IF        I <> 3
     C     I             DSPLY
     C                   END
     C                   ENDDO";
    for end in ["END", "ENDDO"] {
        let r = parse(&code.replace("ENDDO", end))
            .unwrap()
            .run(&Fixture::default());
        assert_eq!(r.output(), ["2", "4"]);
    }
    let old = "     C                     DO   3         I       30
     C           I         IFEQ 2
     C                     ITER
     C                     END
     C           I         DSPLY
     C                     END";
    assert_eq!(
        parse_rpg3(old).unwrap().run(&Fixture::default()).output(),
        ["1", "3"]
    );
}
#[test]
fn numeric_indicators() {
    for (value, expected) in [
        ("01", "100"),
        (" 1", "010"),
        ("  ", "001"),
        ("1J", "100"),
        ("A1", "000"),
    ] {
        let code = format!(
            "     C                     MOVEL'{value}'      CH      2
     C                     TESTN          CH         010203
     C           *IN01     DSPLY
     C           *IN02     DSPLY
     C           *IN03     DSPLY"
        );
        let r = parse_rpg3(&code).unwrap().run(&Fixture::default());
        assert_eq!(r.output().join(""), expected);
    }
}
#[test]
fn collections() {
    let r = run(
        "dcl-s x char(2); dcl-s nums int(10) dim(3); dcl-s n int(10);
 nums(1)=7; nums(2)=8; nums(3)=9;
 for-each n in %subarr(nums:2:2); dsply n; endfor;
 dsply 7 in nums; dsply 7 in %subarr(nums:2);
 for-each x in %split('a,;b;;c':',;');
 for-each n in %list(1:2:3); if n=2; iter; endif; dsply %trim(x)+%char(n); endfor; endfor;
 for-each x in %split('    '); dsply 'bad'; endfor;",
    );
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["8", "9", "1", "0", "a1", "a3", "b1", "b3", "c1", "c3"]
    );
    for bounds in ["0", "3:2", "1:65536"] {
        assert!(
            run(&format!(
                "dcl-s a int(10) dim(3); dsply 0 in %subarr(a:{bounds});"
            ))
            .error
            .is_some()
        );
    }
}
#[test]
fn context_and_bytes() {
    let r = run(
        "dcl-s s char(5); s=*allx'4142'; dsply s; dsply %charcount(s); s=*allx'FF00'; dsply %bitnot(%bitnot(s))=s;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ABABA", "5", "1"]);
    assert!(parse("**free\ndcl-s s char(1); s=*allx'F';").is_err());
    let r = run("worker(); dcl-proc worker; dsply %proc(); end-proc;");
    assert_eq!(r.output(), ["WORKER"]);
    let sources = [
        parse("**free\ndsply %shtdn;").unwrap(),
        parse(&format!(
            "     C                   SHTDN{:40}01\n     C     *IN01         DSPLY",
            ""
        ))
        .unwrap(),
        parse_rpg3(&format!(
            "     C                     SHTDN{:21}01\n     C           *IN01     DSPLY",
            ""
        ))
        .unwrap(),
    ];
    for p in sources {
        let mut f = Fixture::default();
        assert!(p.run(&f).error.is_some());
        for flag in ["0", "1"] {
            f.context.insert("SHTDN".into(), flag.into());
            let r = p.run(&f);
            assert_eq!(r.error, None);
            assert_eq!(r.output(), [flag]);
        }
    }
}
#[test]
fn bounded_collections_and_coverage() {
    let p = parse("**free\ndcl-s n int(10); for-each n in %list(1:2:3); dsply n; endfor;").unwrap();
    let f = Fixture::default();
    assert!(p.run_with_limit(&f, 2).error.unwrap().contains("limit"));
    let mut c = p.coverage();
    assert_eq!(c.run(&f).output(), ["1", "2", "3"]);
    let report = c.report();
    assert_eq!(report.covered, 2);
    assert_eq!(report.branches[0].true_hits, 3);
    assert_eq!(report.branches[0].false_hits, 1);
}
#[test]
fn exact_squares_and_ranges() {
    for n in 0..=80 {
        let r = run(&format!(
            "dsply %sqrt({}); dsply {n} in %range(10:70);",
            n * n
        ));
        assert_eq!(r.error, None);
        assert_eq!(
            r.output(),
            [n.to_string(), u8::from((10..=70).contains(&n)).to_string()]
        );
    }
}
#[test]
fn assertions() {
    let ok = run("ctl-opt assert(*excp); assert-t 1=1; assert-f *off; dsply 'ok';");
    assert_eq!(ok.output(), ["ok"]);
    let r = run("assert-f 4 in %list(3:4) %msg('unexpected'); dsply 'bad';");
    assert_eq!(
        r.error.as_deref(),
        Some("00461 assertion failed: unexpected")
    );
    assert!(r.output().is_empty());
    let r =
        run("ctl-opt assert(*warn); assert-t *off %msg('check'); dsply 'next'; assert-f(a) *on;");
    assert_eq!(r.diagnostics["00461 assertion failed: check"], 1);
    assert_eq!(r.output(), ["next"]);
    assert_eq!(r.error.as_deref(), Some("00461 assertion failed"));
    let r = run("monitor; assert-t 1=2; on-error; dsply 'caught'; endmon;");
    assert_eq!(r.output(), ["caught"]);
    for s in [
        "ctl-opt assert(*call);",
        "assert-t;",
        "assert-f *on %msg('a':'b');",
    ] {
        assert!(parse(&format!("**free\n{s}")).is_err())
    }
    assert!(parse("     C                   MVR                     R").is_err());
}
#[test]
fn documented_assertions() {
    let source = include_str!("../compatibility/README.md")
        .split("```rpgle\n")
        .find(|s| s.starts_with("**free\nctl-opt assert(*excp);"))
        .unwrap()
        .split_once("```")
        .unwrap()
        .0;
    let p = parse(source).unwrap();
    let mut c = p.coverage();
    assert_eq!(c.run(&Fixture::default()).error, None);
    assert_eq!(
        c.report()
            .branches
            .iter()
            .filter(|b| b.kind == "assert" && b.true_hits == 1)
            .count(),
        2
    );
}
