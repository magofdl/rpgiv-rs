use rpgiv_rs::{Effect, Fixture, parse};
#[test]
fn fixed_dispatch_and_numeric_text() {
    let s = "      /free
       dcl-s code char(4) inz('56xy'); dcl-s prefix char(2);
      /end-free
     C                   EVAL      prefix = %subst(code:1:2)
     C                   TESTN                   prefix               37
     C                   SELECT
     C                   WHEN      *in37 = '1'
     C                   EXSR      list
     C                   OTHER
     C     'none'        DSPLY
     C                   ENDSL
     C                   RETURN
     C     list          BEGSR
     C     prefix        DSPLY
     C                   LEAVESR
     C     'bad'         DSPLY
     C                   ENDSR";
    for (code, want) in [
        ("56xy", "56"),
        ("5xxx", "none"),
        ("    ", "none"),
        ("9Axy", "9A"),
        ("0Rxy", "0R"),
        ("9Sxy", "none"),
        ("9Zxy", "none"),
        ("9 xy", "none"),
        ("A1xy", "none"),
        ("9{xy", "9{"),
        ("9}xy", "9}"),
        ("A9xy", "none"),
    ] {
        let r = parse(&s.replace("56xy", code))
            .unwrap()
            .run(&Fixture::default());
        assert_eq!(r.output(), [want], "{r:?}");
    }
}
#[test]
fn discard_and_strings() {
    let s = "**free
 dcl-s line varchar(9); line=%trim('   blue   '); line+=' fish'; dsply line;
 record(%trimr('  abc   ')); dsply %rem(-15:4); return;
 dcl-proc record; dcl-pi *n ind; x varchar(6) const; end-pi; dsply x; return *on; end-proc;";
    assert_eq!(
        parse(s).unwrap().run(&Fixture::default()).output(),
        ["blue fish", "  abc", "-3"]
    );
}
#[test]
fn keyed_reads_and_ordered_update() {
    let src = "**free\ndcl-s val packed(3); chain 3 stock; if %found(stock); update item; endif; chain 9 stock; dsply %found; dsply val;";
    let f: Fixture = serde_json::from_str(
        r#"{"indexed":{"STOCK":{"3":{"VAL":"73"}}},"outputs":{"ITEM":["VAL"]}}"#,
    )
    .unwrap();
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.output(), ["0", "73"]);
    assert_eq!(r.effects.len(), 3);
    assert!(matches!(r.effects[1], Effect::Display(_)));
}

#[test]
fn failed_lookup_and_later_success_are_distinct() {
    let src = "**free
    chain(e) 4 bins; dsply %error; dsply %found(bins);
    chain(e) 4 items; dsply %error; dsply %found; dsply %found(bins);";
    let f: Fixture =
        serde_json::from_str(r#"{"indexed":{"BINS":{},"ITEMS":{"4":{}}},"deny":["CHAIN:BINS"]}"#)
            .unwrap();
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "0", "0", "1", "0"]);
    let plain = parse(&src.replacen("chain(e)", "chain", 1))
        .unwrap()
        .run(&f);
    assert_eq!(plain.error.as_deref(), Some("permission denied CHAIN:BINS"));
    assert!(plain.effects.is_empty());
}

#[test]
fn limited_update_validates_columns_and_respects_denial() {
    let src = "**free
    dcl-s x int(10) inz(42); dcl-s y int(10);
    update item %fields(x); dsply 'done';";
    let mut f: Fixture = serde_json::from_str(r#"{"outputs":{"ITEM":["X","Y"]}}"#).unwrap();
    let p = parse(src).unwrap();
    let r = p.run(&f);
    assert!(
        matches!(&r.effects[0],Effect::Update{file,row} if file=="ITEM" && row.len()==1 && row["X"]=="42")
    );
    let bad = parse(&src.replace("fields(x)", "fields(z)"))
        .unwrap()
        .run(&f);
    assert_eq!(bad.error.as_deref(), Some("unknown update field"));
    assert!(bad.effects.is_empty());
    f.deny.push("UPDATE:ITEM".into());
    let denied = p.run(&f);
    assert_eq!(
        denied.error.as_deref(),
        Some("permission denied UPDATE:ITEM")
    );
    assert!(denied.effects.is_empty());
}

#[test]
fn fixed_lookup_indicators() {
    let src = "      /free
       dcl-s k packed(2) inz(3);
      /end-free
     C     k             CHAIN     parts                              3738
     C     *in37         DSPLY
     C     *in38         DSPLY";
    let p = parse(src).unwrap();
    let mut f: Fixture = serde_json::from_str(r#"{"indexed":{"PARTS":{"3":{}}}}"#).unwrap();
    assert_eq!(p.run(&f).output(), ["0", "0"]);
    f.indexed.get_mut("PARTS").unwrap().clear();
    assert_eq!(p.run(&f).output(), ["1", "0"]);
    f.deny.push("CHAIN:PARTS".into());
    assert_eq!(p.run(&f).output(), ["0", "1"]);
}

#[test]
fn fixed_testn_checks_the_entire_field_and_resets_the_indicator() {
    let src = "      /free
       dcl-s code char(3) inz('12A');
      /end-free
     C                   TESTN                   code                 87
     C     *in87         DSPLY
     C                   EVAL      code = '1A2'
     C                   TESTN                   code                 87
     C     *in87         DSPLY
     C                   RETURN";
    let r = parse(src).unwrap().run(&Fixture::default());
    assert_eq!(r.output(), ["1", "0"], "{r:?}");
    assert!(parse("**free\ndsply %testn('12A');").is_err());
}
