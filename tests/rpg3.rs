use rpgiv_rs::{Effect, Fixture, convert_rpg3, parse, parse_rpg3};
use std::process::Command;

const KEY: &str = include_str!("../examples/edit-key.rpg3");
const SCAN: &str = include_str!("../examples/edit-scan.rpg3");
fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../examples/keyed.json")).unwrap()
}

#[test]
fn compare_handwritten_rewrites_and_check_every_update() {
    for (old, new, count) in [
        (KEY, include_str!("../examples/edit-key.rpgle"), 1),
        (SCAN, include_str!("../examples/edit-scan.rpgle"), 2),
    ] {
        let legacy = parse_rpg3(old).unwrap();
        let rewrite = parse(new).unwrap();
        let draft = parse(&convert_rpg3(old).unwrap()).unwrap();
        for n in 0..=3 {
            let mut f = fixture();
            f.tables.get_mut("BINS").unwrap().truncate(n);
            let actual = legacy.run(&f);
            assert_eq!(actual.error, None);
            assert_eq!(actual, rewrite.run(&f));
            assert_eq!(actual, draft.run(&f));
            let expected: Vec<_> = [("2", "8"), ("10", "20")]
                .into_iter()
                .take(n.min(count))
                .map(|(num, qty)| Effect::Update {
                    file: "BINREC".into(),
                    row: [("AREA", "A"), ("NUM", num), ("QTY", qty)]
                        .map(|(k, v)| (k.into(), v.into()))
                        .into(),
                })
                .collect();
            assert_eq!(actual.effects, expected);
        }
    }
}

#[test]
fn permission_failure_maps_back_to_original_card_and_mutations_differ() {
    let p = parse_rpg3(KEY).unwrap();
    let mut f = fixture();
    let changed = parse_rpg3(&KEY.replace("ADD  1", "ADD  2")).unwrap();
    assert_eq!(p.run(&f).first_effect_difference(&changed.run(&f)), Some(1));
    f.deny.push("UPDATE:BINS".into());
    let report = p.run(&f);
    assert_eq!(
        report.error.as_deref(),
        Some("permission denied UPDATE:BINS")
    );
    assert_eq!(report.line, Some(9));
    assert!(report.effects.is_empty());
}

#[test]
fn limits_comments_guards_and_subroutines() {
    let src = "     C* example
     C                     SETON                     0102
     C   01 02N03          EXSR STEP
     C           TOTAL     DSPLY
     C                     SETOF                     01
     C   01                EXSR STEP
     C           TOTAL     DSPLY
     C           STEP      BEGSR
     C                     ADD  1.25      TOTAL   52
     C                     ENDSR";
    let p = parse_rpg3(src).unwrap();
    assert_eq!(p.run(&fixture()).output(), ["1.25", "1.25"]);
    let loop_src = "     C           1         DOWEQ1\n     C                     END";
    let r = parse_rpg3(loop_src).unwrap().run_with_limit(&fixture(), 12);
    assert!(r.error.unwrap().contains("step limit"));
    assert!(parse_rpg3(&" ".repeat(1_000_001)).is_err());
}

#[test]
fn reject_unsupported_cards_instead_of_skipping_them() {
    for src in [
        KEY.replace("DISK", "WORKSTN"),
        KEY.replace("UPDAT", "EXFMT"),
        KEY.replace("UF  E", "UP  E"),
        KEY.replace("N90", "N00"),
        KEY.replace("MOVEL'A'", "MOVEL'AB'"),
        KEY.replace("ADD  1         QTY", "ADD  1         QTY       H"),
        KEY.replace("LOOK      KLIST", "LOOK      DELETE"),
        "     I            FIELD".into(),
        "     C                     KFLD           FIELD".into(),
        "     C                     END".into(),
        "     C                     Z-ADD1         TOTAL   30\t".into(),
    ] {
        assert!(parse_rpg3(&src).is_err(), "{src}");
    }
}

#[test]
fn cli_dialect_is_explicit_and_conversion_emits_only_source() {
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_rpgiv"))
            .args(args)
            .output()
            .unwrap()
    };
    let draft = cli(&["convert-rpg3", "examples/edit-key.rpg3"]);
    assert!(draft.status.success());
    assert_eq!(
        String::from_utf8(draft.stdout).unwrap(),
        convert_rpg3(KEY).unwrap()
    );
    let diff = cli(&[
        "diff",
        "examples/edit-scan.rpg3",
        "examples/edit-scan.rpgle",
        "examples/keyed.json",
    ]);
    assert!(diff.status.success());
    let json: serde_json::Value = serde_json::from_slice(&diff.stdout).unwrap();
    assert_eq!(json["equal"], true);
    assert_eq!(json["left"]["effects"].as_array().unwrap().len(), 2);
    let invalid = cli(&["convert-rpg3", "examples/price.rpgle"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
}
