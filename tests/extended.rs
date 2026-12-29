use rpgiv_rs::*;

fn run(body: &str) -> Report {
    parse(&format!("**free\n{body}"))
        .unwrap()
        .run(&Fixture::default())
}
#[test]
fn handlers_and_leave() {
    let result = run(
        "dcl-s n packed(2); dow n<4; n=n+1; dow *on; leave; enddo; enddo; monitor; n=1/0; on-error; dsply n; endmon;",
    );
    assert_eq!(result.output(), ["4"]);
    assert!(parse("**free\nleave;").is_err());
    assert!(parse("**free\nmonitor; endmon;").is_err());
    assert_eq!(
        run("monitor; x=2; on-error; endmon;").error.as_deref(),
        Some("unknown field X")
    );
}
#[test]
fn variants() {
    let result = run(
        "dcl-ds point qualified; x packed(3); end-ds; dcl-s nums packed(3) dim(4); point.x=3; nums(point.x)=91; dsply nums(3); dsply %check('ab':'abba'); dsply %check('a':'baxb':2); dsply %subdt(d'2024-02-29':*months);",
    );
    assert_eq!(result.output(), ["91", "0", "3", "2"]);
    assert!(run("dsply %subdt(d'2025-02-29':*days);").error.is_some());
    for i in ["0", "-1", "3", "1.5"] {
        assert!(
            run(&format!("dcl-s a char(4) dim(2); a({i})='x';"))
                .error
                .is_some()
        )
    }
}
#[test]
fn local_values_and_limits() {
    let src = "dcl-s n packed(3) inz(7); dsply plus(n:3); dsply n; return; dcl-proc plus; dcl-pi *n packed(3); n packed(3) value; m packed(2) value; end-pi; n=n+m; return n; end-proc;";
    assert_eq!(run(src).output(), ["10", "7"]);
    assert!(run(&src.replace("n:3", "n")).error.is_some());
    assert!(
        run(&src.replace("return n;", "return plus(n:m);"))
            .error
            .is_some()
    );
    assert!(
        run(&src.replace("return n;", "dow *on; enddo;"))
            .error
            .is_some()
    );
    let ptr = include_str!("cases/LCALL.rpgle").replace("55", "88");
    let p = parse(&ptr).unwrap();
    assert_eq!(
        p.run(&Fixture {
            observe: vec!["TOTAL".into()],
            ..Default::default()
        })
        .observed["TOTAL"],
        "88"
    );
}
#[test]
fn copy_and_sql() {
    let members = [("M".into(), "exec sql values 7 + 12 into :r;".into())].into();
    let p =
        parse_with_members("**free\ndcl-s r packed(3);\n/include m\ndsply r;", &members).unwrap();
    assert_eq!(p.run(&Fixture::default()).output(), ["19"]);
    assert!(parse_with_members("/copy m", &[("M".into(), "/copy m".into())].into()).is_err());
    assert!(parse_with_members("/copy missing", &members).is_err());
    assert!(parse("     C/EXEC SQL").is_err());
}
#[test]
fn dds_roundtrip() {
    let dds = "     A          R STOCK\n     A            LABEL          4A\n     A            QTY            5P 2";
    let mut f = Fixture {
        dds: vec![dds.into()],
        observe: vec!["QTY".into()],
        ..Default::default()
    };
    f.tables.insert(
        "ITEMS".into(),
        vec![[("QTY".into(), "2.05".into()), ("LABEL".into(), "A".into())].into()],
    );
    f.outputs
        .insert("STOCK".into(), vec!["LABEL".into(), "QTY".into()]);
    let p = parse("**free\nread items; write stock;").unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.observed["QTY"], "2.05");
    assert!(
        matches!(&r.effects[0], Effect::Write{row,..} if row["LABEL"]=="A   " && row["QTY"]=="2.05")
    );
    assert!(parse_dds(&dds.replace("5P", "5X")).is_err());
    assert!(parse_dds(&dds.replace("LABEL", "QTY  ")).is_err());
}
#[test]
fn observe_effectless_mutation() {
    let f = Fixture {
        observe: vec!["TOTAL".into()],
        ..Default::default()
    };
    let src = include_str!("cases/F10.rpgle");
    let a = parse(src).unwrap().run(&f);
    let b = parse(&src.replace("< 10", "< 9")).unwrap().run(&f);
    assert_ne!(a, b);
    assert_eq!(a.observed["TOTAL"], "55");
    assert_eq!(b.observed["TOTAL"], "45");
}

#[test]
fn module_entry() {
    let src = "**free\n// café\nctl-opt main(start) option(*srcstmt:*nodebugio); dcl-s n packed(2) inz(19); dcl-proc other; dsply 1; end-proc; dcl-proc start export; dsply n; end-proc;";
    assert_eq!(
        parse(src).unwrap().run(&Fixture::default()).output(),
        ["19"]
    );
    let module = parse(&src.replace("main(start)", "nomain")).unwrap();
    assert!(module.run(&Fixture::default()).error.is_some());
    assert_eq!(
        module
            .run(&Fixture {
                entry: Some("other".into()),
                ..Default::default()
            })
            .output(),
        ["1"]
    );
}
#[test]
fn header_and_comments() {
    let src = format!(
        "     H DEBUG(*YES)\n      * descripción\n{}",
        include_str!("cases/F10.rpgle")
    );
    let f = Fixture {
        observe: vec!["TOTAL".into()],
        ..Default::default()
    };
    assert_eq!(parse(&src).unwrap().run(&f).observed["TOTAL"], "55");
}
#[test]
fn cli_compares_final_fields() {
    use std::process::Command;
    for (name, status) in [("L10", 0), ("L100", 1), ("FIXCOPY", 0)] {
        let output = Command::new(env!("CARGO_BIN_EXE_rpgiv"))
            .args([
                "diff",
                "tests/cases/F10.rpgle",
                &format!("tests/cases/{name}.rpgle"),
                "examples/observe.json",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status));
        let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(data["left"]["observed"]["TOTAL"], "55");
        assert_eq!(data["equal"], status == 0);
    }
}

#[test]
fn monitored_numeric_iso_years() {
    let body = "dcl-s f packed(8:0) inz(0); dcl-s edad int(10) inz(-1);
monitor;
edad=%diff(%date(f:*iso):%date(20000101:*iso):*years);
on-error;
edad=0;
endmon;
dsply edad;
*inlr=*on;";
    let r = run(body);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0"]);
    assert_eq!(
        serde_json::to_value(r).unwrap()["diagnostics"]["RNX0112"],
        1
    );
    assert_eq!(
        run(&body.replace("inz(0)", "inz(20240229)")).output(),
        ["24"]
    );
    for (a, b, y) in [
        (20240228, 20000301, "23"),
        (20000301, 20240228, "-23"),
        (20240301, 20000301, "24"),
        (20240101, 20240101, "0"),
    ] {
        assert_eq!(
            run(&format!(
                "dsply %diff(%date({a}:*iso):%date({b}:*iso):*years);"
            ))
            .output(),
            [y]
        );
    }
    for bad in [
        "0",
        "19000229",
        "20241301",
        "20241131",
        "-20240101",
        "20240101.5",
        "120240101",
    ] {
        let r = run(&format!("dsply %date({bad}:*iso);"));
        assert!(r.error.as_deref().unwrap().contains("RNX0112"), "{bad}");
    }
    assert!(parse("**free\ndsply %diff(%date():%date():*hours);").is_err());
}

#[test]
fn synthetic_character_defaults_and_truncation() {
    let r = run("dcl-s code char(12); dcl-s src char(11) inz('ABCDEFGHIJK');
dcl-s dest char(10); dcl-s n zoned(8:0); dcl-s pair char(2) inz(*zero);
code=*zeros; dsply code; dest=src; dsply dest; dsply n;
dsply pair; n=*zeros; dsply n + *zero;");
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["000000000000", "ABCDEFGHIJ", "0", "00", "0"]);
}

#[test]
fn short_substring_raises_a_monitorable_error() {
    let r = run("dcl-s code char(3) inz('old');
monitor; code=%subst(%trim('abc '):1:15); dsply 'unexpected';
on-error; dsply code; endmon; dsply %subst('abc':1:3);");
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["old", "abc"]);
    assert_eq!(r.diagnostics["RNX0100"], 1);
    assert!(
        run("dsply %subst('abc':1:15);")
            .error
            .unwrap()
            .contains("RNX0100")
    );
}
