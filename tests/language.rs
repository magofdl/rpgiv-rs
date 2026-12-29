use rpgiv_rs::{Fixture, Report, parse, parse_rpg3};
fn run(src: &str) -> Report {
    let r = parse(&format!("**free\n{src}"))
        .unwrap()
        .run(&Fixture::default());
    assert_eq!(r.error, None, "{src}");
    r
}
#[test]
fn tables() {
    for (suffix, key, expected) in [
        ("", "CC", "CC03"),
        ("ne", "AA", "BB02"),
        ("lt", "CC", "BB02"),
        ("le", "BB", "BB02"),
        ("gt", "AA", "BB02"),
        ("ge", "BC", "CC03"),
    ] {
        let src = format!(
            "dcl-s tabkey char(2) dim(3) ascend ctdata perrcd(2);
 dcl-s tabval char(2) dim(3) alt(tabkey);
 if %tlookup{suffix}('{key}':tabkey:tabval); dsply (tabkey+tabval); endif;
 if not %tlookup('XX':tabkey:tabval); dsply (tabkey+tabval); endif;
**CTDATA tabkey
AA01BB02
CC03"
        );
        assert_eq!(run(&src).output(), [expected, expected]);
    }
}
#[test]
fn data_errors() {
    for s in [
        "dcl-s a char(1) dim(2) ctdata;",
        "dcl-s a char(1) dim(1) ctdata;\n**CTDATA a\nAB",
        "dcl-s a char(1) dim(2) ascend ctdata;\n**CTDATA a\nB\nA",
        "dcl-s a char(1) dim(1) alt(b);",
        "dcl-s a char(1) dim(1) ctdata;\n**CTDATA a\nX\n**CTDATA A\nX",
    ] {
        assert!(parse(&format!("**free\n{s}")).is_err(), "{s}")
    }
    assert_eq!(
        run("dcl-s a char(3) dim(1) ctdata; dsply a(1);\n**CTDATA a\n';*").output(),
        ["';*"]
    );
}
#[test]
fn views() {
    let r = run(
        "dcl-ds image len(6); base char(6) pos(1); head char(2) overlay(base); tail char(4) overlay(base:*next); alias char(2) samepos(tail); end-ds; base='ABCDEF'; alias='xy'; dsply base; dsply tail;",
    );
    assert_eq!(r.output(), ["ABxyEF", "xyEF"]);
}
#[test]
fn varying() {
    assert_eq!(run("dcl-s text char(9) varying inz('abc'); dsply %len(text); text='hello'; dsply %len(text);").output(),["3","5"]);
}
#[test]
fn total() {
    let cards = format!(
        "     E{:20}{:6}{:3}{:4}{:3} 1\n     C           {:10}XFOOT{:10}{:6}  51\n**\n012034056",
        "", "NUMS", 3, 3, 3, "", "NUMS", "TOTAL"
    );
    let r = parse_rpg3(&cards).unwrap().run(&Fixture {
        observe: vec!["TOTAL".into()],
        ..Default::default()
    });
    assert_eq!(r.error, None);
    assert_eq!(r.observed["TOTAL"], "10.2");
}

#[test]
fn persistent() {
    let src = "nextval(); nextval(); dcl-proc nextval; dcl-s x int(10) static inz(8); x+=1; dsply x; end-proc;";
    let p = parse(&format!("**free\n{src}")).unwrap();
    for _ in 0..2 {
        assert_eq!(p.run(&Fixture::default()).output(), ["9", "10"])
    }
    assert!(parse("**free\ndcl-s x int(10) static;").is_err());
}
#[test]
fn adjusted() {
    assert_eq!(run("show(' ab ':' xyz '); dcl-proc show; dcl-pi *n; a char(5) const options(*trim:*rightadj); b varchar(8) value options(*trim); end-pi; dsply ('['+a+']'); dsply %len(b); end-proc;").output(),["[   ab]","3"]);
    assert!(
        parse("**free\ndcl-proc bad; dcl-pi *n; a char(3) options(*trim); end-pi; end-proc;")
            .is_err()
    );
}

#[test]
fn strings() {
    let r = run(
        "show(' hi ':-27); dcl-proc show; dcl-pi *n; a pointer value options(*string:*trim); b pointer value options(*convert); end-pi; dsply %str(a); dsply %str(b); end-proc;",
    );
    assert_eq!(r.output(), ["hi", "-27"]);
    let p=parse("**free\ndcl-s saved pointer; show('hi'); dsply %str(saved); dcl-proc show; dcl-pi *n; a pointer value options(*string); end-pi; saved=a; end-proc;").unwrap();
    assert!(
        p.run(&Fixture::default())
            .error
            .unwrap()
            .contains("released pointer")
    );
}
#[test]
fn nesting() {
    let members = [
        ("A".into(), "/include B".into()),
        ("B".into(), "dsply 'ok';".into()),
    ]
    .into();
    let src = "**free\nctl-opt copynest(2);\n/copy A";
    assert_eq!(
        rpgiv_rs::parse_with_members(src, &members)
            .unwrap()
            .run(&Fixture::default())
            .output(),
        ["ok"]
    );
    for n in ["0", "1", "17"] {
        assert!(rpgiv_rs::parse_with_members(&src.replace('2', n), &members).is_err())
    }
}

#[test]
fn unsigned() {
    for (precision, width, max) in [
        (3, 1, 255u64),
        (5, 2, 65535),
        (10, 4, u32::MAX.into()),
        (20, 8, u64::MAX),
    ] {
        let src = format!(
            "dcl-s n uns({precision}); n=*hival; dsply n; dsply %size(n); n=*loval; dsply n;"
        );
        assert_eq!(
            run(&src).output(),
            [max.to_string(), width.to_string(), "0".to_string()]
        );
        for bad in [-1, max as i128 + 1] {
            assert!(
                parse(&format!("**free\ndcl-s n uns({precision}); n={bad};"))
                    .unwrap()
                    .run(&Fixture::default())
                    .error
                    .is_some()
            );
        }
    }
    assert_eq!(run("dcl-ds buf len(2); n uns(5) pos(1); raw char(2) samepos(n); end-ds; raw='AB'; dsply n; n=17220; dsply raw;").output(),["16706","CD"]);
}

#[test]
fn legacy_lookup() {
    let src = format!(
        "     E{:20}{:6}{:3}{:4}{:3}   {:6}{:3}\n     C           {:10}LOKUP{:10}{:6}         20\n     C           {:10}DSPLY\n     C           {:10}DSPLY\n**\nA1B2C3",
        "", "TABK", 3, 3, 1, "TABV", 1, "'B'", "TABK", "TABV", "*IN20", "TABV"
    );
    let r = parse_rpg3(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1", "2"]);
}
#[test]
fn branch() {
    for (n, result) in [(2, "1"), (4, "0")] {
        let src = format!(
            "     C     {n:<14}{:10}{:14}{:21}414243\n     C     {:14}{:10}\n     C     {:14}{:10}\n     C     {:14}{:10}",
            "CAB", "3", "DONE", "'skip'", "DSPLY", "DONE", "TAG", "*IN42", "DSPLY"
        );
        let r = parse(&src).unwrap().run(&Fixture::default());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [result]);
    }
}
proptest::proptest! {
 #[test]
 fn unsigned_image(n in proptest::prelude::any::<u16>()){
 let [a,b]=n.to_be_bytes();
 let r=run(&format!("dcl-ds buf len(2); n uns(5) pos(1); hi uns(3) pos(1); lo uns(3) pos(2); end-ds; n={n}; dsply hi; dsply lo;"));
 proptest::prop_assert_eq!(r.output(),[a.to_string(),b.to_string()]);
 }
}

#[test]
fn documented_table() {
    let src = include_str!("../compatibility/README.md")
        .split("```rpgle\n")
        .find(|s| s.starts_with("**free\ndcl-s tabkey "))
        .unwrap()
        .split_once("```")
        .unwrap()
        .0;
    assert_eq!(
        parse(src).unwrap().run(&Fixture::default()).output(),
        ["03"]
    );
}
#[test]
fn invalid_views_and_tables() {
    for bad in [
        "dcl-ds buf len(2); a char(2) pos(1); b char(2) overlay(a:2); end-ds;",
        "dcl-ds buf len(2); a char(2) samepos(missing); end-ds;",
        "dcl-s n uns(4);",
        "dcl-proc p; dcl-s tablocal char(2) dim(2); end-proc;",
    ] {
        assert!(parse(&format!("**free\n{bad}")).is_err(), "{bad}")
    }
    let p=parse("**free\ndcl-s tabone char(1) dim(1); dcl-s tabtwo char(1) dim(2); dsply %tlookup(' ':tabone:tabtwo);").unwrap();
    assert!(
        p.run(&Fixture::default())
            .error
            .unwrap()
            .contains("alternate table")
    );
}

#[test]
fn occurrences() {
    let src = "dcl-ds rec len(3) occurs(2); tag char(3) pos(1); end-ds; tag='one'; %occur(rec)=2; tag='two'; monitor; %occur(rec)=3; on-error; dsply %occur(rec); endmon; dsply tag; %occur(rec)=1; dsply tag; dsply %elem(rec);";
    assert_eq!(run(src).output(), ["2", "two", "one", "2"]);
    assert!(parse("**free\ndcl-ds r len(3) occurs(0); t char(3) pos(1); end-ds;").is_err());
}
#[test]
fn fixed_occurrence() {
    let src = format!(
        "      /free\n       dcl-ds rec len(3) occurs(2); tag char(3) pos(1); end-ds;\n       dcl-s n int(10); tag='one';\n      /end-free\n     C     {:14}{:10}{:14}N\n      /free\n       dsply n; tag='two'; %occur(rec)=1; dsply tag;\n      /end-free",
        "2", "OCCUR", "REC"
    );
    let r = parse(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2", "one"]);
}
#[test]
fn old_occurrence() {
    let src = format!(
        "     I{:12}DS{:23}{:4}{:4}\n     I{:37}{:4}{:4} TAG\n     C           {:10}OCUR {:10}{:6}  30\n     C           {:10}DSPLY",
        "REC", "", 2, 3, "", 1, 3, "2", "REC", "N", "N"
    );
    let r = parse_rpg3(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2"]);
}

#[test]
fn exception() {
    for (src, result) in [
        ("dsply %subst('a':2:1);", "bounds"),
        ("dsply (1/0);", "other"),
        ("dsply 'normal';", "normal"),
    ] {
        let p=parse(&format!("**free\nmonitor; {src} on-excp 'RNX0100'; dsply 'bounds'; on-error; dsply 'other'; endmon;")).unwrap();
        let mut c = p.coverage();
        let r = c.run(&Fixture::default());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [result]);
        assert_eq!(
            c.report().branches[0].true_hits,
            u64::from(result != "normal")
        );
    }
    let p = parse("**free\nmonitor; dsply (1/0); on-excp 'RNX0112'; dsply 'bad'; endmon;").unwrap();
    assert!(p.run(&Fixture::default()).error.is_some());
}
#[test]
fn procptr() {
    let src = format!(
        "     D{:17}S{:15}*   PROCPTR\n      /free\n       dcl-pr via int(10) extproc(p); end-pr; p=%paddr(num); dsply via();\n       dcl-proc num export; dcl-pi *n int(10); end-pi; return 7; end-proc;\n      /end-free",
        "P", ""
    );
    let r = parse(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7"]);
}

fn calendar(source: &str) -> Vec<String> {
    let f = Fixture {
        date: Some("2028-02-29".into()),
        context: [("TIME".into(), "19:23:59".into())].into(),
        ..Default::default()
    };
    let r = parse(source).unwrap().run(&f);
    assert_eq!(r.error, None);
    r.output().into_iter().map(String::from).collect()
}
#[test]
fn defaults() {
    let s = "**free
ctl-opt datfmt(*iso) timfmt(*iso);
/set datfmt(*dmy) timfmt(*hms)
dcl-s a date;
dcl-s b time;
/set datfmt(*usa)
dcl-s c date;
/restore datfmt
dcl-s d date;
/restore timfmt datfmt
dcl-s e date;
dcl-s f time;
a=%date(); b=%time(); c=%date(); d=%date(); e=%date(); f=%time();
dsply a; dsply b; dsply c; dsply d; dsply e; dsply f;";
    assert_eq!(
        calendar(s),
        [
            "29/02/28",
            "19:23:59",
            "02/29/2028",
            "29/02/28",
            "2028-02-29",
            "19.23.59"
        ]
    );
    for bad in [
        "/restore datfmt",
        "/set timfmt(*dmy)",
        "/set datfmt(*usa) datfmt(*dmy)",
    ] {
        assert!(parse(&format!("**free\n{bad}")).is_err())
    }
}
#[test]
fn temporal_cards() {
    let s = format!(
        "     D{:17}S{:15}D   DATFMT(*EUR)\n     D{:17}S{:15}T   TIMFMT(*HMS)\n      /free\n       day=%date(); clock=%time(); dsply day; dsply clock;\n      /end-free",
        "DAY", "", "CLOCK", ""
    );
    assert_eq!(calendar(&s), ["29.02.2028", "19:23:59"]);
}

#[test]
fn messages() {
    use rpgiv_rs::Effect;
    let r = run(
        "snd-msg 'start'; monitor; snd-msg *escape 'stop'; dsply 'skipped'; on-excp 'CPF9898'; snd-msg *info 'recovered'; endmon;",
    );
    assert_eq!(
        r.effects,
        vec![
            Effect::Message {
                escape: false,
                text: "start".into()
            },
            Effect::Message {
                escape: true,
                text: "stop".into()
            },
            Effect::Message {
                escape: false,
                text: "recovered".into()
            }
        ]
    );
    let r = parse("**free\nsnd-msg *escape 'halt'; dsply 'bad';")
        .unwrap()
        .run(&Fixture::default());
    assert!(r.error.unwrap().contains("CPF9898"));
}
#[test]
fn dumps() {
    use rpgiv_rs::Effect;
    let f = Fixture {
        observe: vec!["N".into()],
        ..Default::default()
    };
    for (debug, count) in [("*no", 1), ("*yes", 2)] {
        let p=parse(&format!("**free\nctl-opt debug({debug}); dcl-s n int(10) inz(1); dcl-s hidden char(1); dump; n=2; dump(a); n=3;")).unwrap();
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.effects.len(), count);
        assert_eq!(
            r.effects[count - 1],
            Effect::Dump([("N".into(), "2".into())].into())
        );
        assert_eq!(r.observed["N"], "3");
    }
}
#[test]
fn legacy_dump() {
    let src = format!(
        "     C           {:10}Z-ADD{:10}{:6}  30\n     C           {:10}DUMP",
        "", "5", "N", ""
    );
    assert!(
        parse_rpg3(&src)
            .unwrap()
            .run(&Fixture::default())
            .effects
            .is_empty()
    );
    let r = parse_rpg3(&format!("     H        1\n{src}"))
        .unwrap()
        .run(&Fixture {
            observe: vec!["N".into()],
            ..Default::default()
        });
    assert_eq!(
        r.effects,
        [rpgiv_rs::Effect::Dump([("N".into(), "5".into())].into())]
    );
}
#[test]
fn template_keywords() {
    use rpgiv_rs::check::{Catalog, Options, check};
    let resolve = |_: &str, _: &str| None;
    for keyword in [
        "DEVID(dev)",
        "EXTIND(*in01)",
        "INDDS(flags)",
        "INFSR(recover)",
        "OFLIND(*in02)",
        "PLIST(params)",
        "PRTCTL(ctrl)",
        "RECNO(rrn)",
        "SAVEDS(saved)",
        "SAVEIND(1)",
        "SLN(1)",
    ] {
        let u = check(
            "test.rpgle",
            &format!("**free\ndcl-f stock template {keyword};"),
            &resolve,
            &Catalog::default(),
            &Options::default(),
        );
        assert!(
            u.findings.iter().any(|x| x.rule == "template-file-keyword"
                && x.message.contains(keyword.split('(').next().unwrap())),
            "{keyword}"
        );
    }
}
