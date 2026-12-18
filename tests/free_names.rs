use rpgiv_rs::{Fixture, parse};

#[test]
fn national_names_in_free_source() {
    let p = parse(
        "**free
 dcl-s ñdato int(10) inz(2);
 dcl-s #uno int(10) inz(3);
 dcl-s @dos int(10) inz(4);
 dcl-ds $fila qualified; aÑo#@$ int(10); end-ds;
 $fila.año#@$=ÑDATO*#uno+@dos;
 dsply $FILA.AÑO#@$;",
    )
    .unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["10"]);
}
#[test]
fn names_remain_bounded_and_literals_stay_ascii() {
    for (n, ok) in [(64, true), (65, false)] {
        let name = "ñ".repeat(n);
        assert_eq!(parse(&format!("**free\ndcl-s {name} int(10);")).is_ok(), ok);
    }
    for s in ["dcl-s á int(10);", "dcl-s 1# int(10);", "dsply 'Ñ';"] {
        assert!(parse(&format!("**free\n{s}")).is_err());
    }
}
