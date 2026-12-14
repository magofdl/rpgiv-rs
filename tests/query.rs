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
    assert!(
        run("select qty into :n from bins")
            .error
            .unwrap()
            .contains("multiple")
    );
    assert!(run("select random() into :n").error.is_some());
    assert!(run("select null into :n").error.is_some());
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
