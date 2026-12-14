use rpgiv_rs::{Fixture, parse};
#[test]
fn indexed_search_and_guard() {
    let lookup = format!(
        "     C  {0:3}{1:14}{2:10}{3:39}42",
        "N42", "8", "LOOKUP", "CODES(I)"
    );
    let src = format!(
        "      /free
       dcl-s i packed(2) inz(1); dcl-s codes packed(3) dim(3);
       codes(3)=8;
       dcl-s a char(2) inz('xy'); dcl-s b char(4) inz('abcd');
      /end-free
{lookup}
     C  N42              Z-ADD     2             I
     C                   IF        *IN42
     C                             AND I = 3
     C                   MOVEL     A             B
     C                   ENDIF
     C     B             DSPLY
     C     I             DSPLY"
    );
    for (value, expected) in [(8, ["xycd", "3"]), (4, ["abcd", "2"])] {
        let p = parse(&src.replace("codes(3)=8", &format!("codes(3)={value}"))).unwrap();
        let r = p.run(&Fixture::default());
        assert_eq!(r.output(), expected, "{r:?}");
    }
}
#[test]
fn no_match_resets_index_and_indicator() {
    let lookup = format!("     C     {:14}{:10}{:39}12", "40", "LOOKUP", "NUMS(IDX)");
    let source = format!(
        "      /free
       dcl-s nums packed(4) dim(2); dcl-s idx packed(4) inz(1);
       *in12=*on;
      /end-free
{lookup}
     C     IDX           DSPLY
     C     *IN12         DSPLY"
    );
    let r = parse(&source).unwrap().run(&Fixture::default());
    assert_eq!(r.output(), ["1", "0"]);
    assert!(parse(&source.replace("12\n     C     IDX", "00\n     C     IDX")).is_err());
}
