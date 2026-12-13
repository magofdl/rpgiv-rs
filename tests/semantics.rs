use rpgiv_rs::*;
fn run(code: &str) -> Report {
    parse(&format!("**free\n{code}"))
        .unwrap()
        .run(&Fixture::default())
}
#[test]
fn price() {
    assert_eq!(
        run(include_str!("../examples/price.rpgle")
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n")
            .as_str())
        .output(),
        ["0.3"]
    )
}
#[test]
fn fields() {
    assert_eq!(
        run("dcl-s a char(3) inz('z'); dsply a; a='abcd'; dsply a;").output(),
        ["z  ", "abc"]
    )
}
#[test]
fn bounds() {
    assert!(
        run("dcl-s a packed(3:2) inz(10);")
            .error
            .unwrap()
            .contains("overflow")
    );
    assert_eq!(
        run("dcl-s a packed(3:2) inz(-1/3); dsply a;").output(),
        ["-0.33"]
    )
}
#[test]
fn mixed() {
    assert_eq!(
        parse(include_str!("../examples/mixed.rpgle"))
            .unwrap()
            .run(&Fixture::default())
            .output(),
        ["0.3"]
    )
}
#[test]
fn flow() {
    let r = run(
        "dcl-s n packed(2); dow n < 3; exsr inc; enddo; dou n<=2; n=n-1; enddo; *in01=n=2; if *in01 and not *inlr; callp show(); callp show(); else; dsply 'bad'; endif; dsply n; begsr inc; n=n+1; endsr; dcl-proc show; dcl-s n packed(1); n=n+1; dsply n; end-proc;",
    );
    assert_eq!(r.output(), ["1", "1", "2"], "{r:?}")
}
#[test]
fn rejects() {
    for s in [
        "**free\nif *on;",
        "**free\nelse;",
        "**free\nexec sql select x;",
        "     C                   MAGIC",
        "      /free",
    ] {
        assert!(parse(s).is_err(), "{s}")
    }
}
#[test]
fn limits() {
    assert!(
        parse("**free\ndow *on; enddo;")
            .unwrap()
            .run_with_limit(&Fixture::default(), 5)
            .error
            .unwrap()
            .contains("step limit")
    );
    assert!(
        run("callp p(); dcl-proc p; callp p(); end-proc;")
            .error
            .unwrap()
            .contains("depth")
    )
}
