use rpgiv_rs::*;
fn fixture(code: char) -> Fixture {
    let mut f = Fixture::default();
    f.members.insert("DDS:STOCK".into(),format!("     A          R RSTOCK\n     A            PERSON        10A\n     A            TAG            1A\n     A            ROUTE         12A\n     A            SKU            5{code} 0\n     A          K PERSON\n     A          K TAG\n     A          K ROUTE\n     A          K SKU"));
    f.tables.insert(
        "STOCK".into(),
        vec![
            [
                ("PERSON".into(), "TESTER0001".into()),
                ("TAG".into(), "1".into()),
                ("ROUTE".into(), "TRACK0000001".into()),
                ("SKU".into(), "1".into()),
            ]
            .into(),
        ],
    );
    f
}
#[test]
fn cycle_like_width() {
    let r=parse("**free\ndcl-f stock keyed usage(*input); dcl-s key like(sku); dcl-ds shape qualified extname('STOCK') template; end-ds; dcl-s raw like(shape.sku); dsply %size(key); dsply %size(raw);").unwrap().run(&fixture('S'));
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["3", "5"]);
}
const ROOT: &str = "**free
ctl-opt debug(*yes);
dcl-f stock keyed usage(*input);
dcl-pr driver extpgm('DRIVER');
 *n char(20480);
end-pr;
dcl-pi driver;
 buf char(20480);
end-pi;
dcl-s a like(person);
dcl-s t like(tag);
dcl-s r like(route);
dcl-s key like(sku);
dcl-ds shared align export;
 pa pointer;
 pt pointer;
 pr pointer;
 pk pointer;
 pb pointer;
 hit ind;
end-ds;
dcl-pr fill end-pr;
dcl-pr lookup end-pr;
pa = %addr(a);
pt = %addr(t);
pr = %addr(r);
pk = %addr(key);
pb = %addr(buf);
fill();
*inlr = *on;
return;
dcl-proc lookup export;
dcl-pi *n;
end-pi;
chain (a:t:r:key) stock;
hit = %found(stock);
end-proc;";
const SERVICE: &str = "**free
ctl-opt nomain;
dcl-ds shape extname('STOCK') template end-ds;
dcl-s a like(person) template;
dcl-s t like(tag) template;
dcl-s r like(route) template;
dcl-s key like(sku) template;
dcl-s buf char(20480) template;
dcl-ds shared align import;
 pa pointer;
 pt pointer;
 pr pointer;
 pk pointer;
 pb pointer;
 hit ind;
end-ds;
dcl-s va like(a) based(pa);
dcl-s vt like(t) based(pt);
dcl-s vr like(r) based(pr);
dcl-s view like(key) based(pk);
dcl-s response like(buf) based(pb);
dcl-pr fill end-pr;
dcl-pr lookup end-pr;
dcl-proc fill export;
dcl-pi *n;
end-pi;
va = %subst(response:1:10);
vt = '1';
vr = %subst(response:11:12);
view = 1;
lookup();
if hit;
 %subst(response:30:2) = 'SI';
endif;
end-proc;";
#[test]
fn across_modules() {
    for (code, fix) in [('S', false), ('P', false), ('S', true), ('P', true)] {
        let mut f = fixture(code);
        f.context
            .insert("BUF".into(), "TESTER0001TRACK0000001".into());
        f.observe.push("BUF".into());
        let src = if fix {
            SERVICE.replace("like(key)", "packed(%len(key):%decpos(key))")
        } else {
            SERVICE.to_string()
        };
        let p = link_modules(ROOT, &[&src], &f.members).unwrap();
        let r = p.run(&f);
        if code == 'S' && !fix {
            assert!(
                r.error.as_deref().unwrap_or("").contains("MCH1202"),
                "{r:?}"
            );
            assert_eq!(
                ROOT.lines().nth(r.line.unwrap() - 1),
                Some("chain (a:t:r:key) stock;")
            );
            assert!(r.error.unwrap().contains("LOOKUP"));
        } else {
            assert_eq!(r.error, None);
            assert_eq!(&r.observed["BUF"][29..31], "SI");
        }
    }
}
#[test]
fn static_contracts() {
    use rpgiv_rs::check::*;
    for (code, fix) in [('P', false), ('S', true), ('S', false)] {
        let mut cat = Catalog::default();
        cat.add_dds("STOCK", &fixture(code).members["DDS:STOCK"])
            .unwrap();
        let service = if fix {
            SERVICE.replace("like(key)", "packed(%len(key):%decpos(key))")
        } else {
            SERVICE.into()
        };
        let scan = |name, text| {
            check(
                name,
                text,
                &|_: &str, _: &str| None,
                &cat,
                &Options::default(),
            )
        };
        let mut units = [scan("root.rpgle", ROOT), scan("service.rpgle", &service)];
        check_shared_storage(&mut units);
        let risks: Vec<_> = units[1]
            .findings
            .iter()
            .filter(|f| f.rule == "based-storage")
            .collect();
        if code == 'S' && !fix {
            assert_eq!(risks.len(), 1, "{units:?}");
            assert_eq!(risks[0].ibm_message, None);
            assert!(risks[0].message.contains("PACKED(5:0) (3 bytes)"));
            assert!(risks[0].message.contains("ZONED(5:0) (5 bytes)"));
        } else {
            assert!(risks.is_empty())
        }
    }
}

#[test]
fn invalid_links_and_missing_bindings_are_rejected() {
    let mut f = fixture('P');
    f.context
        .insert("BUF".into(), "TESTER0001TRACK0000001".into());
    for invalid in [
        SERVICE.replace(" pk pointer;", " pk ind;"),
        SERVICE.replace("shared align", "unrelated align"),
        SERVICE.replace("based(pk)", "based(absent)"),
    ] {
        assert!(link_modules(ROOT, &[&invalid], &f.members).is_err());
    }
    let driver = ROOT.replace("pk = %addr(key);", "");
    let p = link_modules(&driver, &[SERVICE], &f.members).unwrap();
    assert_eq!(p.run(&f).error.as_deref(), Some("unbound pointer PK"));
    assert_eq!(p.run_with_limit(&f, 4).error.as_deref(), Some("step limit"));
}
#[test]
fn equal_width_different_scale_is_still_incompatible() {
    use rpgiv_rs::check::*;
    let mut cat = Catalog::default();
    cat.add_dds("STOCK", &fixture('P').members["DDS:STOCK"])
        .unwrap();
    let svc = SERVICE.replace("like(key) based(pk)", "packed(5:2) based(pk)");
    let scan = |name, text| {
        check(
            name,
            text,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let mut units = [scan("service", &svc), scan("driver", ROOT)];
    for _ in 0..2 {
        check_shared_storage(&mut units);
        assert_eq!(
            units[0]
                .findings
                .iter()
                .filter(|f| f.rule == "based-storage")
                .count(),
            1
        );
    }
}

#[test]
fn observation_reads_current_storage_and_refuses_invalid_packed() {
    for code in ['P', 'S'] {
        let mut f = fixture(code);
        f.context
            .insert("BUF".into(), "TESTER0001TRACK0000001".into());
        f.observe = vec!["KEY".into(), "VIEW".into()];
        let service = SERVICE
            .replace("lookup();", "")
            .replace("if hit;", "if *off;");
        let report = link_modules(ROOT, &[&service], &f.members).unwrap().run(&f);
        if code == 'P' {
            assert_eq!(report.error, None);
            assert_eq!(report.observed["VIEW"], "1");
        } else {
            assert!(
                report
                    .error
                    .as_deref()
                    .is_some_and(|s| s.contains("MCH1202")),
                "{report:?}"
            );
            assert!(!report.observed.contains_key("KEY"));
        }
    }
}
