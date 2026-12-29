use rpgiv_rs::*;
fn run(body: &str) -> Report {
    let f: Fixture = serde_json::from_str(
        r#"{"tables":{"SALES":[
  {"K":"2","A":"0.30","B":"-0.10"},
  {"K":"1","A":"0.30","B":"-0.10"},
  {"K":"3","A":null,"B":"0.02"},
  {"K":"2","A":"0.29","B":"0.01"},
  {"K":"4","A":"9999999999999.99","B":"-0.01"},
  {"K":"2","A":null,"B":"0.02"}
 ]}}"#,
    )
    .unwrap();
    parse(&format!("**free\ndcl-s amt packed(15:2) inz(37); dcl-s pos int(5); dcl-s flag int(5); dcl-s n int(10);{body}")).unwrap().run(&f)
}
#[test]
fn keyed_groups_reopen_and_null_warning() {
    let r=run("exec sql declare c cursor for select k,sum(a+b) from sales group by k order by k desc;
 exec sql open c;
 for n=1 to 4; exec sql fetch c into :pos,:amt :flag; dsply pos; dsply amt; dsply flag; dsply sqlstt; endfor;
 exec sql fetch c into :pos,:amt :flag; dsply sqlcode; exec sql close c;
 exec sql open c; exec sql fetch c into :pos,:amt :flag; dsply amt; exec sql close c;");
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "4",
            "9999999999999.98",
            "0",
            "01003",
            "3",
            "0",
            "-1",
            "01003",
            "2",
            "0.5",
            "0",
            "01003",
            "1",
            "0.2",
            "0",
            "01003",
            "100",
            "9999999999999.98"
        ]
    );
}
#[test]
fn decimal_group_without_returned_key_binds_filter_at_open() {
    let r=run("pos=3;
 exec sql declare c cursor for select coalesce(sum(a+b),0) from sales where k<=:pos group by k order by k;
 exec sql open c; pos=0;
 for n=1 to 3; exec sql fetch c into :amt; dsply amt; dsply sqlstt; endfor;
 exec sql close c; exec sql open c; exec sql fetch c into :amt; dsply sqlcode; exec sql close c;");
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["0.2", "01003", "0.5", "01003", "0", "01003", "100"]
    );
}
#[test]
fn single_group_returns_key_and_exact_cents() {
    let r = run(
        "exec sql select k,sum(a+b) into :pos,:amt from sales where k=1 group by k; dsply pos; dsply amt; dsply sqlstt;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "0.2", "00000"]);
}

#[test]
fn protected_overflow_sets_warning_and_recovers_without_affecting_other_columns() {
    let f:Fixture=serde_json::from_str(r#"{"tables":{"STOCK":[{"K":"1","V":"125.55","LABEL":"XYZ"},{"K":"2","V":"1.23","LABEL":"T"}]}}"#).unwrap();
    let r = parse(
        "**free
    dcl-s x packed(4:2) inz(3.21); dcl-s k int(10) inz(41); dcl-s i int(5) inz(17);
    dcl-s t char(1); dcl-s j int(5);
    exec sql select k,v into :k,:x from stock where k=1;
    dsply k; dsply x; dsply sqlcode; dsply sqlstt;
    exec sql select v,label into :x :i,:t :j from stock where k=1;
    dsply x; dsply i; dsply t; dsply j; dsply sqlcode; dsply sqlstt;
    exec sql declare c cursor for select k,v from stock order by k;
    exec sql open c;
    exec sql fetch c into :k,:x :i; dsply k; dsply x; dsply i; dsply sqlcode; dsply sqlstt;
    exec sql fetch c into :k,:x :i; dsply k; dsply x; dsply i; dsply sqlcode; dsply sqlstt;
    exec sql close c;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "41", "3.21", "-304", "22003", "0", "-2", "X", "3", "304", "01515", "1", "0", "-2",
            "304", "01515", "2", "1.23", "0", "0", "00000"
        ]
    );
    assert_eq!(r.diagnostics["SQL0304"], 1);
    assert_eq!(r.diagnostics["SQLSTATE01515"], 2);
}
#[test]
fn protected_and_unprotected_overflow_on_the_same_row_do_not_leave_partial_writes() {
    let r = run(
        "dcl-s x packed(3:2) inz(1.01); dcl-s y packed(3:2) inz(2.02); flag=4;
 exec sql select a,a into :x :flag,:y from sales where k=4;
 dsply sqlcode; dsply sqlstt; dsply x; dsply y; dsply flag;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["-304", "22003", "1.01", "2.02", "4"]);
}
