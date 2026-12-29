use rpgiv_rs::*;
const MAIN: &str = include_str!("../examples/driver.rpgle");
const SERVICE: &str = include_str!("../examples/service.rpgle");
fn fixture() -> Fixture {
    let mut f = Fixture::default();
    f.members.insert(
        "LAB/SRC,API".into(),
        include_str!("../examples/interface.rpgleinc").into(),
    );
    f
}
#[test]
fn assembled_and_combined() {
    let f = fixture();
    let p = link_modules(MAIN, &[SERVICE], &f.members).unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "14", "14", "7"]);
    let single = format!("{MAIN}\n{}", &SERVICE[SERVICE.find("dcl-proc").unwrap()..]);
    assert_eq!(parse_with_members(&single, &f.members).unwrap().run(&f), r);
    assert_eq!(p.run_with_limit(&f, 6).error.as_deref(), Some("step limit"));
}
#[test]
fn invalid_services() {
    let f = fixture();
    for s in [
        SERVICE.replacen(" export", "", 1),
        SERVICE.replace("nomain", "main(valid)"),
    ] {
        assert!(link_modules(MAIN, &[&s], &f.members).is_err())
    }
    assert!(link_modules(MAIN, &[SERVICE, SERVICE], &f.members).is_err());
    for s in [
        SERVICE.replace(" int(10)", " ind"),
        SERVICE.replace("total export", "other export"),
        SERVICE.replace("data likeds(packet) const", "data likeds(packet) value"),
    ] {
        assert!(
            link_modules(MAIN, &[&s], &f.members)
                .unwrap()
                .run(&f)
                .error
                .is_some()
        )
    }
}

fn data() -> Fixture {
    serde_json::from_str(include_str!("../examples/keyed.json")).unwrap()
}
fn run(code: &str) -> Report {
    parse(&format!("**free\n{code}")).unwrap().run(&data())
}
#[test]
fn boundaries() {
    let f = data();
    let fixed = include_str!("../examples/keyed-fixed.rpgle")
        .split("     C     LOOK          SETLL")
        .next()
        .unwrap();
    let source = format!(
        "{fixed}     C                   EVAL      slot = *hival\n     C     LOOK          SETGT     BINS\n     C                   READP     BINS\n     C     QTY           DSPLY\n     C                   EVAL      slot = *loval\n     C     slot          DSPLY"
    );
    let r = parse(&source).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["19", "-999"]);
    for ty in ["packed", "zoned"] {
        assert_eq!(
            r,
            run(&format!(
                "dcl-f bins keyed; dcl-s slot {ty}(3:0); slot=*hival; setgt ('A':slot) bins; readp bins; dsply qty; slot=*loval; dsply slot;"
            ))
        );
        assert_eq!(parse(&source.replace("3P 0", "3S 0")).unwrap().run(&f), r)
    }
    assert_eq!(
        run("dcl-s n packed(4:1); n=*hival; dsply n; n=*loval; dsply n;").output(),
        ["999.9", "-999.9"]
    );
    assert!(run("dcl-s n ind; n=*hival;").error.is_some());
}
#[test]
fn layout() {
    let r = run(
        "dcl-ds model qualified template extname('BINS'); end-ds; dcl-ds a likeds(model); dcl-s n like(model.num); dcl-s s char(12) inz(*all'9'); n=17; a.num=n; a.area='Z'; a.qty=89; %subst(s:2:%size(a))=a; dsply s; clear a; a=%subst(s:2:%size(a)); dsply a.qty; n=33; a.num=n; %subst(s:3:2)=%subst(a:2:2); clear a; a=%subst(s:2:%size(a)); dsply a.num;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["hex:395A017F00089F3939393939", "89", "33"]);
}
#[test]
fn loops() {
    let r = run(
        "dcl-s v int(10) dim(4); dcl-s i int(10); for i=1 to %elem(v); if i=2; iter; endif; v(i)=i; endfor; for i=4 by 2 downto 1; dsply v(i); endfor;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["4", "0"]);
    assert!(
        run("dcl-s i int(10); for i=1 to 3 by 0; endfor;")
            .error
            .is_some()
    );
}
#[test]
fn private_helpers() {
    let main = "**free\nctl-opt main(start); dcl-pr a int(10) extproc('A'); end-pr; dcl-pr b int(10) extproc('B'); end-pr; dcl-proc start; dsply a(); dsply b(); end-proc;";
    let a = "**free\nctl-opt nomain option(*srcstmt : *nodebugio); dcl-proc a export; dcl-pi *n int(10); end-pi; return helper(); end-proc; dcl-proc helper; dcl-pi *n int(10); end-pi; return 1; end-proc;";
    let b = a
        .replace("proc a export", "proc b export")
        .replace("return 1", "return 2");
    let link = |src: &str| link_modules(src, &[a, &b], &Row::new());
    let r = link(main).unwrap().run(&Fixture::default());
    assert_eq!(r.output(), ["1", "2"], "{r:?}");
    assert!(
        link(&main.replace("dsply a()", "dsply helper()"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
    assert!(link(&main.replace("'A'", "'HELPER'")).is_err());
}
#[test]
fn fractional_layout() {
    let mut f = Fixture::default();
    f.dds.push("     A          R AMOUNTS\n     A            COST           5P 2\n     A            RATE           3S 3".into());
    let r=parse("**free\ndcl-ds a qualified extname('AMOUNTS'); end-ds; dcl-s buf char(6); a.cost=-12.34; a.rate=0.051; buf=a; dsply buf; clear a; a=buf; dsply a.cost; dsply a.rate;").unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["hex:01234D303531", "-12.34", "0.051"]);
}
#[test]
fn pointer_depth() {
    let src = "**free\ndcl-s ptr pointer(*proc); dcl-pr via int(10) extproc(ptr); n int(10) value; end-pr; ptr=%paddr(count); dsply via(16); dcl-proc count export; dcl-pi *n int(10); n int(10) value; end-pi; if n=1; return 1; endif; return 1+via(n-1); end-proc;";
    let f = Fixture::default();
    let p = parse(src).unwrap();
    assert_eq!(p.run(&f).output(), ["16"]);
    assert_eq!(
        p.run_with_limit(&f, 12).error.as_deref(),
        Some("step limit")
    );
    assert_eq!(
        parse(&src.replace("via(16)", "via(17)"))
            .unwrap()
            .run(&f)
            .error
            .as_deref(),
        Some("function depth limit")
    );
}
#[test]
fn mock_response() {
    let mut f = data();
    f.calls.insert(
        "CALC".into(),
        [
            ("$1.QTY".into(), "15".into()),
            ("$RETURN".into(), "1".into()),
        ]
        .into(),
    );
    let src = "**free\ndcl-ds model qualified template extname('BINS'); end-ds; dcl-ds item likeds(model); dcl-pr adjust ind extproc('CALC'); x likeds(model); y int(10) value; end-pr; dsply adjust(item:4); dsply item.qty;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "15"]);
    assert!(
        parse(&src.replace("x likeds(model);", "x likeds(model) const;"))
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("CONST")
    );
    f.calls.get_mut("CALC").unwrap().remove("$RETURN");
    for call in [
        "callb 'CALC'(item);",
        "dcl-pr p extpgm('CALC'); x likeds(model); end-pr; p(item);",
    ] {
        let s = format!(
            "**free\ndcl-ds model qualified template extname('BINS'); end-ds; dcl-ds item likeds(model); {call} dsply item.qty;"
        );
        assert_eq!(parse(&s).unwrap().run(&f).output(), ["15"])
    }
}
#[test]
fn qualified_file() {
    let src = "dcl-f bins keyed qualified; dcl-ds received qualified extname('BINS'); end-ds; chain(n) ('A':2) bins received; dsply received.qty; dsply bins.qty; chain ('A':10) bins.binrec; dsply bins.qty; dsply received.qty;";
    let r = run(src);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7", "0", "19", "7"]);
    assert!(
        run(&src.replace("bins received", "bins received.num"))
            .error
            .is_some()
    );
}
#[test]
fn conversion_monitor() {
    let code = "dcl-s raw char(8) inz(' 0123'); dcl-s n packed(4); monitor; n=%dec(%trim(raw):4:0); dsply n; on-error; dsply 'caught'; endmon;";
    assert_eq!(run(code).output(), ["123"]);
    for bad in ["abcd", "99999", "   "] {
        assert_eq!(run(&code.replace("0123", bad)).output(), ["caught"])
    }
    assert_eq!(
        run("dsply %xlate('ab':'ba':'ababa':2);").output(),
        ["aabab"]
    );
    assert!(run("dsply %xlate('ab':'x':'abab');").error.is_some());
}
#[test]
fn sql_parameters() {
    let src = "dcl-s zone char(1) inz('A'); dcl-s n int(10); exec sql declare c cursor for select qty from bins where area=:zone; exec sql open c; zone='B'; exec sql fetch next from c into :n; dow sqlcod=0; dsply n; exec sql fetch next from c into :n; enddo; dsply sqlcode; exec sql close c; exec sql open c; exec sql fetch next from c into :n; dsply n; exec sql close c;";
    let r = run(src);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7", "19", "100", "33"]);
    for extra in ["into :x", ";exec sql commit", ";exec sql delete from bins"] {
        assert!(parse(&format!("**free\nexec sql declare c cursor for select qty from bins where area=:zone {extra};")).is_err())
    }
}
#[test]
fn fixed_interface() {
    let src = "     H NOMAIN OPTION(*SRCSTMT : *NODEBUGIO)
     Ptwice            B                   EXPORT
     Dtwice            PI            10I 0
     Dn                              10I 0 VALUE
     C                   RETURN    n * 2
     Ptwice            E";
    let main =
        "**free\ndcl-pr twice int(10) extproc('TWICE'); n int(10) value; end-pr; dsply twice(7);";
    let p = link_modules(main, &[src], &Row::new()).unwrap();
    assert_eq!(p.run(&Fixture::default()).output(), ["14"]);
    for spec in ["     IFOO", "     OBAR"] {
        assert!(parse(spec).unwrap_err().contains("cycle"))
    }
}
#[test]
fn rejects_unresolved_symbols_and_hidden_exports() {
    let code = "dcl-pr task ind extproc('TASK'); end-pr; dsply task();";
    assert!(run(code).error.unwrap().contains("TASK"));
    assert!(
        run(&format!(
            "{code} dcl-proc task; dcl-pi task ind; end-pi; return *on; end-proc;"
        ))
        .error
        .unwrap()
        .contains("EXPORT")
    );
    assert!(parse("**free\ndcl-proc task; dcl-pi other; end-pi; end-proc;").is_err());
    let r = run("dcl-s p pointer(*proc); p=%paddr(absent);");
    assert!(r.error.unwrap().contains("ABSENT"));
}
#[test]
fn local_external_structures() {
    let mut f = data();
    f.members.insert(
        "DDS:PAINT".into(),
        "     A          R HUE\n     A            COLOR          4A".into(),
    );
    let main = "**free\nctl-opt main(start); dcl-proc start; dcl-pi *n; end-pi; dcl-ds row qualified extname('PAINT'); end-ds; row.color='blue'; work(); work(); dsply row.color; end-proc;";
    let service = "**free\nctl-opt nomain; dcl-proc work export; dcl-pi *n; end-pi; dcl-ds row extname('BINS') qualified; end-ds; dcl-ds save likeds(row); row.qty+=1; save=row; dsply save.qty; end-proc;";
    let p = link_modules(main, &[service], &f.members).unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "1", "blue"]);
    assert_eq!(r, p.run(&f));
    assert!(parse("**free\nif *on; dcl-ds row extname('BINS') qualified; end-ds; endif;").is_err());
}
#[test]
fn local_extname_passed_by_reference() {
    let r = run(
        "dcl-ds model qualified template extname('BINS'); end-ds; make(); dcl-proc make; dcl-pi *n; end-pi; dcl-ds row qualified extname('BINS'); end-ds; change(row); dsply row.qty; end-proc; dcl-proc change; dcl-pi *n; a likeds(model); end-pi; a.qty=23; end-proc;",
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["23"]);
}
