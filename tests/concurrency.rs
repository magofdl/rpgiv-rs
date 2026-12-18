use rpgiv_rs::{Effect, Fixture, parse};
use serde_json::{Value, json};

fn scenario(change: Value) -> Fixture {
    let mut f: Value = serde_json::from_str(include_str!("../examples/edit-panel.json")).unwrap();
    f["members"]["DDS:SCAN"] = json!(
        f["members"]["DDS:BINS"]
            .as_str()
            .unwrap()
            .replace("BINREC", "SCANREC")
    );
    f["tables"]["SCAN"] = f["tables"]["BINS"].clone();
    f["read_views"] = json!({"SCAN":"BINS"});
    let ws = &mut f["workstations"]["PANEL"];
    ws["dds"] = json!(ws["dds"].as_str().unwrap().replace(
        " SFL\n",
        " SFL\n     A   41                                 SFLNXTCHG\n"
    ));
    ws["events"] = json!([{"format":"LIST","key":"F06","changes":{"1":{"QTY":"9"}}},{"format":"LIST","key":"ENTER","concurrent":change},{"format":"LIST","key":"F03"}]);
    let mut f: Fixture = serde_json::from_value(f).unwrap();
    f.workstations
        .get_mut("PANEL")
        .unwrap()
        .formats
        .get_mut("ROWS")
        .unwrap()
        .fields
        .push("SAVED".into());
    f
}
const EDIT: &str = "**free
 dcl-f bins keyed usage(*update);
 dcl-f scan keyed;
 dcl-f panel workstn sfile(rows:rrn);
 dcl-s rrn packed(4) inz(1);
 dcl-s wanted packed(5);
 dcl-ds image len(3); stamp packed(5) pos(1); end-ds;
 dcl-s saved char(3);
 read scan; stamp=qty; saved=image; write rows;
 exfmt list; readc rows; *in41=*on; update rows;
 readc rows; dsply %eof(panel);
 clear saved; exfmt list; readc rows; dsply saved; wanted=qty;
 chain (area:num) bins;
 if %found(bins);
   stamp=qty;
   if image=saved; qty=wanted; update binrec;
   else; dsply 'conflict'; endif;
 else; dsply 'missing'; endif;
 read scan; dsply qty; setll *loval scan; read scan; dsply qty; exfmt list;";
#[test]
fn confirmation_rechecks_saved_bytes_and_refreshes_independent_view() {
    let p = parse(EDIT).unwrap();
    for (event, expected, writes) in [
        (Value::Null, vec!["1", "hex:00007F", "19", "9"], 1),
        (
            json!({"file":"BINS","row":1,"fields":{"QTY":"8"}}),
            vec!["1", "hex:00007F", "conflict", "19", "8"],
            0,
        ),
        (
            json!({"file":"BINS","row":1,"delete":true}),
            vec!["1", "hex:00007F", "missing", "19", "19"],
            0,
        ),
    ] {
        let f = scenario(event);
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.output(), expected);
        assert_eq!(
            r.effects
                .iter()
                .filter(|e| matches!(e, Effect::Update { .. }))
                .count(),
            writes
        );
        assert_eq!(p.run(&f), r);
    }
}
#[test]
fn invalid_interleavings_fail_closed() {
    for change in [
        json!({"row":0,"delete":true}),
        json!({"row":4,"delete":true}),
        json!({"row":1,"fields":{"NUM":"4"}}),
        json!({"row":1,"fields":{"QTY":"100000"}}),
        json!({"row":1,"delete":true,"fields":{"QTY":"1"}}),
    ] {
        let mut c = change;
        c["file"] = json!("BINS");
        let r = parse(EDIT).unwrap().run(&scenario(c));
        assert!(
            r.error
                .as_deref()
                .is_some_and(|s| s.contains("concurrent") || s.contains("overflow")),
            "{:?}",
            r.error
        );
    }
    let mut f = scenario(Value::Null);
    f.tables.get_mut("SCAN").unwrap().pop();
    assert_eq!(
        parse(EDIT).unwrap().run(&f).error.as_deref(),
        Some("incompatible read view SCAN")
    );
}
#[test]
fn alternate_chain_uses_full_key_without_advancing_primary_cursor() {
    let mut v: Value = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    v["chain_formats"] = json!({"BYQTY":{"file":"BINS","keys":["AREA","QTY"]}});
    let mut f: Fixture = serde_json::from_value(v).unwrap();
    let run = |op: &str, f: &Fixture| {
        parse(&format!("**free\ndcl-f bins keyed; {op}"))
            .unwrap()
            .run(f)
    };
    let r = run(
        "chain ('A':19) byqty; dsply num; read bins; dsply num; chain ('B':19) byqty; dsply %found(bins);",
        &f,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["10", "2", "0"]);
    assert!(run("chain 'A' byqty;", &f).error.is_some());
    f.deny.push("CHAIN:BYQTY".into());
    assert!(run("chain ('A':19) byqty;", &f).error.is_some());
}
