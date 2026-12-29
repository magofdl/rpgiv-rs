use rpgiv_rs::{Effect, Fixture, parse, parse_rpg3};
fn fixture() -> Fixture {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    f.context.insert("DTAARA:SHELF".into(), "old".into());
    f
}
fn run(src: &str) -> rpgiv_rs::Report {
    parse(&format!("**free\n{src}")).unwrap().run(&fixture())
}
#[test]
fn transactions() {
    let src = "dcl-f bins keyed usage(*update) commit; read bins; qty=16; update binrec; commit; chain ('A':2) bins; qty=31; update binrec; rolbk; chain ('A':2) bins; dsply qty;";
    let r = run(src);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["16"]);
    assert!(matches!(&r.effects[1],Effect::Commit(v) if v==&["BINS"]));
    assert!(matches!(&r.effects[3],Effect::Rollback(v) if v==&["BINS"]));
    assert!(run("commit;").error.is_some());
    let mut f = fixture();
    f.deny.push("COMMIT:BINS".into());
    assert!(
        parse(&format!("**free\n{src}"))
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("permission denied")
    );
}
#[test]
fn areas() {
    let src = "dcl-s tag char(3) dtaara('SHELF'); in *lock tag; dsply tag; tag='new'; out tag; clear tag; in tag; dsply tag;";
    let p = parse(&format!("**free\n{src}")).unwrap();
    for _ in 0..2 {
        let r = p.run(&fixture());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["old", "new"]);
        assert!(
            matches!(&r.effects[1],Effect::DataArea{name,value} if name=="SHELF"&&value=="new")
        );
    }
    assert!(run(&src.replace("*lock", "")).error.is_some());
    assert!(
        run(&src.replace("out tag", "unlock tag; out tag"))
            .error
            .is_some()
    );
}
#[test]
fn reset() {
    let r = run(
        "dcl-s x int(10) inz(3); dcl-s y like(x) inz(8); x=1; clear y; reset x; reset y; dsply x; dsply y;",
    );
    assert_eq!(r.output(), ["3", "8"]);
}
#[test]
fn legacy_state() {
    let src = "     C           *NAMVAR   DEFN SHELF     ZONE    3
     C           *LOCK     IN   ZONE
     C                     MOVEL'new'     ZONE
     C                     OUT  ZONE
     C                     RESET          ZONE
     C           ZONE      DSPLY
     C                     IN   ZONE
     C           ZONE      DSPLY";
    let r = parse_rpg3(src).unwrap().run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["   ", "new"]);
}
#[test]
fn legacy_commit() {
    let src = "     FBINS    UF  E           K        DISK
     F                                              KCOMIT
     C                     READ BINS
     C                     Z-ADD16        QTY
     C                     UPDATBINREC
     C                     COMIT
     C                     READ BINS
     C                     Z-ADD31        QTY
     C                     UPDATBINREC
     C                     ROLBK
     C                     CLOSEBINS
     C                     OPEN BINS
     C                     READ BINS
     C           QTY       DSPLY
     C                     READ BINS
     C           QTY       DSPLY";
    let r = parse_rpg3(src).unwrap().run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["16", "19"]);
}
#[test]
fn heap() {
    let r = run(
        "dcl-s p pointer; dsply p=*null; p=%alloc(4); %str(p:4)='abcdef'; dsply %str(p); p=%realloc(p:9); dsply %str(p:2); %str(p:9)='expanded'; dsply %str(p); dealloc(n) p; dsply p=*null;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "abc", "ab", "expanded", "1"]);
    for s in [
        "p=%alloc(0);",
        "p=%alloc(4294967295);",
        "dsply %str(p);",
        "%str(p:5)='abc';",
        "dealloc p; dealloc p;",
        "q=p; dealloc p; p=%alloc(4); dsply %str(q);",
        "q=p; p=%realloc(p:8); dsply %str(q);",
        "%str(p:4)='abc'; p=%realloc(p:2); dsply %str(p);",
    ] {
        let r = run(&format!(
            "dcl-s p pointer; dcl-s q pointer; p=%alloc(4); {s}"
        ));
        assert!(r.error.is_some(), "{s}");
    }
}
#[test]
fn fixed_heap() {
    let src = "      /free
 dcl-s p pointer;
      /end-free
     C                   ALLOC     4             P
     C                   EVAL      %STR(P:4)='new'
     C                   REALLOC   6             P
     C     %STR(P)       DSPLY
     C                   DEALLOC(N)              P
     C     P=*NULL       DSPLY";
    let r = parse(src).unwrap().run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["new", "1"]);
}
#[test]
fn isolated_files() {
    let mut f = fixture();
    f.members.insert(
        "DDS:OTHER".into(),
        "     A          R OTHERREC\n     A            COUNT          5P 0".into(),
    );
    f.tables
        .insert("OTHER".into(), vec![[("COUNT".into(), "2".into())].into()]);
    let src = "**free\ndcl-f bins keyed usage(*update) commit; dcl-f other usage(*update); read bins; qty=16; update binrec; read other; count=11; update otherrec; rolbk; close other; open other; read other; dsply count; chain ('A':2) bins; dsply qty;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["11", "7"]);
}
#[test]
fn status() {
    let r = run(
        "dcl-s d char(10) inz('2023-02-29'); test(de) *iso d; dsply %error; dsply %status; d='2024-02-29'; test(de) *iso d; dsply %error; dsply %status; monitor; dsply 1/0; on-error; dsply %status; endmon;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "112", "0", "0", "102"]);
}
#[test]
fn zones() {
    for (s, expected) in [
        ("AR", "100"),
        ("JA", "010"),
        ("0J", "001"),
        ("&A", "100"),
        ("-B", "010"),
    ] {
        let free = format!(
            "      /free\n dcl-s ch char(2) inz('{s}');\n      /end-free\n     C                   TESTZ                   CH                   010203\n     C     *IN01         DSPLY\n     C     *IN02         DSPLY\n     C     *IN03         DSPLY"
        );
        let old = format!(
            "     C                     MOVEL'{s}'      CH      2\n     C                     TESTZ          CH         010203\n     C           *IN01     DSPLY\n     C           *IN02     DSPLY\n     C           *IN03     DSPLY"
        );
        for p in [parse(&free), parse_rpg3(&old)] {
            let r = p.unwrap().run(&fixture());
            assert_eq!(r.error, None);
            assert_eq!(r.output().join(""), expected);
        }
    }
}
#[test]
fn edited() {
    let r = run(
        "ctl-opt decedit('0,') cursym('#'); dcl-s x packed(7:2) inz(1234.5); dsply %editc(x:'X'); dsply %editc(x:'Z'); x=-1234.5; dsply %editc(x:'J':*cursym); dsply %editc(x:'A'); dsply %editc(x:'P'); x=0; dsply %editc(x:'2'); dsply %editc(x:'1');",
    );
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "0123450",
            " 123450",
            " #1.234,50-",
            " 1.234,50CR",
            " -1234,50",
            "         ",
            "     0,00"
        ]
    );
    assert!(
        run("dcl-s x packed(4); dsply %editc(x:'5');")
            .error
            .is_some()
    );
}
#[test]
fn endpoints() {
    let r = run(
        "dcl-f bins keyed; setll *end bins; readp bins; dsply qty; setll *start bins; read bins; dsply qty;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["33", "7"]);
}
#[test]
fn like_record() {
    let r = run(
        "dcl-f bins keyed qualified; dcl-ds row likerec(bins.binrec:*input); chain ('A':2) bins row; dsply row.qty; dsply %size(row);",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7", "6"]);
    let r = run(
        "dcl-f bins keyed; dcl-ds model likerec(binrec) template; dcl-ds row likeds(model); chain ('B':1) bins row; dsply row.qty;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["33"]);
    assert!(
        run("dcl-f bins keyed; dcl-ds row likerec(absent);")
            .error
            .is_some()
    );
}
#[test]
fn timestamp() {
    let r = run(
        "dcl-s stamp timestamp(6); stamp=%timestamp('2024-02-29-23.59.59.999999'); stamp=stamp+%mseconds(1); dsply %char(stamp);",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2024-03-01-00.00.00.000000"]);
    assert!(run("dcl-s stamp timestamp; stamp='bad';").error.is_some());
}
#[test]
fn inferred_area() {
    let p = parse("**free\ndcl-s x packed(5:0) dtaara('TOTAL'); in *lock x; x+=1; out x; dsply x;")
        .unwrap();
    let g = p
        .generate(serde_json::json!({}), &Default::default())
        .unwrap();
    assert_eq!(g.fixture["context"]["DTAARA:TOTAL"], "0");
    assert_eq!(g.spy.error, None);
    assert_eq!(g.spy.output(), ["1"]);
}
use proptest::prelude::*;
proptest! {
 #![proptest_config(ProptestConfig::with_cases(64))]
 #[test]
 fn null_terminated_prefix(n in 1..64usize, s in "[a-zA-Z0-9]{0,80}"){
 let r=run(&format!("dcl-s p pointer; p=%alloc({n}); %str(p:{n})='{s}'; dsply %str(p); dealloc(n) p;"));
 prop_assert_eq!(r.error.as_ref(),None);
 prop_assert_eq!(r.output(),[&s[..s.len().min(n-1)]]);
 }
 #[test]
 fn committed_values_survive(a in 0..99999i32,b in 0..99999i32){
 let r=run(&format!("dcl-f bins keyed usage(*update) commit; read bins; qty={a}; update binrec; commit; chain ('A':2) bins; qty={b}; update binrec; rolbk; chain ('A':2) bins; dsply qty;"));
 prop_assert_eq!(r.error.as_ref(),None);prop_assert_eq!(r.output(),[a.to_string()]);
 }
}
#[test]
fn rollback_restores_removed_rows() {
    let r = run(
        "dcl-f bins keyed usage(*update) commit; chain ('A':2) bins; delete binrec; chain ('A':2) bins; dsply %found(bins); rolbk; chain ('A':2) bins; dsply %found(bins); dsply qty;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0", "1", "7"]);
}
#[test]
fn reset_local_and_global() {
    let r = run(
        "dcl-s x int(10) inz(3); x=9; worker(); dsply x; reset x; dsply x; dcl-proc worker; dcl-s x int(10) inz(7); x=1; reset x; dsply x; end-proc;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7", "9", "3"]);
}
#[test]
fn optional() {
    let src = "dcl-s x int(10) inz(7); dcl-pr examine; arg int(10) options(*omit:*nopass); end-pr; examine(); examine(*omit); examine(x); dsply x; dcl-proc examine export; dcl-pi *n; a int(10) options(*nopass:*omit); end-pi; dsply %parms(); dsply %passed(a); dsply %omitted(a); if %passed(a); a+=1; endif; end-proc;";
    let r = run(src);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["0", "0", "0", "1", "0", "1", "1", "1", "0", "8"]
    );
    let r = run(
        "dcl-s a int(10) inz(8); inspect(*omit); dcl-proc inspect; dcl-pi *n; a int(10) const options(*omit); end-pi; dsply a; end-proc;",
    );
    assert!(r.error.unwrap().contains("unavailable parameter"));
    assert!(
        run("inspect(*omit); dcl-proc inspect; dcl-pi *n; a int(10) const; end-pi; end-proc;")
            .error
            .is_some()
    );
    assert!(parse("**free\ndcl-pr bad; x char(4) options(*nopass); y char(4); end-pr;").is_err());
}
