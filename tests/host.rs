use rpgiv_rs::*;
use serde_json::json;
const CODE: &str = include_str!("../examples/rows.rpgle");
fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../examples/fixture.json")).unwrap()
}
#[test]
fn cardinality_and_isolation() {
    let program = parse(CODE).unwrap();
    for n in 0..=2 {
        let mut f = fixture();
        f.tables.get_mut("STOCK").unwrap().truncate(n);
        let r = program.run(&f);
        assert_eq!(r, program.run(&f));
        assert_eq!(r.error, None);
        let mut expected = vec![
            json!({"call":{"name":"RATE","args":["A   "]}}),
            json!({"write":{"file":"INVOICE","row":{"ITEM":"A   ","COST":"1.25"}}}),
            json!({"call":{"name":"RATE","args":["B   "]}}),
            json!({"write":{"file":"INVOICE","row":{"ITEM":"B   ","COST":"2.40"}}}),
        ];
        expected.truncate(n * 2);
        expected.push(json!({"send":["demo","2026-01-15"]}));
        assert_eq!(serde_json::to_value(r.effects).unwrap(), json!(expected))
    }
}
#[test]
fn mutations() {
    let f = fixture();
    let baseline = parse(CODE).unwrap().run(&f);
    for (from, to) in [
        ("cost + fee", "cost - fee"),
        ("write invoice;", "if item <> 'B'; write invoice; endif;"),
        (
            "write invoice;",
            "if item = 'B'; cost=0; endif; write invoice;",
        ),
        ("rate(item)", "rate('X')"),
        ("send(%ctx('channel') : %date())", "send('other')"),
        ("write invoice;", "write invoice; write invoice;"),
    ] {
        let mutant = parse(&CODE.replace(from, to)).unwrap().run(&f);
        assert_eq!(mutant.error, None);
        assert_ne!(baseline, mutant, "{to}")
    }
    let mut reversed = fixture();
    reversed.tables.get_mut("STOCK").unwrap().reverse();
    assert_ne!(baseline, parse(CODE).unwrap().run(&reversed));
}
#[test]
fn denied() {
    for (action, count) in [
        ("READ:STOCK", 0),
        ("CALL:RATE", 0),
        ("WRITE:INVOICE", 1),
        ("CALL:SEND", 4),
    ] {
        let mut f = fixture();
        f.deny.push(action.into());
        let r = parse(CODE).unwrap().run(&f);
        assert_eq!(r.error, Some(format!("permission denied {action}")));
        assert_eq!(r.effects.len(), count);
    }
}
#[test]
fn errors() {
    let run = |s: &str| parse(s).unwrap().run(&fixture());
    let a = run("**free\ndsply 1/0;");
    assert_eq!(a.error.as_deref(), Some("division by zero"));
    assert_eq!(a, run("**free\n\ndsply 1/0;"));
    assert_ne!(a, run("**free\ndsply 'x'; dsply 1/0;"));
    assert_ne!(a, run("**free\nread missing;"));
    let mut f = fixture();
    f.tables.get_mut("STOCK").unwrap()[1].remove("ITEM");
    assert_eq!(
        parse(CODE).unwrap().run(&f).error.as_deref(),
        Some("inconsistent columns STOCK")
    );
}
#[test]
fn cli() {
    for (args, code) in [
        (
            vec!["diff", "examples/price.rpgle", "examples/mixed.rpgle"],
            0,
        ),
        (
            vec![
                "diff",
                "examples/price.rpgle",
                "examples/rows.rpgle",
                "examples/fixture.json",
            ],
            1,
        ),
        (vec!["run", "examples/rows.rpgle"], 2),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_rpgiv"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code));
        let _: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    }
}
#[test]
fn difference_position() {
    let f = fixture();
    let r = parse(CODE).unwrap().run(&f);
    let changed = parse(&CODE.replace(
        "write invoice;",
        "if item = 'B'; cost=0; endif; write invoice;",
    ))
    .unwrap()
    .run(&f);
    assert_eq!(r.first_effect_difference(&changed), Some(4));
    let shorter = parse(CODE.split_once("callp send").unwrap().0)
        .unwrap()
        .run(&f);
    assert_eq!(r.first_effect_difference(&shorter), Some(5));
    assert_eq!(r.first_effect_difference(&r), None);
}
