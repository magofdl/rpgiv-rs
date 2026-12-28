//! Calendar images observed across a linked pointer boundary.
use rpgiv_rs::{Fixture, link_modules};

fn read_date(fmt: &str, field: &str, date: &str) -> Result<Vec<String>, String> {
    let f = Fixture {
        date: Some(date.into()),
        ..Default::default()
    };
    let main = format!(
        "**free
ctl-opt datfmt({fmt});
dcl-ds shared align export;
 ptr pointer;
end-ds;
dcl-ds holder qualified align;
 day {field};
end-ds;
holder.day = %date();
ptr = %addr(holder.day);
inspectDay();
return;"
    );
    let svc = format!(
        "**free
ctl-opt nomain datfmt({fmt});
dcl-ds shared align import;
 ptr pointer;
end-ds;
dcl-s view {field} based(ptr);
dcl-proc inspectDay export;
dcl-pi *n;
end-pi;
dsply %size(view);
dsply %char(view);
end-proc;"
    );
    let r = link_modules(&main, &[&svc], &f.members)?.run(&f);
    if let Some(err) = &r.error {
        return Err(err.clone());
    }
    Ok(r.output().iter().map(|s| s.to_string()).collect())
}

#[test]
fn linked_calendar_formats_and_overrides() {
    for (fmt, want) in [
        ("*iso", "2024-02-29"),
        ("*jis", "2024-02-29"),
        ("*usa", "02/29/2024"),
        ("*eur", "29.02.2024"),
        ("*ymd", "24/02/29"),
        ("*dmy", "29/02/24"),
        ("*mdy", "02/29/24"),
    ] {
        for (option, field) in [(fmt, "date".to_string()), ("*eur", format!("date({fmt})"))] {
            assert_eq!(
                read_date(option, &field, "2024-02-29"),
                Ok(vec![want.len().to_string(), want.into()]),
                "{option} {field}"
            );
        }
    }
}
#[test]
fn two_digit_years_reject_rollover() {
    for (date, want) in [("1940-01-01", "01/01/40"), ("2039-12-31", "31/12/39")] {
        assert_eq!(read_date("*dmy", "date", date).unwrap()[1], want);
    }
    for date in ["1939-12-31", "2040-01-01"] {
        assert!(
            read_date("*dmy", "date", date)
                .unwrap_err()
                .contains("1940")
        );
        assert_eq!(read_date("*iso", "date", date).unwrap()[1], date);
    }
    assert!(read_date("*eur", "date", "2100-02-29").is_err());
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(64))]
    #[test]
    fn all_short_formats_reconstruct_the_same_calendar_day(y in 1940u32..=2039, m in 1u32..=12, d in 1u32..=28) {
        let iso=format!("{y:04}-{m:02}-{d:02}");
        for (fmt,order) in [("*ymd",[0,1,2]),("*dmy",[2,1,0]),("*mdy",[2,0,1])] {
            let output=read_date(fmt,"date",&iso).unwrap();
            let parts:Vec<u32>=output[1].split('/').map(|v|v.parse().unwrap()).collect();
            let short=parts[order[0]];
            let full=if short<40 {2000+short} else {1900+short};
            proptest::prop_assert_eq!((full,parts[order[1]],parts[order[2]]),(y,m,d));
        }
    }
}
