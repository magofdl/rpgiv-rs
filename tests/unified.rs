use rpgiv_rs::{Effect, Fixture, parse};

#[test]
fn file_argument_and_sql_cursor_keep_independent_positions_after_null() {
    let f: Fixture = serde_json::from_str(r#"{
      "members":{"DDS:PARTS":"     A          R PARTR\n     A            CODE           2A"},
      "tables":{"PARTS":[{"CODE":"AA"},{"CODE":"BB"}],"LABELS":[{"K":"1","V":null},{"K":"2","V":"ok"}]}
    }"#).unwrap();
    let program = parse(
        "**free
dcl-f model template qualified extdesc('PARTS') rename(partr:item);
dcl-f stock likefile(model) extfile('PARTS');
dcl-s label char(2) inz('xx');
exec sql declare c cursor for select v from labels order by k;
exec sql open c;
take(stock);
exec sql fetch c into :label;
dsply sqlcod;
snd-msg sqlstt;
read stock.item;
dsply stock.code;
exec sql fetch next from c into :label;
dsply label;
dsply sqlstate;
exec sql close c;
dcl-proc take;
  dcl-pi *n; input likefile(model); end-pi;
  read input; dsply input.code;
end-proc;",
    )
    .unwrap();
    let r = program.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["AA", "-305", "BB", "ok", "00000"]);
    assert!(
        r.effects
            .iter()
            .any(|e| matches!(e,Effect::Message{text,..} if text=="22002"))
    );
    assert_eq!(r.diagnostic_trace, vec![(1, "SQL0305".to_string())]);
}

#[test]
fn external_table_preserves_nulls_during_blocked_reads() {
    let f:Fixture=serde_json::from_str(r#"{
      "members":{"DDS:LINES":"     A          R LINER\n     A            QTY            5P 2     ALWNULL"},
      "tables":{"STOCK":[{"QTY":null},{"QTY":"2.50"}]}
    }"#).unwrap();
    let r = parse(
        "**free
ctl-opt alwnull(*usrctl);
dcl-f lines usage(*input) extfile('STOCK') block(*yes);
read lines; dsply %nullind(qty); read lines; dsply %nullind(qty); dsply qty;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "0", "2.5"]);
}
