//! Split amounts three ways and remove a 17% markup, truncating to cents.
use rpgiv_rs::{Fixture, parse};
use std::{hint::black_box, time::Instant};

fn main() {
    for (divisor, expected) in [("3", "166650"), ("1.17", "427343.59")] {
        let program = parse(&format!(
            "**free
dcl-s amount packed(9:2);
dcl-s share packed(9:2);
dcl-s total packed(13:2);
dow amount < 100;
  amount = amount + 0.01;
  share = amount / {divisor};
  total = total + share;
enddo;
dsply total;"
        ))
        .unwrap();
        let fixture = Fixture::default();
        let check = program.run(&fixture);
        assert_eq!(check.error, None);
        assert_eq!(check.output(), [expected]);
        let start = Instant::now();
        for _ in 0..10 {
            black_box(program.run(black_box(&fixture)));
        }
        println!("10,000 divisions by {divisor}: {:?}", start.elapsed() / 10);
    }
}
