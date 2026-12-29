use rpgiv_rs::*;
fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../examples/keyed.json")).unwrap()
}
const SRC: &str = include_str!("../examples/relational.rpgle");
#[test]
fn cte_distinct_exists_range_order() {
    let p = parse(SRC).unwrap();
    let mut f = fixture();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["B", "A"]);
    assert_eq!(r, p.run(&f));
    assert_ne!(r, parse(&SRC.replace("then 0", "then 2")).unwrap().run(&f));
    f.tables.get_mut("BINS").unwrap().clear();
    let empty = p.run(&f);
    assert_eq!(empty.error, None);
    assert!(empty.effects.is_empty());
    f.deny.push("READ:BINS".into());
    assert_eq!(
        p.run(&f).error.as_deref(),
        Some("permission denied READ:BINS")
    );
}
#[test]
fn select_into() {
    let run = |query: &str| {
        parse(&format!(
            "**free\ndcl-s n int(10) inz(41); exec sql {query}; dsply n; dsply sqlcod;"
        ))
        .unwrap()
        .run(&fixture())
    };
    let r = run("select sum(qty) into :n from bins where num between 1 and 2");
    assert_eq!(r.output(), ["40", "0"], "{r:?}");
    assert_eq!(
        run("select qty into :n from bins where num=100").output(),
        ["41", "100"]
    );
    assert_eq!(
        run("select qty into :n from bins order by num").output(),
        ["33", "-811"]
    );
    assert!(run("select random() into :n").error.is_some());
    assert_eq!(run("select null into :n").output(), ["41", "-305"]);
}
#[test]
fn budget() {
    let p=parse("**free\ndcl-s n int(10); exec sql declare c cursor for with recursive seq(x) as (select 1 union all select x+1 from seq) select x from seq; exec sql open c;").unwrap();
    assert_eq!(
        p.run_with_limit(&fixture(), 20).error.as_deref(),
        Some("step limit")
    );
}

#[test]
fn multiline_read_only_cursor() {
    let arms = (1..=105)
        .map(|i| format!("when e.qty = {i} then {}\n", 106 - i))
        .collect::<String>();
    let source = format!(
        "**free
dcl-s n int(10);
exec sql declare big cursor for
with eligible as (
  select area,qty from bins where qty between 1 and 99
)
select e.qty from eligible e
order by case
{arms}
else 1000 end
for read only;
exec sql open big;
exec sql fetch next from big into :n;
dow sqlcod=0;
 dsply n;
 exec sql fetch next from big into :n;
enddo;
exec sql close big;"
    );
    assert!(source.split_whitespace().count() > 600);
    let r = parse(&source).unwrap().run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["33", "19", "7"]);
    assert!(
        parse(&source.replace(&arms, &arms.repeat(4)))
            .unwrap_err()
            .contains("statement too long")
    );
    assert!(parse(&source.replace("for read only", "for update")).is_err());
}

#[test]
fn repeated_declaration_binds_each_open() {
    for tail in ["", "order by qty for read only"] {
        let source = format!(
            "**free
scan('A'); scan('B'); scan('Z'); scan('A');
dcl-proc scan;
dcl-pi *n; zone char(4) const; end-pi;
dcl-s n int(10);
exec sql declare c cursor for select qty from bins where area=:zone {tail};
exec sql open c;
exec sql fetch next from c into :n;
dow sqlcod=0;
dsply n;
exec sql fetch next from c into :n;
enddo;
dsply sqlcod;
exec sql close c;
end-proc;"
        );
        let r = parse(&source).unwrap().run(&fixture());
        assert_eq!(r.error, None);
        assert_eq!(
            r.output(),
            ["7", "19", "100", "33", "100", "100", "7", "19", "100"]
        );
        let bad = source.replace("exec sql close c;", "");
        assert_eq!(
            parse(&bad).unwrap().run(&fixture()).error.as_deref(),
            Some("duplicate cursor C")
        );
    }
    let r=parse("**free\nexec sql declare c cursor for select qty from bins; exec sql open c; exec sql close c; exec sql declare c cursor for select qty from bins;").unwrap().run(&fixture());
    assert_eq!(r.error.as_deref(), Some("duplicate cursor C"));
}
#[test]
fn blanks_keep_their_width() {
    let r = parse(
        "**free
dcl-s empty char(1); dcl-s padded char(5) inz('A'); dcl-s n int(10);
exec sql select count(*) into :n from bins where :empty = ' ' and length(:empty)=1;
dsply n;
exec sql select count(*) into :n from bins where :padded='A' and area=:padded and length(:padded)=5;
dsply n;",
    )
    .unwrap()
    .run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["3", "2"]);
}

#[test]
fn empty_sum_preserves_host_and_continues() {
    let mut f:Fixture=serde_json::from_str(r#"{"tables":{"QTEMP/LABA":[]},"members":{"DDS:QTEMP/LABA":"     A          R LABREC\n     A            A             15P 2\n     A            N              2P 0"}}"#).unwrap();
    let select = |expr: &str, ind: &str, f: &Fixture| {
        parse(&format!("**free\ndcl-s total packed(15:2) inz(7); dcl-s ni int(10) inz(3); exec sql select {expr} into :total{ind} from QTEMP/LABA where N=1; dsply sqlcod; dsply total; dsply ni; *inlr=*on;")).unwrap().run(f)
    };
    let r = select("sum(A)", "", &f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["-305", "7", "3"]);
    assert_eq!(
        serde_json::to_value(r).unwrap()["diagnostics"]["SQL0305"],
        1
    );
    for ind in [" :ni", " indicator :ni"] {
        assert_eq!(select("sum(A)", ind, &f).output(), ["0", "0", "-1"]);
    }
    for expr in ["count(*)", "coalesce(sum(A),0)"] {
        assert_eq!(select(expr, "", &f).output(), ["0", "0", "3"]);
    }
    f.tables
        .get_mut("QTEMP/LABA")
        .unwrap()
        .push([("A".into(), "12.25".into()), ("N".into(), "1".into())].into());
    assert_eq!(select("sum(A)", " :ni", &f).output(), ["0", "12.25", "0"]);
}

#[test]
fn sum_and_handled_date_diagnostics_survive_normal_return() {
    let program = parse(
        "**free
dcl-s total packed(15:2) inz(7);
dcl-s age int(10) inz(-1);
exec sql select sum(qty) into :total from bins where num=999;
monitor;
    age=%diff(%date(0:*iso):%date(20000101:*iso):*years);
on-error;
    age=0;
endmon;
dsply age;
dsply total;
dsply sqlcode;
*inlr=*on;",
    )
    .unwrap();
    for _ in 0..2 {
        let r = program.run(&fixture());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["0", "7", "-305"]);
        assert_eq!(r.diagnostics["SQL0305"], 1);
        assert_eq!(r.diagnostics["RNX0112"], 1);
    }
}

#[test]
fn direct_sum_retains_cents_and_rejects_bad_fixture_numbers() {
    let mut f = Fixture::default();
    f.members.insert("DDS:QTEMP/LABA".into(),"     A          R LABREC\n     A            A             15P 2\n     A            B             15P 2\n     A            N              2P 0".into());
    let row = |a: &str, b: &str| {
        [
            ("A".into(), a.into()),
            ("B".into(), b.into()),
            ("N".into(), "1".into()),
        ]
        .into()
    };
    let run = |expr: &str, f: &Fixture| {
        parse(&format!("**free\ndcl-s total packed(15:2) inz(7); exec sql select sum({expr}) into :total from QTEMP/LABA where N=1; dsply total;")).unwrap().run(f)
    };
    f.tables.insert(
        "QTEMP/LABA".into(),
        vec![row("0.30", "-0.10"), row("-0.10", "0.00")],
    );
    assert_eq!(run("A", &f).output(), ["0.2"]);
    assert_eq!(run("A+B", &f).output(), ["0.1"]);
    for bad in ["ABC", "1.234", "10000000000000.00"] {
        f.tables.insert("QTEMP/LABA".into(), vec![row(bad, "1")]);
        assert!(run("A", &f).error.is_some(), "{bad}");
    }
}
#[test]
fn sqlstate_tracks_null_success_and_no_data() {
    let r = parse(
        "**free\ndcl-s n int(10) inz(37);
        exec sql select sum(qty) into :n from bins where num=999;
        dsply sqlstt; dsply sqlcod; dsply n;
        exec sql select qty into :n from bins where num=2;
        dsply sqlstate; dsply n;
        exec sql select qty into :n from bins where num=999;
        dsply sqlstt; dsply n;",
    )
    .unwrap()
    .run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["22002", "-305", "37", "00000", "7", "02000", "7"]
    );
}
#[test]
fn differential_reports_distinguish_when_errors_occur() {
    let run = |a: &str, b: &str| {
        parse(&format!("**free\ndcl-s n int(10); {a} dsply 'X'; {b}"))
            .unwrap()
            .run(&fixture())
    };
    let sum = "exec sql select sum(qty) into :n from bins where num=999;";
    let date =
        "monitor; n=%diff(%date(0:*iso):%date(20000101:*iso):*years); on-error; n=0; endmon;";
    let a = run(sum, date);
    assert_eq!(a.error, None);
    assert_ne!(a, run(date, sum));
    assert_ne!(run(sum, ""), run("", sum));
}

#[test]
fn declaration_does_not_clear_prior_sql_error() {
    let mut f = fixture();
    f.observe = vec!["SQLSTT".into(), "SQLCOD".into()];
    for projection in ["qty", "sum(qty)"] {
        let src = format!(
            "**free\ndcl-s n int(10); exec sql select sum(qty) into :n from bins where num=999; exec sql declare c cursor for select {projection} from bins;"
        );
        let r = parse(&src).unwrap().run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.observed["SQLSTT"], "22002");
        assert_eq!(r.observed["SQLCOD"], "-305");
    }
}
#[test]
fn padded_filter_exact_sum_and_grouped_fallback() {
    let mut f = Fixture::default();
    let row = |s: &str, n: &str| [("K".into(), s.into()), ("N".into(), n.into())].into();
    f.tables.insert(
        "T".into(),
        vec![
            row("A  ", "9007199254740993"),
            row("B", "1"),
            row("A", "-9007199254740992"),
        ],
    );
    let r = parse(
        "**free\ndcl-s n packed(31:2); exec sql select sum(n) into :n from t where k='A'; dsply n;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1"]);
    let r =
        parse("**free\ndcl-s n packed(31:2); exec sql select sum(n) into :n from t group by k order by k; dsply n; dsply sqlcode; dsply sqlstt;")
            .unwrap()
            .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "-811", "21000"]);
}
#[test]
fn numeric_handlers_do_not_hide_errors_in_diff() {
    let run = |expr: &str| {
        parse(&format!(
            "**free\ndcl-s n packed(2); monitor; n={expr}; on-error; n=0; endmon; dsply n;"
        ))
        .unwrap()
        .run(&Fixture::default())
    };
    let zero = run("0");
    let overflow = run("100");
    let divide = run("1/0");
    assert_eq!(zero.output(), overflow.output());
    assert_eq!(divide.output(), overflow.output());
    assert_eq!(divide.diagnostics["division by zero"], 1);
    assert_eq!(overflow.diagnostics["decimal overflow"], 1);
    assert_ne!(zero, overflow);
    assert_ne!(divide, overflow);
}

#[test]
fn grouped_totals_preserve_cents_and_empty_group_semantics() {
    let mut f = Fixture::default();
    let row = |a: &str| [("N".into(), a.into()), ("K".into(), "X".into())].into();
    f.tables
        .insert("ITEMS".into(), vec![row("0.30"), row("-0.10")]);
    for expression in ["sum(n)", "coalesce(sum(n),0)"] {
        let r = parse(&format!(
            "**free\ndcl-s amount packed(15:2) inz(7);
           exec sql select {expression} into :amount from items group by k;
           dsply amount;
           exec sql select {expression} into :amount from items where k='Y' group by k;
           dsply sqlcode; dsply amount;"
        ))
        .unwrap()
        .run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["0.2", "100", "0.2"]);
    }
}

#[test]
fn values_clears_previous_statement_status() {
    let p = parse(
        "**free\ndcl-s n int(10) inz(2);
        exec sql select sum(qty) into :n from bins where num=999;
        dsply sqlcode; dsply sqlstate;
        exec sql values 7 + 12 into :n;
        dsply sqlcode; dsply sqlstt; dsply n;",
    )
    .unwrap();
    let r = p.run(&fixture());
    assert_eq!(r.output(), ["-305", "22002", "0", "00000", "19"]);
    assert_eq!(r.diagnostics["SQL0305"], 1);
}

#[test]
fn sum_host_limits_and_null_status_continue() {
    let p = parse(
        "**free\ndcl-s n packed(15:2) inz(37);
    exec sql select sum(a) into :n from amounts;
    dsply n; dsply sqlcode; dsply sqlstt;
    exec sql values 19 into :n;
    dsply n; dsply sqlcode; dsply sqlstate;",
    )
    .unwrap();
    for (rows, value, code, state, diagnostic) in [
        (r#"[{"A":null}]"#, "37", "-305", "22002", "SQL0305"),
        (
            r#"[{"A":null},{"A":"1.23"}]"#,
            "1.23",
            "0",
            "01003",
            "SQLSTATE01003",
        ),
        (
            r#"[{"A":"9999999999999.99"},{"A":"0.01"}]"#,
            "37",
            "-304",
            "22003",
            "SQL0304",
        ),
        (
            r#"[{"A":"-9999999999999.99"},{"A":"-0.01"}]"#,
            "37",
            "-304",
            "22003",
            "SQL0304",
        ),
        (
            r#"[{"A":"9999999999999.99"}]"#,
            "9999999999999.99",
            "0",
            "00000",
            "",
        ),
        (
            r#"[{"A":"-9999999999999.99"}]"#,
            "-9999999999999.99",
            "0",
            "00000",
            "",
        ),
    ] {
        let f = serde_json::from_str(&format!(r#"{{"tables":{{"AMOUNTS":{rows}}}}}"#)).unwrap();
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [value, code, state, "19", "0", "00000"]);
        if !diagnostic.is_empty() {
            assert_eq!(r.diagnostics[diagnostic], 1);
        }
    }
}

#[test]
fn sum_null_expression_skips_whole_row_and_distinguishes_empty_groups() {
    let f = serde_json::from_str(
        r#"{"tables":{"ITEMS":[{"A":"5","B":null,"K":"1"},{"A":"0.30","B":"-0.10","K":"2"}]}}"#,
    )
    .unwrap();
    let r = parse(
        "**free\ndcl-s n packed(5:2);
 exec sql select sum(a+b) into :n from items;
 dsply n; dsply sqlstate;
 exec sql select sum(b) into :n from items where k=1 group by k;
 dsply n; dsply sqlcode;
 exec sql select sum(b) into :n from items where k=3 group by k;
 dsply sqlcode;
 exec sql select sum(a) into :n from items where k=2;
 dsply n; dsply sqlstate;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["0.2", "01003", "0.2", "-305", "100", "0.3", "00000"]
    );
}

#[test]
fn nullable_fetch_advances_atomically_and_reopens() {
    let f=serde_json::from_str(r#"{"tables":{"ITEMS":[{"K":"1","A":"11","B":null},{"K":"2","A":null,"B":"22"},{"K":"3","A":"33","B":"44"}]}}"#).unwrap();
    for order in ["", "order by k"] {
        let s = format!(
            "**free
 dcl-s x int(10) inz(37); dcl-s y int(10) inz(49);
 dcl-s ix int(10); dcl-s iy int(10);
 exec sql declare c cursor for select a,b from items {order};
 exec sql open c;
 exec sql fetch c into :x,:y;
 dsply x; dsply y; dsply sqlcode; dsply sqlstt;
 exec sql fetch c into :x,:y;
 dsply sqlcode;
 exec sql fetch c into :x,:y;
 dsply x; dsply y; dsply sqlcode;
 exec sql fetch c into :x,:y;
 dsply sqlcode; dsply sqlstt;
 exec sql close c; exec sql open c;
 exec sql fetch next from c into :x :ix,:y indicator :iy;
 dsply x; dsply ix; dsply y; dsply iy;
 exec sql fetch c into :x :ix,:y :iy;
 dsply x; dsply ix; dsply y; dsply iy; exec sql close c;"
        );
        let r = parse(&s).unwrap().run(&f);
        assert_eq!(r.error, None);
        assert_eq!(
            r.output(),
            [
                "37", "49", "-305", "22002", "-305", "33", "44", "0", "100", "02000", "11", "0",
                "0", "-1", "0", "-1", "22", "0"
            ]
        );
        assert_eq!(r.diagnostics["SQL0305"], 2);
    }
}

#[test]
fn null_filters_joins_and_group_warnings() {
    let f=serde_json::from_str(r#"{"tables":{"ITEMS":[{"K":null,"A":"99"},{"K":"1","A":null},{"K":"2","A":"7"}],"CODES":[{"ID":"3"}]}}"#).unwrap();
    let r = parse(
        "**free
 dcl-s x int(10) inz(3); dcl-s i int(10); dcl-s k int(10) inz(2);
 exec sql declare c cursor for select a from items where k=:k;
 exec sql open c; exec sql fetch c into :x; dsply x; exec sql close c;
 exec sql select a into :x :i from codes left join items on id=k;
 dsply x; dsply i;
 exec sql select coalesce(a,42) into :x :i from items where a is null;
 dsply x; dsply i;
 exec sql declare d cursor for select min(a) from items where k is not null group by k order by k;
 exec sql open d;
 exec sql fetch d into :x :i; dsply x; dsply i; dsply sqlstt;
 exec sql fetch d into :x :i; dsply x; dsply i; dsply sqlstt;
 exec sql close d;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "7", "0", "-1", "42", "0", "0", "-1", "01003", "7", "0", "01003"
        ]
    );
}

#[test]
fn closed_relational_fetch_sets_status() {
    let r=parse("**free\ndcl-s x int(10); exec sql declare c cursor for select qty from bins order by qty; exec sql open c; exec sql close c; exec sql fetch c into :x; dsply sqlcode; dsply sqlstt;").unwrap().run(&fixture());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["-501", "24501"]);
}

#[test]
fn cursor_continues_after_numeric_overflow_then_null() {
    let f=serde_json::from_str(r#"{"tables":{"ITEMS":[{"K":"1","A":"7"},{"K":"2","A":"25"},{"K":"3","A":null},{"K":"4","A":"8"}]}}"#).unwrap();
    let r = parse(
        "**free
 dcl-s x packed(1:0) inz(3); dcl-s n int(10);
 exec sql declare c cursor for select a from items order by k;
 exec sql open c;
 for n=1 to 5;
 exec sql fetch c into :x;
 dsply x; dsply sqlcode; dsply sqlstt;
 endfor;
 exec sql close c;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "7", "0", "00000", "7", "-304", "22003", "7", "-305", "22002", "8", "0", "00000", "8",
            "100", "02000"
        ]
    );
}

#[test]
fn text_null_and_truncation_are_distinct() {
    let f = serde_json::from_str(
        r#"{"tables":{"T":[{"K":"1","A":"AB    "},{"K":"2","A":null},{"K":"3","A":""}]}}"#,
    )
    .unwrap();
    let r = parse(
        "**free
 dcl-s x char(4); dcl-s v varchar(4); dcl-s i int(10);
 exec sql select a into :x :i from t where k=1;
 dsply x; dsply i; dsply sqlcode; dsply sqlstt;
 exec sql select a into :v from t where k=1;
 dsply v; dsply sqlstt;
 exec sql select a into :x :i from t where k=2;
 dsply x; dsply i; dsply sqlstt;
 exec sql select a into :v :i from t where k=3;
 dsply v; dsply i;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "AB  ", "6", "0", "01004", "AB  ", "01004", "    ", "-1", "00000", "", "0"
        ]
    );
    assert_eq!(r.diagnostics["SQLSTATE01004"], 2);
}

#[test]
fn input_indicators_capture_at_open_and_bind_by_position() {
    let f = serde_json::from_str(r#"{"tables":{"T":[{"K":"1","A":"AB"},{"K":"2","A":"CD"}]}}"#)
        .unwrap();
    let r = parse(
        "**free
 dcl-s x int(10) inz(37); dcl-s i int(10) inz(-1);
 dcl-s k int(10) inz(2); dcl-s word varchar(3) inz('AB');
 exec sql declare c cursor for select k from t where k=:k :i;
 exec sql open c; i=0;
 exec sql fetch c into :x; dsply x; dsply sqlcode;
 exec sql close c;
 exec sql open c; i=-2;
 exec sql fetch c into :x; dsply x; dsply sqlcode;
 exec sql close c;
 exec sql select count(*) into :x from t where a=:word indicator :i or k=:k :i;
 dsply x; i=1;
 exec sql select count(*) into :x from t where a=:word indicator :i or k=:k :i;
 dsply x;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["37", "100", "2", "0", "0", "2"]);
}

#[test]
fn aggregate_expressions_preserve_parameters_and_warnings() {
    let f = serde_json::from_str(
        r#"{"tables":{"T":[{"K":"1","V":null},{"K":"2","V":"12"},{"K":"3","V":"-4"}]}}"#,
    )
    .unwrap();
    let r = parse(
        "**free
 dcl-s k int(10) inz(2); dcl-s n int(10); dcl-s i int(10);
 exec sql select sum(case when k=:k :i then v end) into :n from t where k>=:k;
 dsply n; dsply sqlstt;
 exec sql with w as (select v from t) select count(distinct v) into :n from w;
 dsply n; dsply sqlstt;
 exec sql select 1+sum(v) into :n from t;
 dsply n; dsply sqlstt;
 exec sql select sum(coalesce(v,0)) into :n from t;
 dsply n; dsply sqlstt;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["12", "01003", "2", "01003", "9", "01003", "8", "00000"]
    );
}

#[test]
fn temporal_nulls_use_explicit_column_types_only() {
    let f=serde_json::from_str(r#"{"tables":{"T":[{"D":null,"TM":null,"TS":null,"A":null}]},"sql_types":{"T":{"D":"DATE","TM":"TIME","TS":"TIMESTAMP"}}}"#).unwrap();
    let r = parse(
        "**free
 dcl-s x varchar(32); dcl-s i int(10);
 exec sql select d into :x :i from t; dsply x; dsply i;
 exec sql select tm into :x :i from t; dsply x;
 exec sql declare c cursor for select ts from t;
 exec sql open c; exec sql fetch c into :x :i; dsply x;
 exec sql close c;
 exec sql select a into :x :i from t; dsply x;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "01-01-01",
            "-1",
            "00:00:00",
            "0001-01-01-00.00.00.000000",
            ""
        ]
    );
}

#[test]
fn decimal_projection_preserves_cents_and_cardinality() {
    let f=serde_json::from_str(r#"{"tables":{"T":[{"K":"1","A":"0.30","B":"-0.10"},{"K":"2","A":"7.00","B":"2.00"},{"K":"3","A":null,"B":"0.01"}]}}"#).unwrap();
    let r = parse(
        "**free
 dcl-s n packed(15:2); dcl-s k int(10) inz(1);
 exec sql select (a+b) into :n from t where k=:k; dsply n;
 exec sql select a/b into :n from t where k=1; dsply n;
 exec sql select a/b into :n from t where k=2; dsply n;
 exec sql select sum(case when k=:k then a+b end) into :n from t where k<=2;
 dsply n; dsply sqlstt;
 exec sql select (a+b) into :n from t where k=3; dsply n; dsply sqlcode;
 exec sql select (a+b) into :n from t where k=4; dsply n; dsply sqlcode;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "0.2", "-3", "3.5", "0.2", "01003", "0.2", "-305", "0.2", "100"
        ]
    );
    let r = parse("**free\ndcl-s n packed(15:2); exec sql select a+b into :n from t; dsply n; dsply sqlcode; dsply sqlstt; exec sql select a+b into :n from t where k=2; dsply n; dsply sqlcode;")
        .unwrap()
        .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0.2", "-811", "21000", "9", "0"]);
}

#[test]
fn cursor_keeps_exact_cents_order_and_nulls_across_reopen() {
    let f=serde_json::from_str(r#"{"tables":{"LEDGER":[{"K":"2","A":"0.30","B":"-0.10"},{"K":"1","A":"-0.30","B":"0.10"},{"K":"3","A":null,"B":"0.01"},{"K":"4","A":"9999999999999.99","B":"-0.01"}]}}"#).unwrap();
    let r = parse(
        "**free
        dcl-s n packed(15:2); dcl-s i int(5);
        exec sql declare c cursor for select (a+b) from ledger order by k;
        exec sql open c;
        exec sql fetch c into :n; dsply n;
        exec sql open c; dsply sqlcode;
        exec sql fetch c into :n; dsply n;
        exec sql fetch c into :n :i; dsply i; dsply sqlstt;
        exec sql fetch c into :n; dsply n;
        exec sql fetch c into :n; dsply sqlcode; dsply n;
        exec sql close c; exec sql open c;
        exec sql fetch c into :n; dsply n; exec sql close c;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "-0.2",
            "-502",
            "0.2",
            "-1",
            "00000",
            "9999999999999.98",
            "100",
            "9999999999999.98",
            "-0.2"
        ]
    );
}

#[test]
fn aggregate_cursor_reports_null_elimination_and_empty_result() {
    let f = serde_json::from_str(
        r#"{"tables":{"LEDGER":[{"K":"1","A":"0.30","B":"-0.10"},{"K":"2","A":null,"B":"0.01"}]}}"#,
    )
    .unwrap();
    let r = parse(
        "**free
      dcl-s n packed(15:2); dcl-s k int(10) inz(1);
      exec sql declare c cursor for select sum(a+b) from ledger where k>=:k;
      exec sql open c;
      exec sql fetch c into :n; dsply n; dsply sqlstt;
      exec sql fetch c into :n; dsply sqlcode; exec sql close c;
      k=3; exec sql open c;
      exec sql fetch c into :n; dsply n; dsply sqlcode; dsply sqlstt;
      exec sql fetch c into :n; dsply sqlcode; exec sql close c;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["0.2", "01003", "100", "0.2", "-305", "22002", "100"]
    );
}

#[test]
fn signed_short_indicator_and_range() {
    let f = serde_json::from_str(r#"{"tables":{"T":[{"K":"1","A":"xyz"}]}}"#).unwrap();
    let r = parse(
        "**free
        dcl-s x int(10) inz(1); dcl-s i int(5) inz(-1); dcl-s s char(2);
        dsply %size(i);
        exec sql select a into :s :i from t where k=:x :i; dsply sqlcode; dsply i;
        i=0; exec sql select a into :s :i from t where k=:x :i; dsply s; dsply sqlstt; dsply i;
        i=-32768; dsply i; i=32767; dsply i;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        ["2", "100", "-1", "xy", "01004", "3", "-32768", "32767"]
    );
    for v in ["-32769", "32768"] {
        let r = parse(&format!("**free\ndcl-s i int(5); i={v};"))
            .unwrap()
            .run(&f);
        assert!(r.error.unwrap().contains("overflow"));
    }
}
