//! Independent numeric oracles for fixed, mixed and fully free programs.
use rpgiv_rs::*;

fn verify(src: &str, expected: &str) {
    let members = [("ADD55".into(), include_str!("cases/ADD55.rpgleinc").into())].into();
    let program = parse_with_members(src, &members).unwrap();
    let report = program.run(&Fixture {
        observe: vec!["TOTAL".into()],
        ..Default::default()
    });
    assert_eq!(report.error, None);
    assert_eq!(report.observed["TOTAL"], expected);
}

macro_rules! cases {
    ($($id:ident => $expected:literal),*) => {
        $(
            #[test]
            #[allow(non_snake_case)]
            fn $id() {
                verify(include_str!(concat!("cases/", stringify!($id), ".rpgle")), stringify!($expected));
            }
        )*
    };
}

cases! {
    BRANCH => 2501,
    DECIMAL => 30,
    DIGITS => 9876543210,
    F10 => 55,
    F100 => 5050,
    F2500 => 3126250,
    FACCESS => 77,
    FDS => 55,
    FIXCOPY => 55,
    FLIMIT => 2500,
    FMIX => 55,
    FMON => 55,
    FORDER => 192939,
    FSKIP => 2501,
    FSQL => 55,
    INLINE => 55,
    L10 => 55,
    L100 => 5050,
    L2500 => 3126250,
    LACCESS => 77,
    LARRAY => 55,
    LBRANCH => 2501,
    LCALL => 55,
    LCHECK => 55,
    LDATE => 55,
    LLIMIT => 2500,
    LMON => 55,
    LORDER => 192939,
    LPROC => 55,
    LSKIP => 2501,
    LSQL => 55,
    LSTRUCT => 55,
    MIX => 55,
    MOVE => 55,
    SUBR => 55,
    ZADD => 55
}
