use rpgiv_rs::{Fixture, parse};
fn example(body: &str, want: &[&str]) {
    let p = parse(&format!("**free\n{body}")).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None, "{body}");
    assert_eq!(r.output(), want, "{body}");
}
#[test]
fn scalar_arithmetic() {
    example(
        "dsply %abs(-14); dsply %int(-1.9); dsply %inth(-1.5); dsply %uns(3.9); dsply %unsh(3.5); dsply %max(-5:3:2); dsply %min(4:2:-1);",
        &["14", "-1", "-2", "3", "4", "3", "-1"],
    );
    example(
        "dcl-s n packed(7:2); dsply %decpos(n); dsply %len(n); dsply %dech(-1.255:5:2);",
        &["2", "7", "-1.26"],
    );
}
#[test]
fn scalar_strings() {
    example(
        "dsply %triml('  x '); dsply %upper('abC'); dsply %lower('ABc'); dsply %len('a  '); dsply %checkr('01':'A0X1');",
        &["x ", "ABC", "abc", "3", "3"],
    );
    example(
        "dsply %scan('ab':'abab':2); dsply %scanr('ab':'abab'); dsply %scan('x':'abc'); dsply %scanrpl('aa':'b':'aaaaa'); dsply %replace('hi':'ABCDE':2:3);",
        &["3", "3", "0", "bba", "AhiE"],
    );
}
#[test]
fn invalid_operands() {
    for e in [
        "%uns(-3)",
        "%dech(99.99:2:0)",
        "%scan('x':'a':0)",
        "%upper(3)",
        "%decpos('x')",
        "%replace('X':'AB':6)",
    ] {
        let p = parse(&format!("**free\ndsply {e};")).unwrap();
        assert!(p.run(&Fixture::default()).error.is_some(), "{e}");
    }
    for e in ["%max(1)", "%len()", "%scan('x')", "%dech(1:1:2)"] {
        assert!(parse(&format!("**free\ndsply {e};")).is_err());
    }
}
fn card(a: &str, op: &str, b: &str, c: &str) -> String {
    format!("     C     {a:<14}{op:<10}{b:<14}{c}")
}
fn fixed(cards: Vec<String>, want: &[&str]) {
    let s = cards.join("\n");
    let p = parse(&s).unwrap_or_else(|e| panic!("{e}\n{s}"));
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None, "{s}");
    assert_eq!(r.output(), want, "{s}");
}
#[test]
fn comparison_families() {
    for suffix in ["EQ", "NE", "GT", "GE", "LT", "LE"] {
        for b in [1, 2, 3] {
            let yes = match suffix {
                "EQ" => 2 == b,
                "NE" => 2 != b,
                "GT" => 2 > b,
                "GE" => 2 >= b,
                "LT" => 2 < b,
                _ => 2 <= b,
            };
            for head in ["IF", "WHEN", "AND", "OR", "CAB"] {
                let mut cards = vec![];
                match head {
                    "WHEN" => cards.push(card("", "SELECT", "", "")),
                    "AND" => cards.push(card("1", "IFEQ", "1", "")),
                    "OR" => cards.push(card("1", "IFNE", "1", "")),
                    _ => (),
                }
                cards.push(card(
                    "2",
                    &format!("{head}{suffix}"),
                    &b.to_string(),
                    if head == "CAB" { "DONE" } else { "" },
                ));
                cards.push(card("'hit'", "DSPLY", "", ""));
                cards.push(if head == "CAB" {
                    card("DONE", "TAG", "", "")
                } else {
                    card("", if head == "WHEN" { "ENDSL" } else { "ENDIF" }, "", "")
                });
                fixed(
                    cards,
                    if yes != (head == "CAB") {
                        &["hit"]
                    } else {
                        &[]
                    },
                );
            }
        }
    }
}
#[test]
fn loop_families() {
    for (suffix, a, b, threshold) in [
        ("EQ", 1, 2, "1"),
        ("NE", 2, 1, "1"),
        ("GT", 2, 1, "1"),
        ("GE", 2, 1, "2"),
        ("LT", 1, 2, "2"),
        ("LE", 1, 2, "1"),
    ] {
        for op in ["DOW", "DOU"] {
            let (start, stop) = if op == "DOW" { (a, b) } else { (b, a) };
            fixed(
                vec![
                    "     DN                S              3P 0".into(),
                    card("", "Z-ADD", &start.to_string(), "N"),
                    card("N", &format!("{op}{suffix}"), threshold, ""),
                    card("'hit'", "DSPLY", "", ""),
                    card("", "Z-ADD", &stop.to_string(), "N"),
                    card("", "ENDDO", "", ""),
                ],
                &["hit"],
            );
        }
    }
}
#[test]
fn case_subroutines() {
    for (suffix, yes) in [
        ("EQ", false),
        ("NE", true),
        ("GT", true),
        ("GE", true),
        ("LT", false),
        ("LE", false),
    ] {
        fixed(
            vec![
                card("2", &format!("CAS{suffix}"), "1", "YES"),
                card("", "CAS", "", "NO"),
                card("", "ENDCS", "", ""),
                card("YES", "BEGSR", "", ""),
                card("'Y'", "DSPLY", "", ""),
                card("", "ENDSR", "", ""),
                card("NO", "BEGSR", "", ""),
                card("'N'", "DSPLY", "", ""),
                card("", "ENDSR", "", ""),
            ],
            if yes { &["Y"] } else { &["N"] },
        );
    }
}
#[test]
fn arrays_and_bytes() {
    example(
        "dcl-s x packed(3) dim(4); x(1)=2; x(2)=-1; x(3)=2; x(4)=1; dsply %maxarr(x); dsply %minarr(x); dsply %maxarr(x:2:3); dsply %xfoot(x);",
        &["1", "2", "3", "4"],
    );
    example(
        "dsply %bitand('C':'A'); dsply %bitor('A':'B'); dsply %bitxor('a':' '); dsply %bitnot(%bitnot('Q'));",
        &["A", "C", "A", "Q"],
    );
    example(
        "dsply %upper('abcd':2:2); dsply %scanr('ab':'abab':1:3); dsply %scanrpl('a':'xy':'aaa':2:1); dsply %replace('!':'abc':2:0);",
        &["aBCd", "1", "axya", "a!bc"],
    );
}
#[test]
fn fixed_fields() {
    let ind = |a, op, b, flags: &str| format!("{:<70}{flags}", card(a, op, b, ""));
    fixed(
        vec![
            "     DN                S              3P 0".into(),
            card("", "Z-SUB", "6", "N"),
            card("", "MULT", "2", "N"),
            card("", "DIV", "3", "N"),
            card("N", "DSPLY", "", ""),
            ind("", "SETON", "", "010203"),
            ind("", "SETOFF", "", "01"),
            card("*IN01", "DSPLY", "", ""),
            card("*IN02", "DSPLY", "", ""),
            ind("2", "COMP", "4", "010203"),
            card("*IN02", "DSPLY", "", ""),
            card("", "GOTO", "SKIP", ""),
            card("'bad'", "DSPLY", "", ""),
            card("SKIP", "TAG", "", ""),
            card("'ab'", "CHECK", "'abaXb'", "N"),
            card("N", "DSPLY", "", ""),
            card("'ab'", "CHECKR", "'XbaYb'", "N"),
            card("N", "DSPLY", "", ""),
            card("'ba'", "SCAN", "'aba'", "N"),
            card("N", "DSPLY", "", ""),
        ],
        &["-4", "0", "1", "1", "4", "4", "2"],
    );
    fixed(
        vec![
            "      /free".into(),
            "dcl-s arr packed(3) dim(2); dcl-s n packed(5); arr(1)=8; arr(2)=-2;".into(),
            "      /end-free".into(),
            card("", "XFOOT", "arr", "n"),
            card("n", "DSPLY", "", ""),
        ],
        &["6"],
    );
    example(
        "if *blank = *blanks or 1 = 2; dsply 'yes'; else; dsply 'bad'; endif; if 2=1; dsply 'bad'; elseif 1=1; dsply 'Y'; endif;",
        &["yes", "Y"],
    );
}
#[test]
fn legacy_branches() {
    let c =
        |a: &str, op: &str, b: &str, r: &str| format!("     C           {a:10}{op:5}{b:10}{r:6}");
    let cards = [
        format!("{}  30", c("", "Z-SUB", "1", "N")),
        c("N", "DOWLT", "0", ""),
        c("", "ADD", "1", "N"),
        c("", "END", "", ""),
        c("N", "DOUGE", "2", ""),
        c("", "ADD", "1", "N"),
        c("", "END", "", ""),
        c("", "SELEC", "", ""),
        c("N", "WHEQ", "2", ""),
        c("N", "ANDEQ", "2", ""),
        c("N", "OREQ", "9", ""),
        c("", "MULT", "3", "N"),
        c("", "SUB", "2", "N"),
        c("N", "DSPLY", "", ""),
        c("", "OTHER", "", ""),
        c("'no'", "DSPLY", "", ""),
        c("", "END", "", ""),
        c("", "CLEAR", "", "N"),
        c("N", "DSPLY", "", ""),
        c("'ab'", "CHECK", "'abX'", "N"),
        c("N", "DSPLY", "", ""),
        c("'ab'", "CHEKR", "'aXb'", "N"),
        c("N", "DSPLY", "", ""),
        c("'a'", "SCAN", "'abc'", "N"),
        c("N", "DSPLY", "", ""),
    ];
    let p = rpgiv_rs::parse_rpg3(&cards.join("\n")).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["4", "0", "3", "2", "1"]);
}
#[test]
fn bad_cards() {
    for s in [
        card("2", "ANDNE", "3", ""),
        card("", "ENDCS", "", ""),
        card("1", "CASEQ", "1", "BAD"),
        card("1", "CABNE", "3", "MISSING"),
        card("1", "IFNE", "3", "BAD"),
        card("", "SETON", "", ""),
    ] {
        assert!(parse(&s).is_err(), "{s}");
    }
}
proptest::proptest! {
 #[test]
 fn numeric_properties(n in -99999i32..=99999) {
 let s=format!("dsply %abs({n}); dsply %inth({n}/10); dsply %int({n}/10);");
 example(&s,&[&n.abs().to_string(),&((n+5*n.signum())/10).to_string(),&(n/10).to_string()]);
 }
}
#[test]
fn compiler_branches() {
    let members = [("MODE".into(), "/define inner\n/eof\ninvalid;".into())].into();
    let src = "**free\n/title Demo\n/space 2\n/eject\n/define mode\n/if not defined(mode)\n/copy absent\n/elseif defined(*ilerpg)\n/include MODE\n/if defined(inner)\ndsply 'copy';\n/endif\n/else\ninvalid;\n/endif\n/undefine mode\n/if defined(mode)\ninvalid;\n/else\ndsply 'end';\n/endif";
    let r = rpgiv_rs::parse_with_members(src, &members)
        .unwrap()
        .run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["copy", "end"]);
    example("/if defined(TEST)\ninvalid;\n/endif\ndsply 'ok';", &["ok"]);
    for s in [
        "/if defined(x)",
        "/else",
        "/if defined(y)\n/else\n/elseif defined(x)\n/endif",
        "/if defined(*unknown)\n/endif",
    ] {
        assert!(parse(&format!("**free\n{s}")).is_err())
    }
}
#[test]
fn reverse_groups() {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    let free = "**free\ndcl-f bins keyed usage(*update); setgt 'A' bins; readpe 'A' bins; dsply num; readpe 'A' bins; dsply num; readpe 'A' bins; dsply %eof(bins);";
    let p = parse(free).unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["10", "2", "1"]);
    let legacy = "     FBINS    UF  E           K        DISK
     C           'A'       SETGTBINS
     C           'A'       REDPEBINS                     90
     C           NUM       DSPLY
     C           'A'       REDPEBINS                     90
     C           NUM       DSPLY
     C           'A'       REDPEBINS                     90
     C           *IN90     DSPLY";
    let old = rpgiv_rs::parse_rpg3(legacy).unwrap().run(&f);
    assert_eq!(old.error, None);
    assert_eq!(old.output(), r.output());
    let mismatch=parse("**free\ndcl-f bins keyed; setgt 'B' bins; readpe 'A' bins; dsply %eof; readp bins; dsply area;").unwrap().run(&f);
    assert_eq!(mismatch.output(), ["1", "B"]);
    f.deny.push("READ:BINS".into());
    assert!(p.run(&f).error.unwrap().contains("permission"));
}
#[test]
fn declarations() {
    example(
        "dcl-ds box qualified; dcl-subf n int(10); end-ds; dcl-pr times int(10); dcl-parm x int(10) const; end-pr; box.n=4; dsply times(box.n); dcl-proc times export; dcl-pi *n int(10); dcl-parm x int(10) const; end-pi; return x*2; end-proc;",
        &["8"],
    );
    example(
        "dcl-s p packed(4:2); dcl-s z zoned(6:3); dcl-s i int(10); p=*loval; z=*hival; dsply p; dsply z; dsply %hival(p); dsply %loval(z); dsply %loval(i);",
        &["-99.99", "999.999", "99.99", "-999.999", "-2147483648"],
    );
    let f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    let p = parse("**free\ndcl-f bins disk keyed; dsply %open(bins);").unwrap();
    assert_eq!(p.run(&f).output(), ["1"]);
}
#[test]
fn user_date() {
    let p=parse("**free\ndsply udate; dsply *date; dsply uday; dsply *day; dsply umonth; dsply *month; dsply uyear; dsply *year;").unwrap();
    for (date, want) in [
        (
            "2024-02-29",
            ["22924", "2292024", "29", "29", "2", "2", "24", "2024"],
        ),
        (
            "1999-12-31",
            ["123199", "12311999", "31", "31", "12", "12", "99", "1999"],
        ),
    ] {
        let f = Fixture {
            date: Some(date.into()),
            ..Default::default()
        };
        assert_eq!(p.run(&f).output(), want);
    }
    for date in [None, Some("2023-02-29".into())] {
        assert!(
            p.run(&Fixture {
                date,
                ..Default::default()
            })
            .error
            .is_some()
        )
    }
}
#[test]
fn named_constants() {
    example(
        "dcl-c rate -1.25; dcl-c msg const('OK'); dcl-c yes *on; if yes; dsply msg; dsply rate*2; endif;",
        &["OK", "-2.5"],
    );
    example(
        "dcl-c k 4; dsply local(); dsply k; dcl-proc local; dcl-pi *n int(10); end-pi; dcl-c k 9; return k; end-proc;",
        &["9", "4"],
    );
    for src in [
        "k=3;",
        "clear k;",
        "change(k); dcl-proc change; dcl-pi *n; x packed(1); end-pi; x=3; end-proc;",
        "tryit(); dcl-proc tryit; k=2; end-proc;",
    ] {
        let p = parse(&format!("**free\ndcl-c k 1; {src}")).unwrap();
        let r = p.run(&Fixture::default());
        assert!(
            r.error.as_deref().is_some_and(|e| e.contains("CONST")),
            "{r:?}"
        );
    }
}
#[test]
fn transfer_cards() {
    let src=vec![
"      /free".into(),"dcl-s text char(4) inz('abcz'); dcl-s buf char(4) inz('----'); dcl-s mask char(2) inz('10'); dcl-s clock packed(6);".into(),"      /end-free".into(),
card("","MOVEA","MASK","*IN"),
card("*IN01","DSPLY","",""),
card("","MOVEA","*IN","MASK"),
card("MASK","DSPLY","",""),
card("2","SUBST","TEXT:2","BUF"),
card("BUF","DSPLY","",""),
card("'a':'X'","XLATE","TEXT","BUF"),
card("BUF","DSPLY","",""),
card("'a'","CAT(P)","'b'","BUF"),
card("BUF","DSPLY","",""),
card("","TIME","","CLOCK"),
card("CLOCK","DSPLY","",""),
].join("\n");
    let mut f = Fixture::default();
    f.context.insert("TIME".into(), "125959".into());
    let r = parse(&src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "10", "bc--", "Xbcz", "ab  ", "125959"]);
    let src = "     C                     MOVEL'abcz'    TEXT    4
     C           'a':'X'   XLATETEXT      TEXT
     C           TEXT      DSPLY";
    let r = rpgiv_rs::parse_rpg3(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["Xbcz"]);
}
#[test]
fn legacy_disk() {
    let f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    let source = "     FBINS    UF  E           K        DISK
     C           'A'       SETLLBINS
     C           'A'       READEBINS                     90
     C           NUM       DSPLY
     C                     UNLCKBINS
     C           'A'       SETGTBINS
     C                     READPBINS                     90
     C           NUM       DSPLY
     C                     DELETBINREC
     C           'A'       SETGTBINS
     C                     READPBINS                     90
     C           NUM       DSPLY";
    let r = rpgiv_rs::parse_rpg3(source).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2", "10", "2"]);
    assert!(
        matches!(&r.effects[..],[rpgiv_rs::Effect::Display(_),rpgiv_rs::Effect::Display(_),rpgiv_rs::Effect::Delete{row,..},rpgiv_rs::Effect::Display(_)] if row["NUM"]=="10")
    );
}
#[test]
fn sorted_arrays() {
    example(
        "dcl-s a int(10) dim(4) ascend; a(1)=9; a(2)=1; a(3)=5; a(4)=5; sorta a; dsply a(1); dsply a(4); dsply %lookupgt(5:a); dsply %lookupge(5:a); dsply %lookuplt(5:a); dsply %lookuple(4:a); dsply %lookupne(5:a:2); dsply %lookupgt(20:a);",
        &["1", "9", "4", "2", "1", "1", "4", "0"],
    );
    example(
        "dcl-s b int(10) dim(3) descend; b(1)=2; b(2)=1; b(3)=3; sorta b; dsply b(1); dsply %lookupge(2:b); dsply %lookuplt(3:b); dsply %maxarr(b);",
        &["3", "2", "2", "3"],
    );
    example(
        "dcl-s a char(2) dim(2); a(1)='yy'; a(2)='ab'; sorta a; dsply %concatarr(*blanks:a); dsply %concat('/':%left('Sample':3):%right('Testing':3):'!');",
        &["ab yy", "Sam/ing/!"],
    );
    for body in [
        "dcl-s a int(10) dim(2); dsply %lookupge(1:a);",
        "dcl-s a int(10) dim(2) ascend; dsply %lookupgt(1:a:2:2);",
    ] {
        assert!(
            parse(&format!("**free\n{body}"))
                .unwrap()
                .run(&Fixture::default())
                .error
                .is_some()
        );
    }
}
#[test]
fn enumerations() {
    example(
        "dcl-enum color qualified; red 'R'; blue 'B'; end-enum; dcl-enum levels; dcl-c low 1; high 9; end-enum; dsply color.red; dsply color.blue; dsply high-low;",
        &["R", "B", "8"],
    );
    for src in [
        "dcl-enum a; end-enum;",
        "dcl-enum a; x 1; y 'q'; end-enum;",
        "dcl-enum a; x 1;",
    ] {
        assert!(parse(&format!("**free\n{src}")).is_err());
    }
    let p = parse("**free\ndcl-enum a qualified; x 1; end-enum; a.x=2;").unwrap();
    assert!(p.run(&Fixture::default()).error.unwrap().contains("CONST"));
}
#[test]
fn legacy_sort() {
    let src = format!(
        "     E{:20}{:6}{:3}{:4}{:3}\n     C                     SORTA          KEYS\n     C           KEYS,1    DSPLY\n     C           KEYS,3    DSPLY\n**\nZCA",
        "", "KEYS", 3, 3, 1
    );
    let p = rpgiv_rs::parse_rpg3(&src).unwrap();
    assert_eq!(p.run(&Fixture::default()).output(), ["A", "Z"]);
}
#[test]
fn budgets() {
    let p = parse("**free\ndcl-s a int(10) dim(50); sorta a;").unwrap();
    assert_eq!(
        p.run_with_limit(&Fixture::default(), 60).error.as_deref(),
        Some("step limit")
    );
    let p = parse("**free\ndcl-s a char(65535) inz(*all'a'); dsply %scanrpl('a':a:a);").unwrap();
    assert_eq!(
        p.run(&Fixture::default()).error.as_deref(),
        Some("storage limit")
    );
    let source = format!(
        "**free\n{}{}",
        "/if defined(X)\n".repeat(65),
        "/endif\n".repeat(65)
    );
    assert!(parse(&source).unwrap_err().contains("nesting limit"));
}
#[test]
fn argument_metadata() {
    example(
        "dsply inner(3:1); dcl-proc inner; dcl-pi *n int(10); a int(10) value; b int(10) const; end-pi; dsply %parms(); dsply %parmnum(a); dsply %parmnum(b); dsply %passed(b); return a+b; end-proc;",
        &["2", "1", "2", "1", "4"],
    );
    let p=parse("**free\ndsply inner(); dcl-proc inner; dcl-pi *n int(10); end-pi; dcl-s x int(10); return %parmnum(x); end-proc;").unwrap();
    assert!(p.run(&Fixture::default()).error.is_some());
}
#[test]
fn right_adjust() {
    example(
        "dcl-s s char(4) inz('abcd'); evalr s='y'; dsply s; evalr s='12345'; dsply s;",
        &["   y", "2345"],
    );
    fixed(
        vec![
            "     DS                S              4A".into(),
            card("", "EVALR", "S='abc'", ""),
            card("S", "DSPLY", "", ""),
        ],
        &[" abc"],
    );
}
#[test]
fn feedback_disk() {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    f.members.insert(
        "DDS:FEEDBACK".into(),
        "     A          R STATUSREC\n     A            CODE           3A".into(),
    );
    f.feedback
        .insert("BINS".into(), vec![[("CODE".into(), "ACK".into())].into()]);
    let p=parse("**free\ndcl-f bins keyed infds(status); dcl-ds status qualified extname('FEEDBACK'); end-ds; read bins; dsply status.code;").unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ACK"]);
}
#[test]
fn calendar_durations() {
    example(
        "dsply d'2024-01-31'+%months(1); dsply d'2024-02-29'+%years(1); dsply d'1900-03-01'-%days(1); dsply d'2000-03-01'-%days(1);",
        &["2024-02-29", "2025-02-28", "1900-02-28", "2000-02-29"],
    );
    example(
        "dsply z'2024-01-01-00.00.00.000000'-%mseconds(1); dsply %timestamp('2024-02-29-23.00.00.000001')+%hours(2)-%minutes(1)+%seconds(3);",
        &["2023-12-31-23.59.59.999999", "2024-03-01-00.59.03.000001"],
    );
    for expr in [
        "d'0001-01-01'-%days(1)",
        "d'9999-12-31'+%years(1)",
        "%timestamp('2024-01-01-24.00.00.000000')",
        "d'2023-01-01'+%months(0.5)",
        "d'2023-01-01'+%hours(1)",
    ] {
        assert!(
            parse(&format!("**free\ndsply {expr};"))
                .unwrap()
                .run(&Fixture::default())
                .error
                .is_some(),
            "{expr}"
        )
    }
}
proptest::proptest! {
    #[test]
    fn date_roundtrip(offset in -500_000i32..=500_000) {
        let src=format!("dsply d'2000-02-29' + %days({offset}) - %days({offset});");
        example(&src,&["2000-02-29"]);
    }
    #[test]
    fn ordered_search_matches_linear_oracle(
        a in proptest::collection::vec(-20i32..=20, 1..=16),
        target in -21i32..=21
    ){
        let mut src=format!("dcl-s a int(10) dim({}) ascend;",a.len());
        for (i,n) in a.iter().enumerate(){src.push_str(&format!("a({})={n};",i+1))}
        src.push_str(&format!("sorta a; dsply %lookupge({target}:a); dsply %lookuplt({target}:a);"));
        let below=a.iter().filter(|v|**v<target).count();
        let ge=if below==a.len(){0}else{below+1};
        example(&src,&[&ge.to_string(),&below.to_string()]);
    }
}
