//! Unit-level invariants independent of the interpreter and host adapters.
use super::*;
use proptest::{prelude::*, test_runner::RngSeed};

fn config() -> ProptestConfig {
    let mut c = ProptestConfig::default();
    if std::env::var_os("PROPTEST_CASES").is_none() {
        c.cases = 1024;
    }
    if std::env::var_os("PROPTEST_RNG_SEED").is_none() {
        c.rng_seed = RngSeed::Fixed(0x525047)
    }
    c
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn every_decimal_fits_its_own_fixed_text(
        digits in prop::collection::vec(0u8..10, 1..=63),
        scale in prop_oneof![Just(63u32), Just(0), 0u32..=63],
        negative in any::<bool>(),
    ) {
        let n = digits.iter().fold(BigInt::zero(), |n,d| n * 10 + *d);
        let n = if negative { -n } else { n };
        let expected = Number::new(n, BigInt::from(10).pow(scale));
        let fixed = format_num(&expected,scale);
        let parsed = decimal(&fixed);
        prop_assert!(parsed.is_ok(), "fixed {}: {:?}", fixed, parsed);
        let Value::Num(actual) = parsed.unwrap().promote() else { unreachable!() };
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn rescaling_truncates_toward_zero_and_detects_overflow(
        coefficient in any::<i64>(),
        from in 0u32..=18,
        to in 0u32..=18,
        extra in 0u32..=18,
    ) {
        let precision = (to + extra).max(1);
        let value = Value::Small(Compact::from_parts(coefficient, from).unwrap());
        // i128 covers the full product of an i64 coefficient and 10^18.
        let expected = i128::from(coefficient) * 10i128.pow(to) / 10i128.pow(from);
        let cast = Kind::Decimal(precision, to).cast(value);
        if expected.abs() >= 10i128.pow(precision) {
            prop_assert_eq!(cast.unwrap_err(), "decimal overflow");
        } else {
            let Value::Num(actual) = cast.unwrap().promote() else { unreachable!() };
            prop_assert_eq!(actual, Number::new(expected.into(), 10i128.pow(to).into()));
        }
    }

    #[test]
    fn char_assignment_is_idempotent_and_preserves_the_fitting_prefix(
        input in "[ -~]{0,96}",
        width in 1usize..=64,
    ) {
        let ty = Kind::Char(width);
        let first = ty.cast(Value::Text(input.clone())).unwrap();
        let expected: String = input.chars().chain(std::iter::repeat(' ')).take(width).collect();
        prop_assert_eq!(first.render(), expected.as_str());
        prop_assert_eq!(ty.cast(first).unwrap().render(), expected);
    }
}

#[test]
fn scale_63_has_no_integral_digit_budget() {
    for prefix in ["0.", "-0."] {
        let text = format!("{prefix}{}1", "0".repeat(62));
        assert_eq!(decimal(&text).unwrap().render(), text);
        assert!(decimal(&format!("{text}0")).is_err());
    }
    assert!(decimal(&format!("1.{}", "0".repeat(63))).is_err());
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn packed_round_trip(
        ds in prop::collection::vec(0u8..10, 1..=63),
        scale in 0u32..=63,
        neg in any::<bool>(),
    ) {
        let p = ds.len() as u32;
        let scale = scale.min(p);
        let n = ds.iter().fold(BigInt::zero(), |a, d| a * 10 + *d);
        let n = if neg { -n } else { n };
        let raw = format_num(&Number::new(n, pow(scale)), scale);
        let bytes = layout::packed(&raw, p, scale).unwrap();
        prop_assert_eq!(bytes.len(), p as usize / 2 + 1);
        prop_assert_eq!(layout::unpacked(&bytes, p, scale).unwrap(), raw);
    }
}

#[test]
fn packed_invalid_and_signs() {
    for bytes in [[0x10, 0x0f], [0x0a, 0x0f], [0x01, 0xaf], [0x01, 0x20]] {
        assert!(layout::unpacked(&bytes, 2, 0).is_err());
    }
    assert!(layout::packed("100", 2, 0).is_err());
    assert!(layout::unpacked(&[0x0f], 2, 0).is_err());
    assert_eq!(layout::packed("0", 1, 0).unwrap(), [0x0f]);
    assert_eq!(layout::unpacked(&[0x12, 0x3c], 3, 2).unwrap(), "1.23");
    assert_eq!(layout::unpacked(&[0x12, 0x3d], 3, 2).unwrap(), "-1.23");
}
