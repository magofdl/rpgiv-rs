use rpgiv_rs::*;

fn run(body: &str) -> Report {
    let f: Fixture = serde_json::from_str(
        r#"{"tables":{"TX":[
    {"K":"1","A":"0.30","B":"-0.10"},
    {"K":"2","A":"-0.30","B":"0.10"},
    {"K":"3","A":"0.00","B":null},
    {"K":"4","A":"0.29","B":"0.01"},
    {"K":"4","A":"0.30","B":"-0.10"},
    {"K":"4","A":null,"B":"0.30"}
    ]}}"#,
    )
    .unwrap();
    parse(&format!("**free\ndcl-s x packed(15:2) inz(17); dcl-s i int(5) inz(47); dcl-s k int(10) inz(1); {body}")).unwrap().run(&f)
}

#[test]
fn distinct_reductions_and_empty_branches() {
    let r=run("exec sql select sum(t) into :x :i from (select a as t from tx where k=:k union all select b from tx where k=:k) u;
    dsply x; dsply sqlstt;
    exec sql select sum(t) into :x :i from (select a as t from tx where k=:k union all select b from tx where k=9) u;
    dsply x; dsply sqlstt;
    exec sql select sum(t) into :x :i from (select sum(a+b) as t from tx where k<=1 group by k) u;
    dsply x; dsply sqlstt;
    exec sql select sum(t) into :x :i from (select a+b as t from tx where k=4) u;
    dsply x; dsply sqlstt;
    exec sql select sum(t) into :x :i from (select a+b as t from tx where k=9) u;
    dsply i; dsply sqlstt;");
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "0.2", "00000", "0.3", "01003", "0.2", "00000", "0.5", "01003", "-1", "00000"
        ]
    );
}

#[test]
fn excess_inner_and_outer_rows_have_different_writes() {
    let r = run(
        "exec sql select (select a+b from tx where k=4) into :x :i from tx where k=:k;
    dsply x; dsply i; dsply sqlcode; dsply sqlstt;
    exec sql select (select a+b from tx where k=4) into :x :i from tx where k=9;
    dsply x; dsply i; dsply sqlcode;
    exec sql select (select a+b from tx where k=:k) into :x :i from tx where k=4;
    dsply x; dsply i; dsply sqlcode; dsply sqlstt;
    exec sql select (select a+b from tx where k=9) into :x :i from tx where k=:k;
    dsply x; dsply i; dsply sqlcode;",
    );
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "17", "47", "-811", "21000", "17", "47", "100", "0.2", "0", "-811", "21000", "0", "-1",
            "0"
        ]
    );
}

#[test]
fn first_unprotected_null_precedes_cardinality_diagnostic() {
    let r=run("exec sql select a+b into :x from tx where k>=3; dsply sqlcode; dsply sqlstt; dsply x;
    exec sql select sum(a+b) over() into :x from tx where k=4; dsply sqlcode; dsply sqlstt; dsply x;");
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["-305", "22002", "17", "-811", "21000", "0.5"]);
}

#[test]
fn partition_order_repeated_keys_reopen_and_eof() {
    let r=run("exec sql declare c cursor for select sum(a+b) over(partition by k) from tx where k>=:k order by k desc;
    k=3; exec sql open c; k=9;
    for k=1 to 4; exec sql fetch c into :x :i; dsply x; dsply i; dsply sqlstt; endfor;
    exec sql fetch c into :x :i; dsply sqlcode; exec sql close c;
    k=9; exec sql open c; exec sql fetch c into :x :i; dsply sqlcode; exec sql close c;");
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "0.5", "0", "01003", "0.5", "0", "00000", "0.5", "0", "00000", "0", "-1", "01003",
            "100", "100"
        ]
    );
}

#[test]
fn global_window_and_missing_group_key() {
    let r=run("exec sql declare c cursor for select sum(a+b) over() from tx where k<4 order by k;
    exec sql open c; for k=1 to 3; exec sql fetch c into :x :i; dsply x; dsply sqlstt; endfor; exec sql close c;");
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0", "01003", "0", "01003", "0", "01003"]);
    let bad = run(
        "exec sql select sum(t) into :x from (select sum(a+b) as t from tx group by missing) u;",
    );
    assert!(bad.error.is_some());
}
