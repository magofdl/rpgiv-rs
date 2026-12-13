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
        .output,
        ["0.3"]
    )
}
#[test]
fn fields() {
    assert_eq!(
        run("dcl-s a char(3) inz('z'); dsply a; a='abcd'; dsply a;").output,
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
        run("dcl-s a packed(3:2) inz(-1/3); dsply a;").output,
        ["-0.33"]
    )
}
