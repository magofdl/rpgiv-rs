use rpgiv_rs::{Fixture, parse};
fn run(code: &str) -> rpgiv_rs::Report {
    parse(&format!("**free\n{code}"))
        .unwrap()
        .run(&Fixture::default())
}
#[test]
fn exact_intermediates() {
    let r = run(
        "dsply 9223372036854775807+1; dsply -9223372036854775808 - 1;
        dsply (9000000000000000000*100)/100; dsply (1/3)*3;
        dsply 1.020+0.003; dsply 5.20*0.10; dsply 10.0=10;
        dsply -0.9 < -0.08; dsply %div(9.0:2); dsply 0.0000000000000000001+1;",
    );
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "9223372036854775808",
            "-9223372036854775809",
            "9000000000000000000",
            "1",
            "1.023",
            "0.52",
            "1",
            "1",
            "4",
            "1.0000000000000000001"
        ]
    );
}
#[test]
fn check_cast_after_truncation() {
    let r = run("dcl-s a packed(3:2); a=-9.999; dsply a; a=0.009; dsply a; a=10;");
    assert_eq!(r.output(), ["-9.99", "0"]);
    assert_eq!(r.error.as_deref(), Some("decimal overflow"));
    assert_eq!(
        run("dcl-s a packed(63:42); a=9223372036854775807; dsply a;").output(),
        ["9223372036854775807"]
    );
}
#[test]
fn indicators_are_isolated() {
    let p = parse("**free\ndsply *in99; *in99=*on; dsply *in99;").unwrap();
    let f = Fixture {
        observe: vec!["*IN01".into(), "*inlr".into()],
        ..Default::default()
    };
    for _ in 0..2 {
        let r = p.run(&f);
        assert_eq!(r.output(), ["0", "1"]);
        assert_eq!(r.observed["*IN01"], "0");
        assert_eq!(r.observed["*inlr"], "0");
    }
    assert!(parse("**free\ndcl-s *in01 ind;").is_err());
}
#[test]
fn decimal_output_retains_declared_scale() {
    let f: Fixture = serde_json::from_str(r#"{"outputs":{"RESULT":["N","M"]}}"#).unwrap();
    let p = parse("**free\ndcl-s n packed(6:3) inz(-0.1);dcl-s m packed(7:0) inz(9);write result;")
        .unwrap();
    let r = p.run(&f);
    assert!(
        matches!(&r.effects[0],rpgiv_rs::Effect::Write{row,..} if row["N"]=="-0.100"&&row["M"]=="9")
    );
}

#[test]
fn div_checks_declared_scale_even_for_integral_values() {
    for ty in ["packed", "zoned"] {
        for args in ["n:1", "8:n"] {
            let r = run(&format!("dcl-s n {ty}(7:2); n=7; dsply %div({args});"));
            assert!(
                r.error.as_deref().is_some_and(|e| e.contains("RNF0551")),
                "{ty} {args} {r:?}"
            );
        }
        assert_eq!(
            run(&format!("dcl-s n {ty}(7:0); n=7; dsply %div(n:2);")).output(),
            ["3"]
        );
    }
    let mut f = Fixture::default();
    f.dds
        .push("     A          R AMOUNTS\n     A            COST           7P 2".into());
    let r = parse(
        "**free\ndcl-ds row qualified extname('AMOUNTS'); end-ds; row.cost=7; dsply %div(row.cost:1);",
    ).unwrap().run(&f);
    for src in [
        "dcl-s n packed(7:2) dim(2); dsply %div(n(1):1);",
        "dsply %div(%dec('7':7:2):1);",
    ] {
        assert!(
            run(src)
                .error
                .as_deref()
                .is_some_and(|e| e.contains("RNF0551")),
            "{src}"
        );
    }
    assert!(r.error.as_deref().is_some_and(|e| e.contains("RNF0551")));
    assert!(
        run("dcl-s n packed(4:0); %subst(n:1:4)='1234';")
            .error
            .as_deref()
            .is_some_and(|e| e.contains("RNF0361"))
    );
    assert_eq!(
        run("dcl-s n char(4); %subst(n:1:4)='1234'; dsply n;").output(),
        ["1234"]
    );
}
