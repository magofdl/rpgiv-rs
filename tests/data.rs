use rpgiv_rs::*;
fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../examples/keyed.json")).unwrap()
}
fn run(code: &str, f: &Fixture) -> Report {
    parse_with_members(&format!("**free\n{code}"), &f.members)
        .unwrap()
        .run(f)
}
fn file(code: &str, f: &Fixture) -> Report {
    run(&format!("dcl-f bins keyed usage(*update); {code}"), f)
}
#[test]
fn fixed_and_free() {
    let f = fixture();
    let free = include_str!("../examples/keyed.rpgle");
    let fixed = include_str!("../examples/keyed-fixed.rpgle");
    let p = parse_with_members(free, &f.members).unwrap();
    let a = p.run(&f);
    assert_eq!(a.error, None);
    assert_eq!(a.output(), ["1", "8", "19"]);
    assert!(
        matches!(&a.effects[1],Effect::Update{file,row} if file=="BINREC"&&row["QTY"]=="8"&&row.len()==3)
    );
    assert_eq!(a, p.run(&f));
    assert_eq!(a, parse(fixed).unwrap().run(&f));
    let b = parse(&fixed.replace("ADD", "SUB")).unwrap().run(&f);
    assert_eq!(a.first_effect_difference(&b), Some(2));
    assert_eq!(p.run_with_limit(&f, 3).error.as_deref(), Some("step limit"));
}
#[test]
fn members() {
    let f = fixture();
    assert_eq!(
        parse_with_members(
            "**free\n00001 /include LAB/QRPGLESRC,ZONE // label\ndsply zone;",
            &f.members
        )
        .unwrap()
        .run(&f)
        .output(),
        ["A"]
    );
    for s in [
        "/copy OTHER/QRPGLESRC,ZONE",
        "/include 'bad",
        "/copy LAB/QRPGLESRC,ZONE extra",
    ] {
        assert!(parse_with_members(s, &f.members).is_err())
    }
}
#[test]
fn external_structures() {
    let mut f = fixture();
    let r = run(
        "dcl-ds base template extname('BINS') qualified; end-ds; dcl-ds a likeds(base); dcl-ds b likeds(base); a.qty=77; b=a; clear a; dsply a.qty; dsply b.qty;",
        &f,
    );
    assert_eq!(r.output(), ["0", "77"], "{r:?}");
    f.dds.push(f.members.remove("DDS:BINS").unwrap());
    let r = run(
        "dcl-ds a extname('BINREC') qualified; end-ds; a.qty=5; dsply a.qty;",
        &f,
    );
    assert_eq!(r.output(), ["5"]);
    assert_eq!(
        run("dcl-ds a extname('BINREC'); end-ds; qty=6; dsply qty;", &f).output(),
        ["6"]
    );
    assert!(
        run(
            "dcl-ds a extname('BINREC') template; end-ds; dsply qty;",
            &f
        )
        .error
        .is_some()
    );
    assert!(
        run("dcl-ds a extname('MISSING'); end-ds;", &f)
            .error
            .unwrap()
            .contains("missing DDS")
    );
}
#[test]
fn prefix_forward_reverse() {
    let r = file(
        "setll 'A' bins; dsply %equal; reade 'A' bins; dow not %eof; dsply num; reade 'A' bins; enddo; dsply %eof(bins); read bins; dsply area; setgt 'B' bins; dsply %found; readp bins; dsply qty; setll ('A':3) bins; dsply %equal; read bins; dsply num;",
        &fixture(),
    );
    assert_eq!(
        r.output(),
        ["1", "2", "10", "1", "B", "0", "33", "0", "10"],
        "{r:?}"
    );
}
#[test]
fn cardinality() {
    for n in 0..=3 {
        let mut f = fixture();
        f.tables.get_mut("BINS").unwrap().truncate(n);
        let r = file(
            "setll 'A' bins; read bins; dow not %eof(bins); dsply qty; read bins; enddo;",
            &f,
        );
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["7", "19", "33"][..n]);
    }
}
#[test]
fn update_guards() {
    let mut f = fixture();
    for s in [
        "chain(n) ('A':2) bins;",
        "chain ('Z':1) bins;",
        "readp bins;",
        "read bins; update binrec;",
    ] {
        let r = file(&format!("{s} update binrec;"), &f);
        assert_eq!(r.error.as_deref(), Some("no updatable record"));
    }
    let r = file(
        "chain ('A':2) bins; qty=6; update binrec %fields(qty); chain ('A':2) bins; dsply qty;",
        &f,
    );
    assert!(matches!(&r.effects[0],Effect::Update{row,..} if row.len()==1));
    assert_eq!(r.output(), ["6"]);
    assert_eq!(
        file("read bins; num=9; update binrec;", &f)
            .error
            .as_deref(),
        Some("key update unsupported")
    );
    f.deny = vec!["UPDATE:BINS".into(), "CHAIN:BINS".into()];
    let r = file(
        "chain(e) ('A':2) bins; dsply %error; read bins; update(e) binrec; dsply %error; read bins; dsply %error;",
        &f,
    );
    assert_eq!(r.output(), ["1", "1", "0"]);
    assert_eq!(r.effects.len(), 3);
    assert_eq!(
        file("read bins; update binrec;", &f).error.as_deref(),
        Some("permission denied UPDATE:BINS")
    );
}
#[test]
fn prefixed_external_fields_are_usable() {
    let r = run(
        "dcl-ds x extname('BINS') prefix(p); end-ds; parea='A'; pnum=7; dsply parea; dsply pnum;",
        &fixture(),
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["A", "7"]);
}
#[test]
fn invalid_inputs() {
    let mut f = fixture();
    assert_eq!(
        file("setll ('A':1:2) bins;", &f).error.as_deref(),
        Some("invalid key arity")
    );
    f.tables.get_mut("BINS").unwrap().reverse();
    assert_eq!(
        file("read bins;", &f).error.as_deref(),
        Some("unsorted table BINS")
    );
    let d = &f.members["DDS:BINS"];
    assert!(parse_dds(&d.replace("K NUM", "K MISSING")).is_err());
    assert!(parse_dds(&d.replace("K NUM", "K AREA")).is_err());
    for s in [
        "dcl-f bins usage(*output);",
        "dcl-f bins usropn usropn;",
        "dcl-ds x extname('BINS') prefix(p) prefix(q); end-ds;",
        "kfld x;",
        "klist y;",
        "parm x;",
        "exec sql declare c cursor for delete from bins where num=1;",
        "exec sql fetch c into qty;",
        "exec sql commit;",
    ] {
        assert!(parse(&format!("**free\n{s}")).is_err(), "{s}")
    }
}
#[test]
fn cursors() {
    let mut f = fixture();
    let code = "dcl-s a char(1); dcl-s n int(10); exec sql declare c cursor for select area,qty from bins; exec sql open c; exec sql fetch next from c into :a,:n; dow sqlcode=0; dsply a; dsply n; exec sql fetch c into :a,:n; enddo; dsply sqlcode; exec sql close c; exec sql open c; exec sql fetch c into :a,:n; dsply n; exec sql close c;";
    let r = run(code, &f);
    assert_eq!(
        r.output(),
        ["A", "7", "A", "19", "B", "33", "100", "7"],
        "{r:?}"
    );
    f.tables.get_mut("BINS").unwrap().clear();
    assert_eq!(run(code, &f).output(), ["100", "0"]);
    f.deny.push("READ:BINS".into());
    assert_eq!(
        run(code, &f).error.as_deref(),
        Some("permission denied READ:BINS")
    );
}
#[test]
fn cursor_errors() {
    let f = fixture();
    for order in ["", " order by qty"] {
        let src = format!(
            "dcl-s n int(10) inz(42);
         exec sql declare c cursor for select qty from bins{order};
         exec sql close c; dsply sqlcode; dsply sqlstt;
         exec sql fetch c into :n; dsply sqlcode; dsply sqlstate; dsply n;
         exec sql open c; exec sql open c; dsply sqlcode; dsply sqlstate;
         exec sql fetch c into :n; dsply sqlcode;
         exec sql close c; dsply sqlcode; exec sql close c; dsply sqlcode;
         exec sql open c; exec sql fetch c into :n; dsply sqlcode;"
        );
        let r = run(&src, &f);
        assert_eq!(r.error, None);
        assert_eq!(
            r.output(),
            [
                "-501", "24501", "-501", "24501", "42", "-502", "24502", "0", "0", "-501", "0"
            ]
        );
    }
    let r = run(
        "dcl-s n int(10); exec sql declare c cursor for select qty from bins; exec sql open c; exec sql fetch c into :n,:n;",
        &f,
    );
    assert_eq!(r.error.as_deref(), Some("FETCH arity"));
}
#[test]
fn fixed_sql() {
    let s = "     DN                S              5P 0
     C/EXEC SQL
     C+ declare c cursor for select qty from bins
     C/END-EXEC
     C/EXEC SQL
     C+ open c
     C/END-EXEC
     C/EXEC SQL
     C+ fetch c into :n
     C/END-EXEC
     C     n             DSPLY
     C/EXEC SQL
     C+ close c
     C/END-EXEC";
    let f = fixture();
    let r = parse(s).unwrap().run(&f);
    assert_eq!(r.output(), ["7"]);
    assert_eq!(
        r,
        run(
            "dcl-s n packed(5); exec sql declare c cursor for select qty from bins; exec sql open c; exec sql fetch c into :n; dsply n; exec sql close c;",
            &f
        )
    )
}
const EXTERNAL: &str = "dcl-pr change extpgm('ADJUST'); code char(1) const; amount packed(5); end-pr; dcl-s x char(1) inz('A'); dcl-s y packed(5) inz(3); change(x:y); dsply y;";
#[test]
fn references() {
    let f = fixture();
    let free = run(EXTERNAL, &f);
    assert_eq!(free.output(), ["42"], "{free:?}");
    assert!(matches!(&free.effects[0],Effect::Call{name,args} if name=="ADJUST"&&args==&["A","3"]));
    for op in ["CALL", "CALLB"] {
        let fixed = format!(
            "     DX                S              1A   INZ('A')\n     DY                S              5P 0 INZ(3)\n     C                   {op:10}'ADJUST'\n     C                   PARM                    X\n     C                   PARM                    Y\n     C     Y             DSPLY"
        );
        assert_eq!(parse(&fixed).unwrap().run(&f), free)
    }
}
#[test]
fn reference_errors() {
    let mut f = fixture();
    for (from, to) in [("x:y", "x"), ("x:y", "x:3"), ("y packed(5)", "y packed(4)")] {
        assert!(run(&EXTERNAL.replace(from, to), &f).error.is_some())
    }
    f.calls
        .get_mut("ADJUST")
        .unwrap()
        .insert("$1".into(), "Z".into());
    assert!(run(EXTERNAL, &f).error.unwrap().contains("CONST"));
    f.deny.push("CALL:ADJUST".into());
    let r = run(EXTERNAL, &f);
    assert!(r.effects.is_empty());
    assert_eq!(r.error.as_deref(), Some("permission denied CALL:ADJUST"));
}
#[test]
fn record_keys_and_endpoints() {
    let f = fixture();
    let r = file(
        "dcl-ds base qualified extname('BINS') template; end-ds; dcl-ds key likeds(base); key.area='A'; key.num=10; chain %kds(key:2) bins; dsply qty; setll *hival bins; readp bins; dsply qty; setll *loval bins; read bins; dsply qty; setll %kds(key:1) bins; reade %kds(key:1) bins; dsply %equal(bins);",
        &f,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["19", "33", "7", "1"]);
    assert!(file("setll %kds(qty) bins;", &f).error.is_some());
}
#[test]
fn access_permissions() {
    let mut f = fixture();
    f.deny.push("READ:BINS".into());
    assert_eq!(
        file("reade 'A' bins;", &f).error.as_deref(),
        Some("permission denied READ:BINS")
    );
    assert_eq!(file("readp(e) bins; dsply %error;", &f).output(), ["1"]);
    assert_eq!(
        file("write binrec;", &f).error.as_deref(),
        Some("file not declared for output")
    );
    assert_eq!(
        run("dcl-f bins keyed; chain ('A':2) bins; update binrec;", &f)
            .error
            .as_deref(),
        Some("no updatable record")
    );
}
#[test]
fn duplicate_keys_and_independent_file_positions() {
    let mut f = fixture();
    let rows = f.tables.get_mut("BINS").unwrap();
    let mut duplicate = rows[0].clone();
    duplicate.insert("QTY".into(), "81".into());
    rows.insert(1, duplicate);
    f.dds.push(
        "     A          R TONES\n     A            COLOR          4A\n     A          K COLOR"
            .into(),
    );
    f.tables.insert(
        "TONES".into(),
        vec![[("COLOR".into(), "BLUE".into())].into()],
    );
    let r = file(
        "dcl-f tones keyed; setll ('A':2) bins; reade ('A':2) bins; dsply qty; chain 'BLUE' tones; dsply color; reade ('A':2) bins; dsply qty; reade ('A':2) bins; dsply %eof(bins); dsply %eof(tones); setgt ('A':2) bins; read bins; dsply qty;",
        &f,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7", "BLUE", "81", "1", "0", "19"]);
}
#[test]
fn sql_denial_and_conversion() {
    let mut f = fixture();
    let code = "dcl-s n packed(1); exec sql declare c cursor for select qty from bins; exec sql open c; exec sql fetch c into :n; dsply n; exec sql fetch c into :n; dsply n; dsply sqlcode; dsply sqlstt;";
    let r = run(code, &f);
    assert_eq!(r.output(), ["7", "7", "-304", "22003"]);
    assert_eq!(r.error, None);
    assert_eq!(r.diagnostics["SQL0304"], 1);
    f.deny.push("FETCH:C".into());
    let r = run(code, &f);
    assert!(r.effects.is_empty());
    assert_eq!(r.error.as_deref(), Some("permission denied FETCH:C"));
}
#[test]
fn forwarded_parameters() {
    let mut f = fixture();
    let code = "dcl-pr adjust extpgm; code char(1) const; amount packed(5); end-pr; dcl-s x char(1) inz('A'); dcl-s y packed(5) inz(3); relay(x:y); dsply y; dcl-proc relay; dcl-pi *n; a char(1) const; b packed(5); end-pi; callp adjust(a:b); end-proc;";
    assert_eq!(run(code, &f), run(EXTERNAL, &f));
    f.calls
        .get_mut("ADJUST")
        .unwrap()
        .insert("$3".into(), "9".into());
    assert_eq!(
        run(code, &f).error.as_deref(),
        Some("invalid positional response")
    );
}
#[test]
fn cursor_example_and_cli() {
    let f = fixture();
    let r = parse(include_str!("../examples/cursor.rpgle"))
        .unwrap()
        .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["42", "42", "42", "100"]);
    let calls: Vec<_> = r
        .effects
        .iter()
        .filter_map(|e| match e {
            Effect::Call { args, .. } => Some(args[1].as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(calls, ["7", "19", "33"]);
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_rpgiv"))
        .args([
            "diff",
            "examples/keyed-fixed.rpgle",
            "examples/keyed.rpgle",
            "examples/keyed.json",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let v: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(v["equal"], true);
    assert_eq!(v["left"]["error"], serde_json::Value::Null);
}

#[test]
fn sql_tracks_record_changes_and_freezes_open_cursors() {
    let r = file(
        "dcl-s n int(10);
        chain ('A':2) bins; qty=6; update binrec %fields(qty);
        exec sql select sum(qty) into :n from bins; dsply n;
        exec sql declare c cursor for select qty from bins where num=:num;
        exec sql open c;
        chain ('A':2) bins; delete binrec;
        exec sql fetch c into :n; dsply n;
        exec sql close c;
        exec sql select count(*) into :n from bins; dsply n;
        exec sql open c; exec sql fetch c into :n; dsply sqlcod;",
        &fixture(),
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["58", "6", "2", "100"]);
}
#[test]
fn handled_file_failures_remain_observable_after_success() {
    let mut f = fixture();
    f.deny.push("CHAIN:BINS".into());
    let r = file(
        "chain(e) ('A':2) bins; read bins; unlock bins; update(e) binrec; read bins; dsply %error;",
        &f,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0"]);
    assert_eq!(
        r.diagnostic_trace,
        [
            (0, "permission denied CHAIN:BINS".into()),
            (0, "no updatable record".into())
        ]
    );
}
