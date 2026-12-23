use rpgiv_rs::{Fixture, Report, parse};

fn run(body: &str) -> Report {
    parse(&format!("**free\n{body}"))
        .unwrap()
        .run(&Fixture::default())
}

#[test]
fn signed_byte_declarations_and_limits() {
    let r = run("dcl-s n int(3) inz(7); dsply n; *inlr=*on;");
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7"]);
    let r = run(
        "dcl-s n int(3); dcl-s other like(n); dsply %size(n); dsply %size(other); dsply n; n=*loval; dsply n; n=*hival; dsply n; monitor; n+=1; on-error; dsply n; endmon;",
    );
    assert_eq!(r.output(), ["1", "1", "0", "-128", "127", "127"], "{r:?}");
    for n in [-129, 128, 999] {
        for body in [
            format!("dcl-s n int(3) inz({n});"),
            format!("dcl-s n int(3); n={n};"),
        ] {
            assert_eq!(run(&body).error.as_deref(), Some("decimal overflow"));
        }
    }
    assert!(parse("**free\ndcl-s n int(4);").is_err());
}

#[test]
fn signed_byte_storage_round_trips_every_pattern() {
    let r = run(
        "dcl-ds rec qualified; a char(1); n int(3); b char(1); end-ds;
dcl-s buf char(3);
dcl-s i int(10);
rec.a='A'; rec.b='B'; dsply %size(rec);
for i=-128 to 127;
rec.n=i; buf=rec; clear rec; rec=buf;
if rec.n<>i or rec.a<>'A' or rec.b<>'B'; dsply 'bad'; endif;
if i=-128 or i=-1 or i=0 or i=127; dsply buf; endif;
endfor;",
    );
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["3", "hex:418042", "hex:41FF42", "hex:410042", "hex:417F42"]
    );
}

#[test]
fn signed_byte_date_monitor() {
    for (date, expected) in [(0, "0"), (20240229, "24"), (21280101, "0")] {
        let r = run(&format!(
            "dcl-s n int(3) inz(-1);
monitor;
n=%diff(%date({date}:*iso):%date(20000101:*iso):*years);
on-error;
n=0;
endmon;
dsply n;"
        ));
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [expected]);
        assert_eq!(r.diagnostics.contains_key("RNX0112"), date == 0);
    }
}

#[test]
fn signed_byte_overlay_uses_one_position() {
    let r = run(
        "dcl-ds buf len(2); n int(3) pos(1); marker char(1) pos(2); end-ds;
buf='AB'; dsply n; n=-1; dsply buf; dsply marker;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["65", "hex:FF42", "B"]);
}
