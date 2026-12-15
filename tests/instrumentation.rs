use proptest::prelude::*;
use rpgiv_rs::{Fixture, discover, parse};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn instrumentation_preserves_reports_and_counts(n in 0..50u32, threshold in 0..50u32){
        let p=parse(&format!("**free\ndcl-s i int(10); for i=1 to {n}; if i<={threshold}; dsply i; endif; endfor;")).unwrap();
        let f=Fixture::default();
        let mut c=p.coverage();
        let original=p.run(&f);
        for runs in 1..=2u64 {
            prop_assert_eq!(&c.run(&f),&original);
            let r=c.report();
            prop_assert_eq!(r.total,4);
            let yes=n.min(threshold);
            prop_assert_eq!(r.branches[0].true_hits,runs*u64::from(n));
            prop_assert_eq!(r.branches[0].false_hits,runs);
            prop_assert_eq!(r.branches[1].true_hits,runs*u64::from(yes));
            prop_assert_eq!(r.branches[1].false_hits,runs*u64::from(n-yes));
            prop_assert_eq!(r.covered,1+usize::from(n>0)+usize::from(yes>0)+usize::from(n>yes));
        }
    }
}
#[test]
fn nested_monitor_and_dou_inside_procedure() {
    let p = parse(
        "**free\ncallp checkit(); dcl-proc checkit; dcl-pi *n; end-pi;
    dcl-s i int(10); dcl-s x int(10);
    dou i=2; monitor; x=1/i; on-error; dsply 'caught'; endmon; i+=1; enddo;
    end-proc;",
    )
    .unwrap();
    let mut c = p.coverage();
    let r = c.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["caught"]);
    let snap = c.report();
    assert_eq!((snap.covered, snap.total), (4, 4));
    assert_eq!(snap.branches[1].kind, "monitor_error");
    assert!(
        snap.branches
            .iter()
            .all(|b| b.true_hits == 1 && b.false_hits == 1)
    );
}
#[test]
fn unreachable_and_failed_predicates_do_not_count() {
    let p = parse("**free\nif 1/0=0; if *on; endif; endif;").unwrap();
    let mut c = p.coverage();
    assert_eq!(
        c.run(&Fixture::default()).error.as_deref(),
        Some("division by zero")
    );
    assert_eq!((c.report().covered, c.report().total), (0, 4));
    let p = parse("**free\ndow *on; enddo;").unwrap();
    let mut c = p.coverage();
    assert_eq!(
        c.run_with_limit(&Fixture::default(), 4).error.as_deref(),
        Some("step limit")
    );
    assert_eq!(c.report().branches[0].true_hits, 2);
}
#[test]
fn missing_members_are_partial_and_expansion_is_bounded() {
    let mut f = Fixture::default();
    f.members.insert("A".into(), "/include B".into());
    let src = "**free\n/copy A\n/copy C";
    let inv = discover(src, false, &f).unwrap();
    assert!(!inv.parsed);
    assert_eq!(
        inv.missing.into_iter().collect::<Vec<_>>(),
        ["members/B", "members/C"]
    );
    f.members.insert("B".into(), "/copy A".into());
    assert!(
        discover(src, false, &f)
            .err()
            .unwrap()
            .contains("nesting limit")
    );
}
#[test]
fn sql_sources_ignore_literals_and_ctes() {
    let sql = "**free\nexec sql declare q cursor for with tmp as (select id from fruit) select t.id from tmp t join labels l on t.id=l.id where l.title='FROM FAKE';";
    let inv = discover(sql, false, &Fixture::default()).unwrap();
    assert_eq!(
        inv.missing.into_iter().collect::<Vec<_>>(),
        ["tables/FRUIT", "tables/LABELS"]
    );
}
#[test]
fn distinguish_local_external_unused_and_dynamic_dependencies() {
    let src = "**free\ndcl-pr paint extpgm('COLOR'); end-pr;
    dcl-pr unused extpgm('SKIP'); end-pr;
    dcl-pr measure int(10) extproc('WIDTH'); end-pr;
    dcl-s key char(3); if *off; paint(); endif; dsply %ctx(key); dsply measure();
    dcl-proc width export; dcl-pi *n int(10); end-pi; return 1; end-proc;";
    let inv = discover(src, false, &Fixture::default()).unwrap();
    assert_eq!(inv.missing.into_iter().collect::<Vec<_>>(), ["calls/COLOR"]);
    assert!(inv.unresolved.contains("dynamic context key"));
}
#[test]
fn response_slots_exclude_const_and_require_scalar_return() {
    let src="**free\ndcl-pr getqty int(10) extproc('COUNTITEMS'); key char(3) const; qty int(10); end-pr;
    dcl-s qty int(10); dsply getqty('red':qty);";
    let mut f = Fixture::default();
    f.calls.insert("COUNTITEMS".into(), Default::default());
    let inv = discover(src, false, &f).unwrap();
    assert!(inv.missing.contains("calls/COUNTITEMS/$RETURN"));
    assert_eq!(
        inv.response_slots["COUNTITEMS"].iter().collect::<Vec<_>>(),
        ["$2", "$RETURN"]
    );
}
