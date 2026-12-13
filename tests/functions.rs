use rpgiv_rs::{Fixture, parse};
fn run(code: &str) -> rpgiv_rs::Report {
    parse(&format!("**free\n{code}"))
        .unwrap()
        .run(&Fixture::default())
}
#[test]
fn readonly_scalars() {
    let src = "dsply quote(9); return; dcl-proc quote; dcl-pi *n packed(4); price packed(3) const; end-pi; return price * 4; end-proc;";
    assert_eq!(run(src).output(), ["36"]);
    assert!(
        run(&src.replace("return price", "price=5; return price"))
            .error
            .unwrap()
            .contains("CONST")
    );
}
#[test]
fn select_first_match() {
    let src = "dcl-s i packed(2); dow i<4; select; when i=0; dsply 'first'; when i<2; dsply 'next'; when i=2; select; when *off; dsply 'no'; other; dsply 'nested'; endsl; other; dsply 'last'; endsl; i=i+1; enddo;";
    assert_eq!(run(src).output(), ["first", "next", "nested", "last"]);
    for s in [
        "select; endsl;",
        "select; when *on;",
        "when *on;",
        "select; when *on; other; when *off; endsl;",
    ] {
        assert!(parse(&format!("**free\n{s}")).is_err())
    }
}
#[test]
fn quotient() {
    assert_eq!(
        run("dsply %div(17:4); dsply %div(-17:4);").output(),
        ["4", "-4"]
    );
    assert!(run("dsply %div(1:0);").error.is_some());
}
