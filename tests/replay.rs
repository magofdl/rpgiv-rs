//! The equivalent <> condition uses the ordinary dispatcher, with the same
//! statement count and source lines as the optimized NOT %EOF loop.
use rpgiv_rs::{Effect, Fixture, Report, parse};

const STOCK: &str = include_str!("../examples/rows.rpgle");

fn stock(n: usize) -> Fixture {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/fixture.json")).unwrap();
    let rows = f.tables.get_mut("STOCK").unwrap();
    *rows = rows.iter().cycle().take(n).cloned().collect();
    f.observe = vec!["ITEM".into(), "COST".into(), "FEE".into()];
    f
}

fn compare(src: &str, f: &Fixture, limits: impl IntoIterator<Item = usize>) -> Report {
    let p = parse(src).unwrap();
    let plain = parse(&src.replace("not %eof(stock)", "%eof(stock) <> *on")).unwrap();
    for limit in limits {
        let actual = p.run_with_limit(f, limit);
        let expected = plain.run_with_limit(f, limit);
        assert_eq!(actual, expected, "limit {limit}");
        assert_eq!(actual.line, expected.line, "limit {limit}");
    }
    p.run(f)
}

#[test]
fn repeated_events_are_shared_and_ordered() {
    let f = stock(1000);
    let r = compare(STOCK, &f, [100_000]);
    assert_eq!(r.error, None);
    assert_eq!(r.effects.len(), 2001);
    assert!(std::ptr::eq(&r.effects[2], &r.effects[6]));
    assert!(matches!(r.effects[2000], Effect::Send(_)));
    assert!(r.effects.get(2001).is_none());
    let json = serde_json::to_vec(&r.effects).unwrap();
    let mut owned = r.effects.into_vec();
    assert_eq!(serde_json::to_vec(&owned).unwrap(), json);
    owned[2] = Effect::Display("changed".into());
    assert_ne!(owned[2], owned[6]);
}

#[test]
fn late_changes_errors_and_partial_cycles() {
    let mut f = stock(23);
    let original = compare(STOCK, &f, 0..155);
    let p = parse(STOCK).unwrap();
    f.tables.get_mut("STOCK").unwrap()[16].insert("ITEM".into(), "X".into());
    let changed = compare(STOCK, &f, 0..155);
    assert_eq!(original.first_effect_difference(&changed), Some(33));
    f.tables.get_mut("STOCK").unwrap()[16].insert("COST".into(), "oops".into());
    let bad = compare(STOCK, &f, 0..155);
    assert_eq!(bad.error.as_deref(), Some("invalid decimal"));
    assert_eq!(bad.effects.len(), 32);
    assert_eq!(original, p.run(&stock(23)));
}

#[test]
fn matching_rows_do_not_hide_accumulation() {
    let src = STOCK
        .replace("cost = cost + fee;", "total = total + cost; cost = total;")
        .replacen("read stock;", "dcl-s total packed(9:2); read stock;", 1);
    let report = compare(&src, &stock(100), [100_000]);
    assert_eq!(report.observed["COST"], "177.5");
}

#[test]
fn repeated_output_still_consumes_the_storage_budget() {
    let src = STOCK.replace("dcl-s item char(4);", "dcl-s item char(65535);");
    let report = compare(&src, &stock(200), [100_000]);
    assert_eq!(report.error.as_deref(), Some("storage limit"));
}

#[test]
fn eof_cursor_and_multiple_scans_keep_independent_event_ranges() {
    let mut f = stock(21);
    f.tables.insert("MORE".into(), f.tables["STOCK"].clone());
    let src = format!(
        "{STOCK}
read stock;
dsply %eof(stock);
read more;
dow not %eof(more);
  dsply item;
  read more;
enddo;
dsply %eof(more);"
    );
    let r = parse(&src).unwrap().run(&f);
    assert_eq!(r.error, None);
    let plain = src
        .replace("not %eof(stock)", "%eof(stock) <> *on")
        .replace("not %eof(more)", "%eof(more) <> *on");
    let expected = parse(&plain).unwrap().run(&f);
    assert_eq!(r, expected);
    assert_eq!(r.output().first(), Some(&"1"));
    assert!(
        (&r.effects)
            .into_iter()
            .rev()
            .eq(expected.effects.iter().rev())
    );
    assert_eq!(
        r.effects.into_iter().collect::<Vec<_>>(),
        expected.effects.into_vec()
    );
}
