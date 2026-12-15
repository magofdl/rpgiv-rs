//! Measure parsed RPG III programs with in-memory fixtures.
use rpgiv_rs::{Fixture, parse_rpg3};
use std::{hint::black_box, time::Instant};

fn main() {
    let keyed = include_str!("keyed.json");
    for (name, source, json, rows, effects, repetitions) in [
        (
            "indicators",
            "     C                     MOVEA*IN       MASK   99\n     C           MASK      DSPLY",
            "{}",
            0,
            1,
            5000,
        ),
        ("key", include_str!("edit-key.rpg3"), keyed, 1000, 1, 50),
        ("scan", include_str!("edit-scan.rpg3"), keyed, 1000, 667, 10),
        (
            "panel",
            include_str!("edit-panel.rpg3"),
            include_str!("edit-panel.json"),
            3,
            9,
            500,
        ),
        (
            "cycle",
            include_str!("edit-cycle.rpg3"),
            include_str!("edit-cycle.json"),
            3,
            5,
            500,
        ),
        (
            "paint",
            include_str!("paint.rpg"),
            include_str!("paint.json"),
            0,
            2,
            5000,
        ),
    ] {
        let program = parse_rpg3(source).unwrap();
        let mut fixture: Fixture = serde_json::from_str(json).unwrap();
        if rows == 1000 {
            let bins = fixture.tables.get_mut("BINS").unwrap();
            *bins = (0..rows)
                .map(|i| {
                    let mut row = bins[i % bins.len()].clone();
                    row.insert("AREA".into(), "A".into());
                    row.insert("NUM".into(), i.to_string());
                    row
                })
                .collect();
        }
        let check = program.run(&fixture);
        assert_eq!(check.error, None, "{name}");
        assert_eq!(check.effects.len(), effects, "{name}");
        assert_eq!(check, program.run(&fixture));
        let start = Instant::now();
        for _ in 0..repetitions {
            black_box(program.run(black_box(&fixture)));
        }
        println!(
            "{name} ({rows} rows, {} effects): {:?}",
            check.effects.len(),
            start.elapsed() / repetitions
        );
    }
}
