use rpgiv_rs::*;
fn fixture() -> Fixture {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    f.members.insert("DDS:TOTALS".into(),"     A          R TOTALREC\n     A            NOTE           4A\n     A            QTY            7P 2\n     A            AREA           2A".into());
    f
}
const SOURCE: &str = "**free
copyrow();
dcl-proc copyrow;
dcl-pi *n; end-pi;
dcl-ds src extname('BINS') qualified; end-ds;
dcl-ds dest extname('TOTALS') qualified; end-ds;
src.area='Q'; src.num=22; src.qty=73;
dest.note='keep'; dest.qty=5;
eval-corr dest = src;
dsply dest.area; dsply dest.note; dsply dest.qty; dsply src.num;
end-proc;";
#[test]
fn local_different_formats() {
    let f = fixture();
    let r = parse(SOURCE).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["Q ", "keep", "73", "22"]);
    let mixed = SOURCE.replace("**free", "      /free").replace(
        "eval-corr dest = src;",
        "      /end-free\n     C                   EVAL-CORR dest = src\n      /free",
    ) + "\n      /end-free";
    assert_eq!(r, parse(&mixed).unwrap().run(&f));
}
#[test]
fn conversion_is_atomic() {
    let mut f = fixture();
    f.observe = vec!["DEST.QTY".into()];
    let src = "**free\ndcl-ds src qualified template; qty packed(5); area packed(3); end-ds; dcl-ds input likeds(src); dcl-ds dest qualified extname('TOTALS'); end-ds; input.qty=99; dest.qty=4; eval-corr dest=input;";
    let r = parse(src).unwrap().run(&f);
    assert!(r.error.unwrap().contains("DEST.AREA"));
    assert_eq!(r.observed["DEST.QTY"], "4");
    assert!(
        parse(&src.replace("dest=input", "dest.qty=input"))
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("requires a record")
    );
}
