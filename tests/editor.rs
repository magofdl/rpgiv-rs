use rpgiv_rs::{
    Effect, Fixture, Report, convert_rpg3, convert_rpg3_with_members, parse, parse_rpg3,
    parse_rpg3_with_members,
};
const PANEL: &str = include_str!("../examples/edit-panel.rpg3");
const FREE: &str = include_str!("../examples/edit-panel.rpgle");
const EVENTS: &str = include_str!("../examples/edit-panel.json");
const CYCLE: &str = include_str!("../examples/edit-cycle.rpg3");
const DETAIL: &str = include_str!("../examples/edit-cycle.rpgle");
const EDIT: &str = include_str!("../examples/edit-cycle.json");

fn data(s: &str) -> Fixture {
    serde_json::from_str(s).unwrap()
}
fn updates(r: &Report) -> Vec<(&str, &str, &str)> {
    r.effects
        .iter()
        .filter_map(|e| {
            if let Effect::Update { file, row } = e {
                assert_eq!(file, "BINREC");
                Some((
                    row["AREA"].as_str(),
                    row["NUM"].as_str(),
                    row["QTY"].as_str(),
                ))
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn edit_sessions_match_independent_rewrites_and_ordered_results() {
    for (old, new, json, expected) in [
        (PANEL, FREE, EVENTS, vec![("A", "2", "9"), ("B", "1", "40")]),
        (CYCLE, DETAIL, EDIT, vec![("A", "2", "8")]),
    ] {
        let mut f = data(json);
        f.observe = vec![
            "*IN03".into(),
            "*INKC".into(),
            "*IN06".into(),
            "*INKF".into(),
            "*INLR".into(),
        ];
        let p = parse_rpg3(old).unwrap();
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(
            r.observed.values().map(String::as_str).collect::<Vec<_>>(),
            ["1", "0", "1", "0", "1"]
        );
        assert_eq!(updates(&r), expected);
        assert_eq!(p.run(&f), r);
        assert_eq!(parse(new).unwrap().run(&f), r);
        assert_eq!(parse(&convert_rpg3(old).unwrap()).unwrap().run(&f), r);
        assert_eq!(p.run_with_limit(&f, 3).error.as_deref(), Some("step limit"));
    }
}
#[test]
fn controller_input_permissions_and_no_extra_events() {
    let p = parse_rpg3(PANEL).unwrap();
    for (op, expected) in [
        ("EXFMT:PANEL", 0),
        ("WRITE:ROWS", 0),
        ("READC:ROWS", 0),
        ("UPDATE:BINS", 0),
    ] {
        let mut f = data(EVENTS);
        f.deny.push(op.into());
        let r = p.run(&f);
        assert_eq!(updates(&r).len(), expected);
        assert_eq!(r.error, Some(format!("permission denied {op}")));
    }
    for (a, b, msg) in [
        ("\"9\"", "\"wrong\"", "decimal"),
        ("\"3\": {", "\"4\": {", "invalid changed record"),
        ("\"QTY\": \"40\"", "\"NUM\": \"5\"", "protected"),
        ("\"F06\"", "\"F04\"", "unmapped key"),
        ("\"F06\"", "\"F03\"", "attention key"),
        (
            "\"format\": \"LIST\"",
            "\"format\": \"BAD\"",
            "expected input",
        ),
        ("SFLSIZ(100)", "SFLSIZ(2)", "invalid subfile control"),
    ] {
        let r = p.run(&data(&EVENTS.replace(a, b)));
        assert!(r.error.as_deref().unwrap().contains(msg), "{:?}", r.error);
        assert!(updates(&r).is_empty());
    }
    let mut f = data(EVENTS);
    f.workstations.get_mut("PANEL").unwrap().events.pop();
    assert!(p.run(&f).error.unwrap().contains("missing input"));
    assert!(
        parse("**free\ndcl-f panel workstn sfile(rows:rrn);")
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("unused workstation")
    );
    assert!(serde_json::from_str::<Fixture>(&EVENTS.replace("SFLDSPCTL", "UNSUPPORTED")).is_err());
}
#[test]
fn changed_rows_are_consumed_once_and_clear_discards_records() {
    let f = data(EVENTS);
    let src = "**free
    dcl-f panel workstn sfile(rows:rrn);
    dcl-s rrn int(10);
    for rrn=1 to 3; num=rrn; write rows; endfor;
    exfmt list; dsply *inkf;
    readc rows; dsply rrn; dsply qty;
    qty=11; update rows;
    readc rows; dsply rrn; dsply qty;
    readc rows; dsply %eof(panel);
    chain 1 rows; dsply qty;
    *in50=*on; write list; *in50=*off;
    chain 1 rows; dsply %found(rows);
    exfmt list; dsply *inkf;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "1", "9", "3", "40", "1", "11", "0", "0"]);
    assert!(r.effects.contains(&Effect::ClearSubfile("ROWS".into())));
    assert!(
        parse(&src.replace("write rows;", "write rows; write rows;"))
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("duplicate RRN")
    );
}
#[test]
fn primary_file_handles_empty_single_and_multiple_rows() {
    let p = parse_rpg3(CYCLE).unwrap();
    for n in 0..=3 {
        let mut f = data(EDIT);
        f.tables.get_mut("BINS").unwrap().truncate(n);
        let ws = f.workstations.get_mut("PANEL").unwrap();
        ws.events.clear();
        for _ in 0..n {
            ws.events
                .push(serde_json::from_str(r#"{"format":"EDIT","key":"ENTER"}"#).unwrap())
        }
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(updates(&r).len(), n);
        assert_eq!(r, parse(DETAIL).unwrap().run(&f));
    }
    let wrong = data(&EDIT.replace("BINREC", "OTHER"));
    assert!(
        p.run(&wrong)
            .error
            .unwrap()
            .contains("primary format mismatch")
    );
}
#[test]
fn memory_members_and_fixed_workstation() {
    let mut f = data(EDIT);
    f.members.insert("DEMO".into(), CYCLE.into());
    let card = "     C/COPY DEMO";
    assert_eq!(
        parse_rpg3_with_members(card, &f.members).unwrap().run(&f),
        parse_rpg3(CYCLE).unwrap().run(&f)
    );
    assert_eq!(
        convert_rpg3_with_members(card, &f.members).unwrap(),
        convert_rpg3(CYCLE).unwrap()
    );
    f.members.insert("DEMO".into(), card.into());
    assert!(
        parse_rpg3_with_members(card, &f.members)
            .unwrap_err()
            .contains("nesting limit")
    );
    let fixed = "     FBINS      U    E           K DISK
     FPANEL     C    E             WORKSTN
     C                   READ      BINS
     C                   EXFMT     EDIT
     C                   UPDATE    BINREC
     C                   READ      BINS
     C                   EXFMT     EDIT";
    assert_eq!(
        parse(fixed).unwrap().run(&f),
        parse(DETAIL).unwrap().run(&f)
    );
}
#[test]
fn adding_deleting_and_unlocking_keep_rows_isolated() {
    let f = data(include_str!("../examples/keyed.json"));
    let src = "**free
    dcl-f bins keyed usage(*update:*output);
    chain ('A':10) bins; qty=55; update binrec;
    area='A'; num=3; qty=21; write binrec;
    chain ('A':2) bins; delete binrec;
    setll *loval bins;
    read bins; dow not %eof(bins); dsply qty; read bins; enddo;
    chain ('A':3) bins; unlock bins;";
    let p = parse(src).unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["21", "55", "33"]);
    assert!(matches!(&r.effects[2],Effect::Delete{row,..} if row["NUM"]=="2"));
    assert_eq!(r, p.run(&f));
    let fail = parse(&format!("{src} delete binrec;")).unwrap().run(&f);
    assert_eq!(fail.error.as_deref(), Some("no updatable record"));
    for action in ["DELETE:BINS", "WRITE:BINREC", "UNLOCK:BINS"] {
        let mut denied = data(include_str!("../examples/keyed.json"));
        denied.deny.push(action.into());
        assert_eq!(
            p.run(&denied).error,
            Some(format!("permission denied {action}"))
        );
    }
}

#[test]
fn scripted_feedback_requires_a_complete_typed_row_per_operation() {
    let src = format!(
        "     FBINS    IF  E           K        DISK\n     F{:46}KINFDS STATUS\n     ISTATUS    E DSFEEDBACK\n     C                     READ BINS\n     C           CODE      DSPLY",
        ""
    );
    let program = parse_rpg3(&src).unwrap();
    let mut f = data(include_str!("../examples/keyed.json"));
    f.members.insert(
        "DDS:FEEDBACK".into(),
        "     A          R STATUSREC\n     A            CODE           3A".into(),
    );
    assert!(program.run(&f).error.unwrap().contains("scripted feedback"));
    f.feedback
        .insert("BINS".into(), vec![[("CODE".into(), "ACK".into())].into()]);
    let r = program.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ACK"]);
    f.feedback.get_mut("BINS").unwrap().clear();
    assert!(
        program
            .run(&f)
            .error
            .unwrap()
            .contains("missing INFDS event")
    );
}

#[test]
fn inspection_does_not_echo_source_and_checks_whole_program() {
    use rpgiv_rs::inspect_rpg3;
    let good = inspect_rpg3(PANEL).unwrap();
    assert!(good.parses && good.rejected_cards.is_empty());
    let bad = inspect_rpg3("     C                     ERRORPRIVATE\n     E\n**\nPRIVATE").unwrap();
    assert!(!bad.parses);
    assert_eq!(bad.first_rejected_card, Some(1));
    assert_eq!(bad.rejected_cards["compile_time_data"], 2);
    assert!(!serde_json::to_string(&bad).unwrap().contains("PRIVATE"));
    assert!(
        !inspect_rpg3("     C           1         IFEQ 1")
            .unwrap()
            .parses
    );
}

#[test]
fn local_aliases_condition_continuations_and_partial_moves() {
    let src = "     H/TITLE Synthetic
     H            Y
      /EJECT
     C                     MOVEL'abcd'    CAFÉ    4
     C                     MOVEL'xy'      CAFÉ
     C                     MOVE 'z'       CAFÉ
     C           CAFÉ      IFEQ 'xycz'
     C           4         ANDGT3
     C           CAFÉ      DSPLY
     C                     END";
    let p = parse_rpg3(src).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["xycz"]);
    assert!(convert_rpg3(&src.replace("ANDGT", "ANDLT")).is_ok());
    assert!(parse_rpg3(&src.replace("MOVEL'xy'", "MOVEL'éx'")).is_err());
}

#[test]
fn positional_views_share_storage_and_reject_invalid_decimal_atomically() {
    let field = |start, end, d: &str, name| format!("     I{:37}{start:>4}{end:>4}{d:1}{name}", "");
    let old = format!(
        "     IBOX         DS\n{}\n{}\n{}\n     C                     MOVEL'AB'      LABEL\n     C                     Z-ADD12.5      QTY\n     C           BOX       DSPLY\n     C           TAIL      DSPLY",
        field(1, 2, "", "LABEL"),
        field(3, 6, "1", "QTY"),
        field(4, 6, "", "TAIL")
    );
    let r = parse_rpg3(&old).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["AB0125", "125"]);
    let free = convert_rpg3(&old).unwrap();
    let f = Fixture {
        observe: vec!["BOX".into()],
        ..Default::default()
    };
    let r = parse(&format!("{free} tail='bad';")).unwrap().run(&f);
    assert_eq!(r.error.as_deref(), Some("invalid ASCII decimal"));
    assert_eq!(r.observed["BOX"], "AB0125");
}
#[test]
fn alternate_character_arrays_load_at_startup() {
    let legacy = format!(
        "     E{:20}{:6}{:3}{:4}{:3}   {:6}{:3}\n**\nAred\nBtan",
        "", "KEYS", 1, 2, 1, "NAMES", 3
    );
    let free = convert_rpg3(&legacy).unwrap();
    let r = parse(&format!("{free} dsply keys(2); dsply names(1);"))
        .unwrap()
        .run(&Fixture::default());
    assert_eq!(r.output(), ["B", "red"]);
    assert!(parse_rpg3(&format!("{legacy}\nCxyz")).is_err());
}
