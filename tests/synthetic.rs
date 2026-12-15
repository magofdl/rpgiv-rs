use proptest::prelude::*;
use rpgiv_rs::{Effect, Fixture, GenerateOptions, parse, parse_rpg3};
use serde_json::json;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn arbitrary_disk_names_counts_and_replay(id in 0..999u16, n in 0..=25usize){
        let name=format!("SHELF{id}");
        let p=parse(&format!("**free\ndcl-f {name} keyed usage(*update);read {name};dow not %eof({name}); units+=1; update box{id};read {name};enddo;")).unwrap();
        let opt=GenerateOptions{rows:n,..Default::default()};
        let a=p.generate(json!({}),&opt).unwrap();
        let b=p.generate(json!({}),&opt).unwrap();
        prop_assert_eq!(&a.fixture,&b.fixture);
        prop_assert_eq!(a.fixture["tables"][&name].as_array().unwrap().len(),n);
        prop_assert_eq!(&a.spy.error,&None);
        prop_assert_eq!(a.spy.effects.len(),n);
        for (i,e) in a.spy.effects.iter().enumerate(){
            let Effect::Update{file,row}=e else{panic!("expected update")};
            prop_assert_eq!(file,&format!("BOX{id}"));
            prop_assert_eq!(&row["UNITS"],&(i+2).to_string());
        }
        let f:Fixture=serde_json::from_value(a.fixture).unwrap();
        prop_assert_eq!(p.run(&f),a.spy);
    }
}
#[test]
fn generated_subfile_uses_the_disk_values_and_replays_in_both_dialects() {
    let old = parse_rpg3(include_str!("../examples/edit-panel.rpg3")).unwrap();
    let free = parse(include_str!("../examples/edit-panel.rpgle")).unwrap();
    for n in [0, 1, 3] {
        let g = old
            .generate(
                json!({}),
                &GenerateOptions {
                    rows: n,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(g.spy.error, None);
        assert_eq!(g.attempts, 2);
        assert_eq!(g.spy.effects.len(), n + 2);
        assert!(matches!(g.spy.effects.last(),Some(Effect::Input{key,..}) if key=="F03"));
        for (i, e) in g.spy.effects.iter().take(n).enumerate() {
            assert!(
                matches!(e, Effect::Subfile{row,rrn,..} if *rrn==i+1 && row["QTY"]==(i+1).to_string())
            );
        }
        assert_eq!(free.run(&serde_json::from_value(g.fixture).unwrap()), g.spy);
    }
}
#[test]
fn stubs_preserve_explicit_responses_and_trace_calls() {
    let p=parse("**free\ndcl-pr lookupQty int(10) extproc('LOOK'); p int(10); end-pr; dcl-s qty int(10) inz(5); dsply lookupQty(qty); dsply qty;").unwrap();
    let auto = p.generate(json!({}), &Default::default()).unwrap();
    assert_eq!(auto.spy.output(), ["0", "5"]);
    assert!(matches!(&auto.spy.effects[0],Effect::Call{name,args} if name=="LOOK" && args==&["5"]));
    let input = json!({"calls":{"LOOK":{"$RETURN":"3","$1":"4"}}});
    let custom = p.generate(input.clone(), &Default::default()).unwrap();
    assert_eq!(custom.fixture, input);
    assert_eq!(custom.spy.output(), ["3", "4"]);
    let err = p
        .generate(json!({"calls":{"LOOK":{}}}), &Default::default())
        .unwrap();
    assert_eq!(err.spy.error.as_deref(), Some("missing external return"));
}
#[test]
fn partial_inputs_preserve_existing_tables_and_supplied_dds() {
    let p = parse("**free\ndcl-f crates keyed usage(*input); chain 7 crates; dsply code;").unwrap();
    let input = json!({"tables":{"CRATES":[{"CODE":"7"}]}});
    let g = p.generate(input.clone(), &Default::default()).unwrap();
    assert_eq!(g.fixture["tables"], input["tables"]);
    assert_eq!(g.spy.output(), ["7"]);
    let p = parse("**free\ndcl-f bins keyed usage(*input); read bins; dsply %eof(bins);").unwrap();
    let mut f: serde_json::Value =
        serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    f["tables"]["BINS"] = json!([]);
    let g = p.generate(f.clone(), &Default::default()).unwrap();
    assert_eq!(g.fixture, f);
    assert_eq!(g.spy.output(), ["1"]);
}
#[test]
fn generates_only_the_feedback_consumed_by_the_program() {
    let src = "     FBINS    UF  E           K        DISK\n     F                                              KINFDS INFO\n     IINFO      E DSFILEDS\n     C                     READ BINS\n     C                     READ BINS";
    let p = parse_rpg3(src).unwrap();
    let g = p.generate(json!({}), &Default::default()).unwrap();
    assert_eq!(g.spy.error, None);
    assert_eq!(g.fixture["feedback"]["BINS"].as_array().unwrap().len(), 2);
    let g = p
        .generate(json!({"feedback":{"BINS":[]}}), &Default::default())
        .unwrap();
    assert_eq!(g.spy.error.as_deref(), Some("missing INFDS event BINS"));
}
#[test]
fn dynamic_errors_and_unbounded_screens_do_not_pass() {
    let p = parse("**free\ndcl-s key char(3); dsply %ctx(key);").unwrap();
    let g = p.generate(json!({}), &Default::default()).unwrap();
    assert!(g.spy.error.is_some());
    assert!(!g.inventory.unresolved.is_empty());
    let p = parse("**free\ndcl-f console workstn; dow *on; exfmt prompt; enddo;").unwrap();
    let g = p.generate(json!({}), &Default::default()).unwrap();
    assert_eq!(g.attempts, 64);
    assert!(g.spy.error.unwrap().contains("missing input"));
}
