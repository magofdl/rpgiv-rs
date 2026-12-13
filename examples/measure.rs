use rpgiv_rs::*;
use std::{hint::black_box, time::Instant};
fn main() {
    let mut f: Fixture = serde_json::from_str(include_str!("fixture.json")).unwrap();
    let rows = f.tables.get_mut("STOCK").unwrap();
    *rows = rows.iter().cycle().take(1000).cloned().collect();
    let source = include_str!("rows.rpgle");
    let p = parse(source).unwrap();
    let check = p.run(&f);
    assert_eq!(check.error, None);
    assert_eq!(check.effects.len(), 2001);
    let start = Instant::now();
    for _ in 0..1000 {
        black_box(parse(black_box(source)).unwrap());
    }
    println!("parse: {:?}/program", start.elapsed() / 1000);
    let start = Instant::now();
    for _ in 0..20 {
        black_box(p.run(black_box(&f)));
    }
    let elapsed = start.elapsed();
    println!(
        "run: {:?}/1000 rows, {:.0} rows/s",
        elapsed / 20,
        20000.0 / elapsed.as_secs_f64()
    );
}
