//! Original synthetic RPG/400 cards, checked against independent outcomes.
use rpgiv_rs::{Effect, Fixture, Row, convert_rpg3, parse, parse_rpg3};
fn c(a: &str, op: &str, b: &str, r: &str, attrs: &str) -> String {
    format!("     C           {a:10}{op:5}{b:10}{r:6}{attrs}")
}
fn run(cards: &[String], f: &Fixture) -> rpgiv_rs::Report {
    let src = cards.join("\n");
    let p = parse_rpg3(&src).unwrap();
    let r = p.run(f);
    assert_eq!(r, parse(&convert_rpg3(&src).unwrap()).unwrap().run(f));
    r
}
#[test]
fn branches_and_first_matching_case_respect_subroutine_boundaries() {
    let mut cards = [
        c("", "Z-ADD", "1", "N", "  20"),
        c("N", "CASEQ", "1", "WORK", ""),
        c("", "CAS", "", "OTHER", ""),
        c("", "END", "", "", ""),
        c("N", "DSPLY", "", "", ""),
        c("WORK", "BEGSR", "", "", ""),
        c("N", "CABNE", "2", "NEXT", ""),
        c("", "ADD", "5", "N", ""),
        c("NEXT", "TAG", "", "", ""),
        c("", "ADD", "1", "N", "  20"),
        c("", "GOTO", "DONE", "", ""),
        c("", "ADD", "9", "N", ""),
        c("DONE", "ENDSR", "", "", ""),
        c("OTHER", "BEGSR", "", "", ""),
        c("", "ADD", "3", "N", ""),
        c("", "ENDSR", "", "", ""),
    ];
    for i in [5, 12, 13, 15] {
        cards[i].replace_range(6..8, "SR")
    }
    assert_eq!(run(&cards, &Fixture::default()).output(), ["2"]);
    cards[0] = c("", "Z-ADD", "2", "N", "  20");
    assert_eq!(run(&cards, &Fixture::default()).output(), ["5"]);
    cards[0] = c("", "GOTO", "DONE", "", "");
    assert!(parse_rpg3(&cards.join("\n")).is_err());
    let endless = [
        c("AGAIN", "TAG", "", "", ""),
        c("", "GOTO", "AGAIN", "", ""),
    ]
    .join("\n");
    assert_eq!(
        parse_rpg3(&endless)
            .unwrap()
            .run_with_limit(&Fixture::default(), 20)
            .error
            .as_deref(),
        Some("step limit")
    );
}
#[test]
fn entry_call_parameter_copy_in_out_and_handled_permission_failure() {
    let cards = [
        c("*ENTRY", "PLIST", "", "", ""),
        c("", "PARM", "", "ITEM", "  3"),
        c("", "CALL", "'TINT'", "", "       85"),
        c("ITEM", "PARM", "ITEM", "ARG", "  3"),
        c("ITEM", "DSPLY", "", "", ""),
        c("*IN85", "DSPLY", "", "", ""),
    ];
    let mut f = Fixture::default();
    f.context.insert("ENTRY:ITEM".into(), "red".into());
    f.calls
        .insert("TINT".into(), Row::from([("$1".into(), "sky".into())]));
    let r = run(&cards, &f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.effects[0],
        Effect::Call {
            name: "TINT".into(),
            args: vec!["red".into()]
        }
    );
    assert_eq!(r.output(), ["sky", "0"]);
    f.deny.push("CALL:TINT".into());
    assert_eq!(run(&cards, &f).output(), ["red", "1"]);
    f.deny.clear();
    f.calls.clear();
    assert!(
        run(&cards, &f)
            .error
            .unwrap()
            .contains("unknown external call")
    );
}
#[test]
fn indicators_continued_guards_array_transfers_and_comparisons() {
    let mut cards = [
        c("", "MOVEL", "'101'", "MASK", "  3"),
        c("", "MOVEA", "MASK", "*IN,2", ""),
        c("", "MOVEA", "*IN", "BAK", "  4"),
        c("", "SETOF", "", "", "     0204"),
        c("", "MOVEA", "BAK", "*IN", ""),
        c("", "", "", "", ""),
        c("BAK", "IFEQ", "'0101'", "", ""),
        c("", "DSPLY", "", "", ""),
        c("", "END", "", "", ""),
        c("1", "COMP", "2", "", "     111213"),
        c("*IN12", "DSPLY", "", "", ""),
    ];
    cards[5].replace_range(8..11, " 03");
    cards[6].replace_range(6..11, "OR 02");
    cards[7] = c("BAK", "DSPLY", "", "", "");
    let r = run(&cards, &Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["0101", "1"]);
    cards[0] = c("", "MOVEL", "'1x0'", "MASK", "  3");
    assert!(run(&cards, &Fixture::default()).error.is_some());
}
#[test]
fn fixed_width_arrays_padding_dates_and_named_areas() {
    let cards = [
        "     H            Y".into(),
        format!("     E{:20}{:6}{:3}{:4}{:3}", "", "@KEY", 2, 2, 2),
        c("*NAMVAR", "DEFN", "SHELF", "ZONE", "  3"),
        c("", "IN", "*NAMVAR", "", ""),
        c("*LIKE", "DEFN", "ZONE", "COPY", ""),
        c("", "MOVEL", "ZONE", "COPY", ""),
        c("", "MOVEL", "'q'", "COPY", "    P"),
        c("COPY", "CAT", "@KEY,2:1", "LABEL", "  6 P"),
        c("2", "SUBST", "LABEL:3", "CUT", "  2"),
        c("", "MOVE", "*DATE", "STAMP", "  8"),
        c("", "TIME", "", "CLOCK", "  60"),
        c("", "MOVE", "*ALL'7'", "FILL", "  3"),
        "**".into(),
        "ABCD".into(),
    ];
    let mut f = Fixture {
        date: Some("2024-03-05".into()),
        context: [
            ("DTAARA:SHELF".into(), "xyz".into()),
            ("TIME".into(), "123456".into()),
        ]
        .into(),
        ..Default::default()
    };
    f.observe = ["COPY", "LABEL", "CUT", "STAMP", "CLOCK", "FILL"]
        .map(String::from)
        .into();
    let r = run(&cards, &f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.observed.values().map(String::as_str).collect::<Vec<_>>(),
        ["123456", "q  ", "CD", "777", "q CD  ", "20240305"]
    );
}
#[test]
fn external_status_feedback_and_renamed_disk_record() {
    let cards = [
        "     FBINS    UF  E           K        DISK".into(),
        format!("     F{:46}KINFDS INFO", ""),
        "     IBINREC".into(),
        format!("     I{:14}{:32}TOTAL", "", "QTY"),
        "     ISTATS     ESDSJOBDS".into(),
        "     IINFO      E DSFILEDS".into(),
        c("", "READ", "BINS", "", ""),
        c("", "ADD", "1", "TOTAL", ""),
        c("", "UPDAT", "BINREC", "", ""),
        c("STATS", "DSPLY", "", "", ""),
        c("INFO", "DSPLY", "", "", ""),
    ];
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    for (id, k) in [("JOBDS", "LANG"), ("FILEDS", "FLAG")] {
        f.members.insert(
            format!("DDS:{id}"),
            format!("     A          R {id}\n     A            {k:10}     2A"),
        );
    }
    f.context.insert("PSDS:LANG".into(), "EN".into());
    f.feedback.insert(
        "BINS".into(),
        ["OK", "UP"]
            .map(|s| Row::from([("FLAG".into(), s.into())]))
            .into(),
    );
    let r = run(&cards, &f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["EN", "UP"]);
    assert!(
        matches!(&r.effects[0],Effect::Update{row,..} if row["QTY"]=="8" && !row.contains_key("TOTAL"))
    );
}
#[test]
fn malformed_cards_are_rejected() {
    for cards in [
        vec![c("", "MVR", "", "N", "  20")],
        vec![c("", "PARM", "", "N", "  20")],
        vec![
            c("", "Z-ADD", "0", "N", "  20"),
            c("", "ADD", "1", "N", "  30"),
        ],
        vec![c("A", "TAG", "", "", ""), c("A", "TAG", "", "", "")],
        vec![c("", "MOVEA", "A", "*IN,0", "")],
    ] {
        assert!(parse_rpg3(&cards.join("\n")).is_err());
    }
}

#[test]
fn counted_loop_guarded_else_and_program_return_inside_subroutine() {
    let mut cards = [
        c("", "Z-ADD", "0", "N", "  20"),
        c("2", "DO", "4", "I", "  20"),
        c("", "ADD", "I", "N", ""),
        c("", "ENDDO", "", "", ""),
        c("1", "IFEQ", "2", "", ""),
        c("", "ADD", "1", "N", ""),
        c("", "ELSE", "", "", ""),
        c("", "ADD", "2", "N", ""),
        c("", "END", "", "", ""),
        c("", "DO", "*HIVAL", "", ""),
        c("", "EXSR", "STOP", "", ""),
        c("", "END", "", "", ""),
        c("STOP", "BEGSR", "", "", ""),
        c("N", "DSPLY", "", "", ""),
        c("", "RETRN", "", "", ""),
        c("", "ENDSR", "", "", ""),
    ];
    cards[4].replace_range(8..11, " 55");
    let r = run(&cards, &Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["9"]);
    cards[4].replace_range(8..11, "N55");
    assert_eq!(run(&cards, &Fixture::default()).output(), ["11"]);
}
#[test]
fn permission_indicators_do_not_swallow_execution_limits() {
    let cards = [
        "     FBINS    UF  E           K        DISK".into(),
        c("", "READ", "BINS", "", ""),
        c("", "UPDAT", "BINREC", "", "       81"),
        c("*IN81", "DSPLY", "", "", ""),
    ];
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    f.deny.push("UPDATE:BINS".into());
    let r = run(&cards, &f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1"]);
    f.deny.clear();
    assert_eq!(run(&cards, &f).output(), ["0"]);
    let p = parse_rpg3(&cards.join("\n")).unwrap();
    assert_eq!(p.run_with_limit(&f, 7).error.as_deref(), Some("step limit"));
}
#[test]
fn division_remainder_uses_stored_quotient_scale() {
    let cards = [
        c("-11", "DIV", "4", "PART", "  31"),
        c("", "MVR", "", "REST", "  31"),
        c("PART", "DSPLY", "", "", ""),
        c("REST", "DSPLY", "", "", ""),
    ];
    let r = run(&cards, &Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["-2.7", "-0.2"]);
}

#[test]
fn explicit_cli_dialect_accepts_an_unmodified_extension() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_rpgiv"))
        .args(["run-rpg3", "examples/paint.rpg", "examples/paint.json"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    let r: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        r["effects"],
        serde_json::json!([{"call":{"name":"TINT","args":["red"]}},{"display":"sky"}])
    );
    assert_eq!(r["observed"]["SHADE"], "sky");
    assert_eq!(r["error"], serde_json::Value::Null);
}

#[test]
fn disk_format_and_external_structure_share_storage() {
    let f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    let cards = [
        "     FBINS    UF  E           K        DISK".into(),
        "     IBUFFER    E DSBINS".into(),
        c("", "READ", "BINREC", "", ""),
        c("BUFFER", "DSPLY", "", "", ""),
        c("", "ADD", "1", "QTY", ""),
        c("BUFFER", "DSPLY", "", "", ""),
        c("", "UPDAT", "BINREC", "", ""),
    ];
    let r = run(&cards, &f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["hex:41002F00007F", "hex:41002F00008F"]);
    assert!(matches!(r.effects.last(),Some(Effect::Update{row,..}) if row["QTY"]=="8"));
}
#[test]
fn aliases_share_cursor_and_status() {
    let f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    let p=parse("**free\ndcl-f bins keyed usage(*input); setll 'A' binrec; dsply %found(binrec); dsply %equal(bins); read binrec; dsply qty; read bins; dsply qty; chain 'Z' binrec; dsply %found(bins); read binrec; dsply %eof(binrec);").unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "1", "7", "19", "0", "1"]);
}
#[test]
fn wide_date_move_preserves_prefix_and_blank_differs_from_indicators() {
    let f = Fixture {
        date: Some("2025-06-17".into()),
        ..Default::default()
    };
    let r = run(
        &[
            "     H            Y".into(),
            c("", "MOVEL", "'ID'", "LABEL", " 10"),
            c("", "MOVE", "*DATE", "LABEL", ""),
            c("LABEL", "DSPLY", "", "", ""),
        ],
        &f,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ID20250617"]);
    let r = parse(
        "**free\ndcl-s saved char(1); if *in01 <> saved and saved <> *on; dsply 'blank'; endif;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.output(), ["blank"]);
}
#[test]
fn blank_numeric_overlay_must_be_filled_before_numeric_read() {
    let prefix = "**free\ndcl-ds label len(5); caption char(5) pos(1); leftn zoned(2:0) pos(1); rightn zoned(2:0) pos(4); end-ds; caption='  /  '; leftn=7;";
    let f = Fixture::default();
    let r = parse(&format!("{prefix} dsply rightn;")).unwrap().run(&f);
    assert_eq!(r.error.as_deref(), Some("invalid ASCII decimal"));
    let r = parse(&format!("{prefix} rightn=42; dsply caption;"))
        .unwrap()
        .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["07/42"]);
}

fn logical_files() -> Fixture {
    serde_json::from_value(serde_json::json!({
        "members":{
            "DDS:BLUE":"     A          R BLUER\n     A            TAG            2A\n     A            UNITS          3P 0\n     A          K TAG",
            "DDS:GOLD":"     A          R GOLDR\n     A            UNITS          3P 0\n     A            TAG            2A\n     A          K TAG"
        },
        "tables":{
            "BLUE":[{"TAG":"AA","UNITS":"3"},{"TAG":"BB","UNITS":"7"}],
            "GOLD":[{"TAG":"CC","UNITS":"9"},{"TAG":"DD","UNITS":"4"}]
        }
    })).unwrap()
}
const BLUE: &str = "     FBLUE    UF  E           K        DISK";
const GOLD: &str = "     FGOLD    IF  E           K        DISK";

#[test]
fn shared_disk_fields_keep_independent_positions_and_external_views() {
    for files in [[BLUE, GOLD], [GOLD, BLUE]] {
        let cards = [
            files[0].into(),
            files[1].into(),
            "     IFIRST     E DSBLUE".into(),
            "     ISECOND    E DSGOLD".into(),
            c("", "READ", "BLUER", "", ""),
            c("SECOND", "DSPLY", "", "", ""),
            c("", "READ", "GOLD", "", ""),
            c("FIRST", "DSPLY", "", "", ""),
            c("", "READ", "BLUE", "", ""),
            c("SECOND", "DSPLY", "", "", ""),
            c("", "READ", "GOLDR", "", ""),
            c("FIRST", "DSPLY", "", "", ""),
            c("", "Z-ADD", "12", "UNITS", ""),
            c("", "MOVEL", "'EE'", "TAG", ""),
            c("FIRST", "DSPLY", "", "", ""),
            c("", "ADD", "1", "UNITS", ""),
            c("SECOND", "DSPLY", "", "", ""),
        ];
        let r = run(&cards, &logical_files());
        assert_eq!(r.error, None);
        assert_eq!(
            r.output(),
            [
                "hex:003F4141",
                "hex:4343009F",
                "hex:007F4242",
                "hex:4444004F",
                "hex:4545012F",
                "hex:013F4545"
            ]
        );
    }
}
#[test]
fn renamed_disk_column_stays_separate_from_shared_key() {
    let cards = [
        BLUE.into(),
        GOLD.into(),
        "     IGOLDR".into(),
        format!("     I{:14}{:32}OTHER", "", "UNITS"),
        c("", "READ", "BLUE", "", ""),
        c("", "READ", "GOLD", "", ""),
        c("TAG", "DSPLY", "", "", ""),
        c("UNITS", "DSPLY", "", "", ""),
        c("OTHER", "DSPLY", "", "", ""),
    ];
    let r = run(&cards, &logical_files());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["CC", "3", "9"]);
}

#[test]
fn incompatible_disk_definitions_fail_even_on_empty_files() {
    for replacement in ["4P 0", "3P 1", "3S 0", "3A"] {
        let mut f = logical_files();
        f.tables.get_mut("GOLD").unwrap().clear();
        let fmt = f.members.get_mut("DDS:GOLD").unwrap();
        *fmt = fmt.replace("3P 0", replacement);
        let r = run(&[BLUE.into(), GOLD.into()], &f);
        assert_eq!(
            r.error.as_deref(),
            Some("incompatible shared field UNITS in BLUE and GOLD")
        );
    }
    let p = parse("**free\ndcl-s tag char(2); dcl-f blue keyed;").unwrap();
    assert_eq!(
        p.run(&logical_files()).error.as_deref(),
        Some("duplicate TAG")
    );
}

#[test]
fn result_columns_check_existing_disk_fields_without_resetting_them() {
    for (width, error) in [
        ("  30", None),
        ("  40", Some("incompatible result field UNITS")),
    ] {
        let cards = [
            BLUE.into(),
            GOLD.into(),
            c("", "READ", "BLUE", "", ""),
            c("", "ADD", "1", "UNITS", width),
            c("", "UPDAT", "BLUER", "", ""),
        ];
        let r = run(&cards, &logical_files());
        assert_eq!(r.error.as_deref(), error);
        if error.is_none() {
            assert!(
                matches!(r.effects.last(),Some(Effect::Update{row,..}) if row["UNITS"]=="4" && row["TAG"]=="AA")
            );
        }
    }
}

#[test]
fn external_status_and_screen_share_only_compatible_fields() {
    let cards = [
        "     FPANEL   CF  E                    WORKSTN".into(),
        "     F                                        RRN   KSFILE ROWS".into(),
        "     ISTATS     ESDSJOBDS".into(),
        c("STATS", "DSPLY", "", "", ""),
    ];
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/edit-panel.json")).unwrap();
    f.workstations.get_mut("PANEL").unwrap().events.clear();
    f.members.insert(
        "DDS:JOBDS".into(),
        "     A          R JOBREC\n     A            AREA           1A".into(),
    );
    let r = run(&cards, &f);
    assert_eq!(r.error.as_deref(), Some("missing context PSDS:AREA"));
    f.context.insert("PSDS:AREA".into(), "Z".into());
    let r = run(&cards, &f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["Z"]);
    f.members.insert(
        "DDS:JOBDS".into(),
        "     A          R JOBREC\n     A            AREA           2A".into(),
    );
    assert_eq!(
        run(&cards, &f).error.as_deref(),
        Some("incompatible shared field AREA")
    );
}
