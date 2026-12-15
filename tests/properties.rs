//! Generated behavior checks use independent Rust expectations, no external data.
use proptest::{
    prelude::*,
    test_runner::{FileFailurePersistence, RngSeed},
};
use rpgiv_rs::{Fixture, Row, parse};
fn config() -> ProptestConfig {
    let mut c = ProptestConfig::default();
    if std::env::var_os("PROPTEST_RNG_SEED").is_none() {
        c.rng_seed = RngSeed::Fixed(0x445344)
    }
    c.failure_persistence = Some(Box::new(FileFailurePersistence::Direct(
        "proptest-regressions/host.txt",
    )));
    c
}
fn data() -> Fixture {
    serde_json::from_str(include_str!("../examples/keyed.json")).unwrap()
}
proptest! {
    #![proptest_config(config())]

    #[test]
    fn legacy_division_and_remainder_match_signed_integer_arithmetic(
        a in -99999i32..=99999, b in prop_oneof![-999i32..=-1,1i32..=999],
    ) {
        let src=format!("     C           {a:10}DIV  {b:10}WHOLE   60\n     C                     MVR            REST    60\n     C           WHOLE     DSPLY\n     C           REST      DSPLY");
        let r=rpgiv_rs::parse_rpg3(&src).unwrap().run(&Fixture::default());
        prop_assert_eq!(&r.error,&None);
        prop_assert_eq!(r.output(),[(a/b).to_string(),(a%b).to_string()]);
    }

    #[test]
    fn changed_rows_match_an_independent_edit_list(
        edits in prop::collection::btree_map(1usize..=3, -99999i32..=99999, 0..=3),
    ) {
        let mut f: Fixture = serde_json::from_str(include_str!("../examples/edit-panel.json")).unwrap();
        let event = &mut f.workstations.get_mut("PANEL").unwrap().events[0];
        event.changes.clear();
        let mut expected = vec![];
        for (rrn, qty) in edits {
            event.changes.insert(rrn, Row::from([("QTY".into(),qty.to_string())]));
            let mut row = f.tables["BINS"][rrn-1].clone();
            row.insert("QTY".into(),qty.to_string());
            expected.push(rpgiv_rs::Effect::Update{file:"BINREC".into(),row});
        }
        let old = rpgiv_rs::parse_rpg3(include_str!("../examples/edit-panel.rpg3")).unwrap();
        let report = old.run(&f);
        prop_assert_eq!(&report.error,&None);
        prop_assert_eq!(&report,&old.run(&f));
        prop_assert_eq!(&report,&parse(include_str!("../examples/edit-panel.rpgle")).unwrap().run(&f));
        let actual:Vec<_> = report.effects.into_iter().filter(|e|matches!(e,rpgiv_rs::Effect::Update{..})).collect();
        prop_assert_eq!(actual,expected);
    }

    #[test]
    fn rpg3_scan_matches_independent_update_rule(
        quantities in prop::collection::vec(-30i32..=35, 0..=16),
    ) {
        let mut f = data();
        let mut expected = vec![];
        let rows = f.tables.get_mut("BINS").unwrap();
        rows.clear();
        for (index, qty) in quantities.into_iter().enumerate() {
            let mut row: Row = [("AREA".into(), "A".into()), ("NUM".into(), index.to_string()),
                ("QTY".into(), qty.to_string())].into();
            rows.push(row.clone());
            if qty < 20 {
                row.insert("QTY".into(), (qty+1).to_string());
                expected.push(rpgiv_rs::Effect::Update{file:"BINREC".into(),row});
            }
        }
        let old = rpgiv_rs::parse_rpg3(include_str!("../examples/edit-scan.rpg3")).unwrap().run(&f);
        let new = parse(include_str!("../examples/edit-scan.rpgle")).unwrap().run(&f);
        prop_assert_eq!(&old,&new);
        prop_assert_eq!(old.error,None);
        prop_assert_eq!(old.effects,expected);
    }

    #[test]
    fn correspondence_is_idempotent_and_preserves_unmatched_fields(
        qty in -99999i32..=99999, area in "[A-Z ]",
        note in "[a-zA-Z ]{0,8}", width in 1usize..=8,
    ) {
        check_correspondence(qty, area, note, width)?;
    }

    #[test]
    fn cursor_reopen_matches_ordered_rust_filter(
        rows in prop::collection::vec((0u8..3, -999i32..=999), 0..=24),
        first in 0u8..3, second in 0u8..3, min in -999i32..=999,
    ) {
        check_cursor(rows, first, second, min)?;
    }
}

fn check_correspondence(
    qty: i32,
    area: String,
    note: String,
    width: usize,
) -> proptest::test_runner::TestCaseResult {
    let mut f = data();
    let dds = format!(
        "     A          R OTHER
     A            NOTE           8A
     A            AREA       {width:5}A
     A            QTY            7P 2"
    );
    f.members.insert("DDS:DEST".into(), dds);
    let src = format!(
        "**free
dcl-ds source qualified extname('BINS'); end-ds;
dcl-ds dest qualified extname('DEST'); end-ds;
source.qty={qty}; source.area='{area}'; dest.note='{note}';
eval-corr dest=source;
dsply dest.area; dsply dest.qty; dsply dest.note; dsply source.qty;"
    );
    let result = parse(&src).unwrap().run(&f);
    prop_assert_eq!(&result.error, &None);
    let code = format!("{area:width$}");
    let label = format!("{note:8}");
    let number = qty.to_string();
    prop_assert_eq!(
        result.output(),
        [
            code.as_str(),
            number.as_str(),
            label.as_str(),
            number.as_str()
        ]
    );
    let twice = parse(&src.replace(
        "eval-corr dest=source;",
        "eval-corr dest=source; eval-corr dest=source;",
    ))
    .unwrap()
    .run(&f);
    prop_assert_eq!(result, twice);
    Ok(())
}

fn check_cursor(
    rows: Vec<(u8, i32)>,
    first: u8,
    second: u8,
    min: i32,
) -> proptest::test_runner::TestCaseResult {
    let key = |x: u8| [" ", "A", "B"][x as usize];
    let mut f = data();
    let table = rows
        .iter()
        .enumerate()
        .map(|(i, &(zone, n))| {
            Row::from([
                ("AREA".into(), key(zone).into()),
                ("NUM".into(), i.to_string()),
                ("QTY".into(), n.to_string()),
            ])
        })
        .collect();
    f.tables.insert("BINS".into(), table);
    let src = format!(
        "**free
dcl-s zone char(3); dcl-s minimum int(10) inz({min}); dcl-s n int(10);
zone='{}'; exsr scan; zone='{}'; exsr scan;
begsr scan;
exec sql declare c cursor for select qty from bins where area=:zone and qty>=:minimum order by qty desc for read only;
exec sql open c;
exec sql fetch next from c into :n;
dow sqlcod=0;
dsply n;
exec sql fetch next from c into :n;
enddo;
dsply 'end';
exec sql close c;
endsr;",
        key(first),
        key(second)
    );
    let mut expected = vec![];
    for zone in [first, second] {
        let mut selected: Vec<_> = rows
            .iter()
            .filter_map(|&(z, n)| (z == zone && n >= min).then_some(n))
            .collect();
        selected.sort_unstable_by(|a, b| b.cmp(a));
        expected.extend(selected.into_iter().map(|n| n.to_string()));
        expected.push("end".into());
    }
    let r = parse(&src).unwrap().run(&f);
    prop_assert_eq!(&r.error, &None);
    prop_assert_eq!(r.output(), expected);
    Ok(())
}
