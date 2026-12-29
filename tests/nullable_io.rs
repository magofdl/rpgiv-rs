use rpgiv_rs::*;

fn data() -> Fixture {
    serde_json::from_str(r#"{
      "members":{"DDS:ITEMS":"     A          R ITEMR\n     A            KY             3P 0\n     A            TXT            3A       ALWNULL\n     A            AMT            5P 2     ALWNULL\n     A          K KY"},
      "tables":{"ITEMS":[{"KY":"1","TXT":"xyz","AMT":null},{"KY":"2","TXT":null,"AMT":"1.25"},{"KY":"3","TXT":"   ","AMT":"0"}]}}"#).unwrap()
}
fn run(source: &str) -> Report {
    parse(&format!(
        "**free\nctl-opt alwnull(*usrctl); dcl-f items keyed usage(*input); {source}"
    ))
    .unwrap()
    .run(&data())
}
#[test]
fn direct_read_preserves_null_state_and_distinguishes_blanks() {
    let r = run("dow '1'='1'; read items; if %eof(items); leave; endif;
      dsply %char(ky)+' '+%char(%nullind(txt))+' ['+txt+']';
      dsply %nullind(amt); dsply amt; enddo; dsply %nullind(txt);");
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "1 0 [xyz]",
            "1",
            "0",
            "2 1 [   ]",
            "0",
            "1.25",
            "3 0 [   ]",
            "0",
            "0",
            "0"
        ]
    );
}
#[test]
fn chain_miss_does_not_clear_null_indicator_or_move_sql_state() {
    let r=run("chain 2 items; dsply %nullind(txt); chain 9 items; dsply %found(items); dsply %nullind(txt);
     chain 1 items; dsply %nullind(txt); dsply %nullind(amt); dcl-s i int(5);
     exec sql select txt into :txt :i from items where ky=2; dsply i; dsply %nullind(txt);");
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "0", "1", "0", "1", "-1", "0"]);
}
#[test]
fn nullable_disks_require_explicit_control_and_field_metadata() {
    let sql = "**free\nctl-opt alwnull(*usrctl); dcl-f items keyed usage(*input); read items;";
    for variant in [
        sql.replace("ctl-opt alwnull(*usrctl);", ""),
        sql.replace("*input", "*update"),
    ] {
        assert!(parse(&variant).unwrap().run(&data()).error.is_some());
    }
    let mut f = data();
    let d = f.members.get_mut("DDS:ITEMS").unwrap();
    *d = d.replace("ALWNULL", "");
    assert!(parse(sql).unwrap().run(&f).error.is_some());
    assert!(run("read items; dsply %nullind(ky);").error.is_some());
}
