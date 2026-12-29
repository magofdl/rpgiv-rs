use rpgiv_rs::*;

fn run(body: &str) -> Report {
    let program = parse(&format!(
        "**free\ndcl-s cal date(*iso); dcl-s clock time(*hms); dcl-s stamp timestamp; {body}"
    ))
    .unwrap();
    program.run(&Fixture::default())
}
#[test]
fn invalid_leap_day_preserves_destination_and_recovery() {
    let mut src = "dcl-s raw char(10);".to_string();
    for d in [
        "0001-01-01",
        "1900-02-29",
        "2000-02-29",
        "2026-12-31",
        "9999-12-31",
    ] {
        src += &format!(
            "raw='{d}'; exec sql values date(:raw) into :cal; dsply %char(sqlcode)+' '+sqlstt+' '+%char(cal:*iso);"
        );
    }
    let r = run(&src);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "0 00000 0001-01-01",
            "-181 22007 0001-01-01",
            "0 00000 2000-02-29",
            "0 00000 2026-12-31",
            "0 00000 9999-12-31"
        ]
    );
    assert_eq!(r.diagnostics["SQL0181"], 1);
}
#[test]
fn values_row_and_midnight_carry() {
    let r=run("exec sql values (time('23:59:59'),timestamp('2026-12-31-23.59.59.999999')+1 microsecond) into :clock,:stamp;
      dsply %char(sqlcode)+' '+sqlstt+' '+%char(clock:*hms0)+' '+%char(stamp);
      exec sql values timestamp('2000-03-01-00.00.00.000000')-1 microsecond into :stamp; dsply stamp;
      exec sql values timestamp('1900-02-28-23.59.59.999998')+2 microseconds into :stamp; dsply stamp;");
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "0 00000 235959 2027-01-01-00.00.00.000000",
            "2000-02-29-23.59.59.999999",
            "1900-03-01-00.00.00.000000"
        ]
    );
}
#[test]
fn bad_second_value_is_atomic() {
    let r = run(
        "exec sql values (time('10:20:30'),date('2025-02-29')) into :clock,:cal;
    dsply sqlcode; dsply sqlstate; dsply %char(clock:*hms); dsply cal;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["-181", "22007", "00:00:00", "0001-01-01"]);
}
#[test]
fn typed_cursor_reports_invalid_date_then_recovers() {
    let f:Fixture=serde_json::from_str(r#"{"tables":{"DAYS":[{"K":"1","D":"2026-01-01"},{"K":"2","D":"2026-02-29"},{"K":"3","D":"2028-02-29"}]}}"#).unwrap();
    let r=parse("**free\ndcl-s cal date(*iso); exec sql declare c cursor for select d from days order by k;
      dcl-s n int(10); exec sql open c; for n=1 to 3; exec sql fetch c into :cal; dsply sqlcode; dsply cal; endfor; exec sql close c;").unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["0", "2026-01-01", "-181", "2026-01-01", "0", "2028-02-29"]
    );
}
