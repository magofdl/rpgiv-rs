use rpgiv_rs::{Fixture, parse, parse_rpg3};
#[test]
fn widths() {
    for (p, w) in [
        (1, 1),
        (3, 2),
        (5, 3),
        (6, 4),
        (7, 4),
        (9, 5),
        (10, 6),
        (15, 8),
        (63, 32),
    ] {
        let r = parse(&format!(
            "**free\ndcl-s a packed({p}); dcl-s b zoned({p}); dsply %size(a); dsply %size(b);"
        ))
        .unwrap()
        .run(&Fixture::default());
        assert_eq!(r.output(), [w.to_string(), p.to_string()]);
    }
}
#[test]
fn mixed_overlay() {
    let r=parse("**free\ndcl-ds buf len(7); tag char(1) pos(1); n packed(5:2) pos(2); raw char(3) pos(2); z zoned(3) pos(5); end-ds; tag='A'; n=-12.34; z=123; dsply buf; dsply raw; dsply n;").unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["hex:4101234D313233", "hex:01234D", "-12.34"]);
}
#[test]
fn shared_image() {
    let mut f = Fixture::default();
    for (file, fmt) in [("EAST", "EASTR"), ("WEST", "WESTR")] {
        f.members.insert(format!("DDS:{file}"),format!("     A          R {fmt}\n     A            TITLE         90A\n     A            START          6P 0\n     A            FINISH         6P 0"));
        f.tables.insert(
            file.into(),
            vec![
                [
                    ("TITLE".into(), "X".into()),
                    ("START".into(), "93000".into()),
                    ("FINISH".into(), "81500".into()),
                ]
                .into(),
            ],
        );
    }
    let src = "     FEAST    IF  E                    DISK
     FWEST    IF  E                    DISK
     IIMAGE     E DSEAST
     C                     READ WEST
     C                     MOVELIMAGE     SAVED  98
     C           SAVED     IFEQ IMAGE
     C           'SAME'    DSPLY
     C                     ENDIF
     C                     ADD  1         FINISH
     C           SAVED     IFNE IMAGE
     C           'EDIT'    DSPLY
     C                     ENDIF";
    f.observe = vec!["SAVED".into(), "IMAGE".into()];
    let r = parse_rpg3(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["SAME", "EDIT"]);
    assert_eq!(
        r.observed["SAVED"],
        format!("hex:58{}0093000F0081500F", "20".repeat(89))
    );
    assert!(r.observed["IMAGE"].ends_with("0081501F"));
}

#[test]
fn moves_preserve_or_pad_the_other_end() {
    for (op, expected) in [
        ("MOVEL", "hex:123F4344"),
        ("MOVE", "hex:4142123F"),
        ("MOVEL(P)", "hex:123F2020"),
        ("MOVE(P)", "hex:2020123F"),
    ] {
        let code = format!(
            "     /free\n dcl-ds raw len(2); n packed(3) pos(1); end-ds; dcl-s dst char(4) inz('ABCD'); n=123;\n     /end-free\n     C                   {op:10}{:14}DST\n     C     DST           DSPLY",
            "RAW"
        );
        let r = parse(&code).unwrap().run(&Fixture::default());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [expected]);
    }
}

#[test]
fn subfile_reloads_the_bytes_not_the_hex_report() {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/edit-panel.json")).unwrap();
    let ws = f.workstations.get_mut("PANEL").unwrap();
    ws.formats
        .get_mut("ROWS")
        .unwrap()
        .fields
        .push("SAVED".into());
    let code = "**free
 dcl-f bins keyed;
 dcl-f panel workstn sfile(rows:rrn);
 dcl-s rrn packed(4);
 dcl-ds raw len(4); n packed(6) pos(1); end-ds;
 dcl-s saved char(4);
 n=81500; saved=raw;
 for rrn=1 to 3; read bins; write rows; endfor;
 clear saved; exfmt list; readc rows; dsply saved; exfmt list;";
    let r = parse(code).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["hex:0081500F"]);
}

#[test]
fn invalid_overlay_write_is_atomic() {
    let r=parse("**free\ndcl-ds buf len(4); n packed(6) pos(1); end-ds; n=81500; monitor; buf='ABCD'; on-error; dsply n; endmon; dsply buf;").unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["81500", "hex:0081500F"]);
}

#[test]
fn zoned_text_and_packed_layouts_are_distinct() {
    let r = parse(
        "**free
 dcl-ds a qualified; n zoned(5:2); end-ds;
 dcl-ds b qualified; n packed(5:2); end-ds;
 a.n=-12.34; b.n=a.n;
 dsply a; dsply b;
 dcl-s x char(3); x=b; clear b; b=x; dsply b.n;",
    )
    .unwrap()
    .run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0123M", "hex:01234D", "-12.34"]);
}

#[test]
fn full_precision_zero_and_signed_fraction() {
    let r = parse(
        "**free
 dcl-ds a qualified; n packed(6:6); end-ds;
 dcl-s raw char(4); dsply a; a.n=-0.123456; raw=a; clear a; a=raw; dsply raw; dsply a.n;",
    )
    .unwrap()
    .run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["hex:0000000F", "hex:0123456D", "-0.123456"]);
}
