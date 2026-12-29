use rpgiv_rs::check::*;
const SETTINGS: &str = "datfmt(*dmy) timfmt(*hms) extbinint(*yes)";
fn catalog(code: char) -> Catalog {
    let mut c = Catalog::default();
    c.add_dds(
        "SAMPLE",
        &format!(
            "     A          R RECORD
     A            PRICE         11{code} 2
     A            WIDE           9B 0
     A            SHORT          4B 0
     A            DAY             L
     A            CLOCK           T
     A            STAMP           Z"
        ),
    )
    .unwrap();
    c
}
fn scan(src: &str, c: &Catalog) -> Unit {
    check_with_object_type(
        "unit.rpgle",
        src,
        &|_: &str, _: &str| None,
        c,
        &Options::default(),
        &Target::default(),
        Some(ObjectType::Module),
    )
}
fn pair(driver: &str, service: &str, prefix: bool, code: char) -> [Unit; 2] {
    let cat = catalog(code);
    let mut a = format!("**free\nctl-opt {driver};\ndcl-f sample usage(*input);\n");
    let mut b = format!("**free\nctl-opt nomain {service};\n");
    let mut shared = String::new();
    let mut fields = String::new();
    let mut bind = String::new();
    let mut views = String::new();
    if prefix {
        b.push_str("dcl-f local extdesc('SAMPLE') rename(record:other) usropn prefix('x_');\n")
    } else {
        b.push_str("dcl-ds shape extname('SAMPLE') template end-ds;\n")
    }
    for n in ["price", "wide", "short", "day", "clock", "stamp"] {
        shared += &format!("p{n} pointer;\n");
        fields += &format!("f{n} like({n});\n");
        bind += &format!("p{n} = %addr(host.f{n});\n");
        if prefix {
            b += &format!("dcl-s {n} like(x_{n}) template;\n")
        }
        views += &format!("dcl-s v{n} like({n}) based(p{n});\n");
    }
    a += &format!(
        "dcl-ds state align export;\n{shared}end-ds;\ndcl-ds host qualified align;\n{fields}end-ds;\n{bind}return;"
    );
    b += &format!("dcl-ds state align import;\n{shared}end-ds;\n{views}");
    if prefix {
        b += "dcl-proc unused;\nopen local;\nclose local;\nend-proc;"
    }
    let mut units = [scan(&a, &cat), scan(&b, &cat)];
    check_shared_storage(&mut units);
    units
}
#[test]
fn temporal_read_crosses_boundary_without_decimal_exception() {
    let [a, b] = pair(SETTINGS, "", false, 'P');
    let links = storage_links(&a, &b);
    let find = |s: &str| links.iter().find(|v| v.slot() == s).unwrap();
    let d = find("PDAY");
    assert_eq!(
        d.layouts(),
        (
            "DATE(*DMY/) (8 bytes)".into(),
            "DATE(*ISO-) (10 bytes)".into()
        )
    );
    assert!(d.read_temporal(b"24/12/26").is_err());
    assert_eq!(d.read_temporal(b"24/12/2623:12:30").unwrap(), b"24/12/2623");
    let t = find("PCLOCK");
    assert!(!t.compatible());
    assert_eq!(t.read_temporal(b"23:12:30").unwrap(), b"23:12:30");
    assert!(find("PSTAMP").compatible());
    assert_eq!(
        b.findings
            .iter()
            .filter(|f| f.message.contains("silently"))
            .count(),
        2
    );
}
#[test]
fn binary_control_is_per_module() {
    for a in ["extbinint(*no)", "extbinint(*yes)"] {
        for b in ["extbinint(*no)", "extbinint(*yes)"] {
            let [x, y] = pair(a, b, false, 'P');
            let links = storage_links(&x, &y);
            let wide = links.iter().find(|l| l.slot() == "PWIDE").unwrap();
            assert_eq!(
                wide.layouts().0,
                if a.ends_with("yes)") {
                    "PACKED(10:0) (6 bytes)"
                } else {
                    "PACKED(9:0) (5 bytes)"
                }
            );
            assert_eq!(
                wide.layouts().1,
                if b.ends_with("yes)") {
                    "INT(10:0) (4 bytes)"
                } else {
                    "BINARY(9:0) (4 bytes)"
                }
            );
            let short = links.iter().find(|l| l.slot() == "PSHORT").unwrap();
            assert_eq!(
                short.layouts().0,
                if a.ends_with("yes)") {
                    "PACKED(5:0) (3 bytes)"
                } else {
                    "PACKED(4:0) (3 bytes)"
                }
            );
            assert_eq!(
                short.layouts().1,
                if b.ends_with("yes)") {
                    "INT(5:0) (2 bytes)"
                } else {
                    "BINARY(4:0) (2 bytes)"
                }
            );
            assert!(
                wide.transfer_numeric("123456789")
                    .unwrap_err()
                    .contains("MCH1202")
            );
            assert_eq!(y.findings.len(), 2);
        }
    }
}
#[test]
fn real_prefixed_files_share_layouts_only_when_options_match() {
    for code in ['P', 'S'] {
        for options in ["", SETTINGS, "datfmt(*iso) timfmt(*iso) extbinint(*no)"] {
            let [x, y] = pair(options, options, true, code);
            let links = storage_links(&x, &y);
            assert_eq!(links.len(), 6);
            assert!(links.iter().all(StorageLink::compatible));
            assert!(y.findings.is_empty(), "{:?}", y.findings);
            assert!(y.warnings.is_empty());
        }
    }
    let [_, y] = pair(SETTINGS, "", true, 'S');
    assert_eq!(y.findings.len(), 4);
}
#[test]
fn prototype_reference_const_value_and_return_in_both_directions() {
    for code in ['P', 'S'] {
        let c = catalog(code);
        let mut a = String::from("**free\ndcl-f sample usage(*input);\n");
        let mut b = String::from(
            "**free\nctl-opt nomain;\ndcl-ds tpl extname('SAMPLE') template end-ds;\n",
        );
        let mut api = String::new();
        let mut procs = [String::new(), String::new()];
        for (i, side) in procs.iter_mut().enumerate() {
            for (j, mode) in ["", " const", " value", "return"].iter().enumerate() {
                let name = format!("f{i}x{j}");
                let param = if j == 3 {
                    " like(price);".into()
                } else {
                    format!(";\nv like(price){mode};")
                };
                api += &format!("dcl-pr {name}{param}\nend-pr;\n");
                *side +=
                    &format!("dcl-proc {name} export;\ndcl-pi *n{param}\nend-pi;\nend-proc;\n");
            }
        }
        a += &api;
        b += &api;
        a += &procs[0];
        b += &procs[1];
        let mut units = [scan(&a, &c), scan(&b, &c)];
        check_shared_storage(&mut units);
        for (provider, consumer) in [(0, 1), (1, 0)] {
            let links = storage_links(&units[provider], &units[consumer]);
            assert_eq!(links.len(), 4);
            assert_eq!(
                units[consumer]
                    .findings
                    .iter()
                    .filter(|f| f.rule == "prototype-storage")
                    .count(),
                if code == 'S' { 4 } else { 0 }
            );
            for link in links {
                let result = link.transfer_numeric("1234567.89");
                if code == 'S' {
                    assert!(result.unwrap_err().contains("MCH1202"))
                } else {
                    assert_eq!(result.unwrap(), "1234567.89")
                }
            }
        }
    }
}
#[test]
fn native_listing_controls() {
    let c = catalog('S');
    let run = |s: &str| scan(&format!("**free\n{s}"), &c);
    let u = run("ctl-opt dftactgrp(*no) actgrp(*caller) usrprf(*user);");
    assert_eq!(
        u.findings
            .iter()
            .filter(|f| f.ibm_message == Some("RNF1324"))
            .count(),
        3
    );
    let u = run("dcl-f sample usropn;\ndcl-ds shape template;\nprice packed(11:2);\nend-ds;");
    for code in ["RNF0655", "RNF7062"] {
        assert!(
            u.findings.iter().any(|f| f.ibm_message == Some(code)),
            "{:?}",
            u.findings
        )
    }
    let u = run("dcl-f sample usropn;\nopen sample;");
    assert!(
        u.warnings
            .iter()
            .any(|w| w.ibm_message == "RNF7534" && w.severity == 10)
    );
    let u = run("dcl-f sample usage(*input);\ndcl-s cost packed(%len(price):%decpos(price));");
    assert_eq!(
        u.findings
            .iter()
            .filter(|f| f.ibm_message == Some("RNF3320"))
            .count(),
        2
    );
}

#[test]
fn copy_formats_and_guarded_control_options() {
    let src = "**free\n/copy opts\nctl-opt nomain;";
    let c = Catalog::default();
    let scan = |text: &str| {
        check_with_object_type(
            "x",
            src,
            &|_, _| {
                Some(Copy {
                    file: "opts".into(),
                    text: text.into(),
                })
            },
            &c,
            &Options::default(),
            &Target::default(),
            Some(ObjectType::Module),
        )
    };
    let fixed = "      /if defined(*CRTBNDRPG)\n     H  dftactgrp(*no)\n     H  actgrp(*caller)\n      /endif\n     H  bnddir('DEMO')";
    let u = scan(fixed);
    assert!(u.findings.is_empty() && u.incomplete.is_empty());
    assert!(!scan("dcl-s num packed(3);").findings.is_empty());
    assert!(scan("**free\ndcl-s num packed(3);").findings.is_empty());
}

use rpgiv_rs::{Fixture, link_modules};
#[test]
fn linked_temporal_overread_and_prefixed_control() {
    let mut f = Fixture {
        date: Some("2026-12-24".into()),
        ..Default::default()
    };
    f.context.insert("TIME".into(), "23:16:38".into());
    f.members.insert("DDS:EVENTS".into(),"     A          R REVENTS\n     A            DAY             L\n     A            CLOCK           T".into());
    let driver = "**free
ctl-opt datfmt(*dmy) timfmt(*hms);
dcl-f events usage(*input);
dcl-ds shared align export;
pd pointer;
pt pointer;
end-ds;
dcl-ds stamp qualified align;
d like(day);
t like(clock);
end-ds;
stamp.d=%date();
stamp.t=%time();
pd=%addr(stamp.d);
pt=%addr(stamp.t);
probe();
return;";
    let service = "**free
ctl-opt nomain datfmt(*dmy) timfmt(*hms);
dcl-ds shape extname('EVENTS') template end-ds;
dcl-ds shared align import;
pd pointer;
pt pointer;
end-ds;
dcl-s dateView like(day) based(pd);
dcl-s timeView like(clock) based(pt);
dcl-proc probe export;
dcl-pi *n;
end-pi;
dsply %size(dateView);
dsply %char(dateView);
dsply %char(timeView);
end-proc;";
    let run = |s: &str| link_modules(driver, &[s], &f.members).unwrap().run(&f);
    let r = run(service);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["10", "24/12/2623", "23:16:38"]);
    let fixed=service.replace("dcl-ds shape extname('EVENTS') template end-ds;","dcl-f meta usage(*input) usropn extdesc('EVENTS') rename(revents:renamed) prefix('m_');\ndcl-s day like(m_day) template;\ndcl-s clock like(m_clock) template;")+"\ndcl-proc unused;\nopen meta;\nclose meta;\nend-proc;";
    let r = run(&fixed);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["8", "24/12/26", "23:16:38"]);
}
#[test]
fn linked_binary_four_option_pairs() {
    let mut f = Fixture::default();
    f.members.insert(
        "DDS:PARTS".into(),
        "     A          R REC\n     A            ITEM           9B 0".into(),
    );
    for a in ["*yes", "*no"] {
        for b in ["*yes", "*no"] {
            let driver = format!(
                "**free\nctl-opt extbinint({a}); dcl-f parts usage(*input); dcl-ds state align export; p pointer; end-ds; dcl-ds host qualified align; n like(item); end-ds; host.n=0; p=%addr(host.n); fill(); dsply host.n; return;"
            );
            let service = format!(
                "**free\nctl-opt nomain extbinint({b}); dcl-ds meta extname('PARTS') template end-ds; dcl-ds state align import; p pointer; end-ds; dcl-s v like(item) based(p); dcl-proc fill export; dcl-pi *n; end-pi; v=123456789; end-proc;"
            );
            let run = |s: &str| link_modules(&driver, &[s], &f.members).unwrap().run(&f);
            assert!(run(&service).error.unwrap().starts_with("MCH1202"));
            let good = service.replace(
                "like(item)",
                if a == "*yes" {
                    "packed(10:0)"
                } else {
                    "packed(9:0)"
                },
            );
            assert_eq!(run(&good).output(), ["123456789"]);
        }
    }
}
#[test]
fn linked_prototype_and_interface_use_own_dds() {
    for code in ['S', 'P'] {
        for mode in ["", " const", " value", "return"] {
            let mut f = Fixture::default();
            f.members.insert(
                "DDS:COSTS".into(),
                format!("     A          R REC\n     A            AMT           11{code} 2"),
            );
            f.tables.insert("COSTS".into(), vec![]);
            let signature = if mode == "return" {
                " like(amt);".into()
            } else {
                format!("; v like(amt){mode};")
            };
            f.members.insert(
                "API".into(),
                format!("**free\ndcl-pr show{signature} end-pr;"),
            );
            let (call, action) = if mode == "return" {
                ("x=show(); dsply x;", "return 1234567.89;")
            } else {
                ("show(x);", "dsply v;")
            };
            let driver = format!(
                "**free\ndcl-f costs usage(*input);\n/copy api\ndcl-s x like(amt); x=1234567.89; {call} return;"
            );
            let service = format!(
                "**free\nctl-opt nomain; dcl-ds meta extname('COSTS') template end-ds;\n/copy api\ndcl-proc show export; dcl-pi *n{signature} end-pi; {action} end-proc;"
            );
            let r = link_modules(&driver, &[&service], &f.members)
                .unwrap()
                .run(&f);
            if code == 'S' {
                assert!(r.error.unwrap().contains("MCH1202"))
            } else {
                assert_eq!(r.output(), ["1234567.89"])
            }
        }
    }
}

#[test]
fn linked_fractional_views_preserve_sign_with_packed_projection() {
    let mut f = Fixture::default();
    f.members.insert(
        "DDS:METRICS".into(),
        "     A          R RECORD\n     A            AMOUNT        11S 2".into(),
    );
    f.tables.insert("METRICS".into(), vec![]);
    for (literal, expected) in [
        ("123456789.01", "123456789.01"),
        ("-123456789.01", "-123456789.01"),
        ("0", ".00"),
    ] {
        for write in [true, false] {
            let driver = format!(
                "**free
dcl-f metrics usage(*input);
dcl-ds shared align export;
p pointer;
end-ds;
dcl-s x like(amount);
p=%addr(x);
x={literal};
probe();
dsply %char(x);
return;"
            );
            let action = if write {
                format!("v={literal};")
            } else {
                "dsply %char(v);".into()
            };
            let service = format!(
                "**free
ctl-opt nomain;
dcl-ds shape extname('METRICS') template end-ds;
dcl-ds shared align import;
p pointer;
end-ds;
dcl-s v like(amount) based(p);
dcl-proc probe export;
dcl-pi *n;
end-pi;
{action}
end-proc;"
            );
            let run = |s: &str| link_modules(&driver, &[s], &f.members).unwrap().run(&f);
            assert!(run(&service).error.unwrap().contains("MCH1202"));
            let good =
                run(&service.replace("like(amount)", "packed(%len(amount):%decpos(amount))"));
            assert_eq!(good.error, None);
            assert_eq!(*good.output().last().unwrap(), expected);
        }
    }
}

#[test]
fn same_width_temporal_views_keep_the_format_and_separator() {
    for (left, right) in [("*usa", "*eur"), ("*eur", "*iso")] {
        let [a, b] = pair(
            &format!("datfmt({left}) timfmt(*hms)"),
            &format!("datfmt({right}) timfmt(*iso)"),
            true,
            'P',
        );
        let links = storage_links(&a, &b);
        for slot in ["PDAY", "PCLOCK"] {
            assert!(
                links.iter().any(|l| l.slot() == slot && !l.compatible()),
                "{slot}"
            );
            assert!(
                b.findings
                    .iter()
                    .any(|f| f.rule == "based-storage" && f.message.contains(slot))
            );
        }
    }
}

#[test]
fn explicit_temporal_formats_override_module_defaults() {
    let c = Catalog::default();
    let driver = "**free
dcl-ds state export;
 ptr pointer;
end-ds;
dcl-s day date(*usa);
ptr = %addr(day);";
    for (format, expected) in [("*usa", true), ("*eur", false), ("*iso", false)] {
        let svc = format!(
            "**free\nctl-opt nomain;\ndcl-ds state import;\n ptr pointer;\nend-ds;\ndcl-s view date({format}) based(ptr);"
        );
        let a = scan(driver, &c);
        let b = scan(&svc, &c);
        let links = storage_links(&a, &b);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].compatible(), expected);
    }
}

#[test]
fn external_temporal_formats_survive_file_overlap_and_like() {
    let mut cat = Catalog::default();
    for (file, date, time) in [("LOGS", "*ISO", "*ISO"), ("DETAIL", "*USA", "*HMS")] {
        cat.add_dds(
            file,
            &format!(
                "     A          R R{file}
     A            LOGDAY          L         DATFMT({date})
     A            LOGTIME         T         TIMFMT({time})"
            ),
        )
        .unwrap();
    }
    let main = "**free
ctl-opt datfmt(*eur);
dcl-f logs usage(*input);
dcl-ds overlayData extname('DETAIL') end-ds;
dcl-s copied like(logtime);
dcl-ds state export;
 p1 pointer;
 p2 pointer;
 p3 pointer;
end-ds;
p1 = %addr(logtime);
p2 = %addr(copied);
p3 = %addr(logday);";
    let service = "**free
ctl-opt nomain datfmt(*eur);
dcl-f logs usage(*input);
dcl-ds state import;
 p1 pointer;
 p2 pointer;
 p3 pointer;
end-ds;
dcl-s direct like(logtime) based(p1);
dcl-s indirect like(logtime) based(p2);
dcl-s calendar like(logday) based(p3);";
    let mut units = [scan(main, &cat), scan(service, &cat)];
    check_shared_storage(&mut units);
    let links = storage_links(&units[0], &units[1]);
    assert_eq!(links.len(), 3);
    for link in links {
        let (owner, view) = if link.slot() == "P3" {
            ("DATE(*USA/) (10 bytes)", "DATE(*EUR.) (10 bytes)")
        } else {
            ("TIME(*HMS:) (8 bytes)", "TIME(*ISO.) (8 bytes)")
        };
        assert_eq!(link.layouts(), (owner.into(), view.into()));
    }
    assert_eq!(
        units[1]
            .findings
            .iter()
            .filter(|f| f.rule == "based-storage")
            .count(),
        3
    );
    let same = main.replace("dcl-ds overlayData extname('DETAIL') end-ds;", "");
    assert!(
        storage_links(&scan(&same, &cat), &units[1])
            .iter()
            .all(StorageLink::compatible)
    );
}

#[test]
fn standalone_pointer_compares_external_zoned_with_prefixed_packed() {
    let cat = catalog('S');
    let host = || {
        scan(
            "**free
dcl-f sample;
dcl-ds row extname('SAMPLE') end-ds;
dcl-s addrPrice pointer export;
addrPrice = %addr(price);",
            &cat,
        )
    };
    let service = "**free
ctl-opt nomain;
dcl-f sample prefix('in_');
dcl-s addrPrice pointer import;
dcl-s view like(in_price) based(addrPrice);";
    for (name, count) in [("addrPrice", 1), ("elsewhere", 0)] {
        let mut units = [host(), scan(&service.replace("addrPrice", name), &cat)];
        check_shared_storage(&mut units);
        let risks = units[1]
            .findings
            .iter()
            .filter(|f| f.rule == "based-storage")
            .collect::<Vec<_>>();
        assert_eq!(risks.len(), count);
        if count == 1 {
            for part in ["PACKED(11:2)", "ZONED(11:2)", "MCH1202"] {
                assert!(risks[0].message.contains(part));
            }
        }
    }
}
