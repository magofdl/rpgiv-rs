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

fn bad_controls(src: &str) -> Vec<String> {
    use rpgiv_rs::check::{Catalog, Options, check};
    let u = check(
        "controls.rpgle",
        src,
        &|_: &str, _: &str| None,
        &Catalog::default(),
        &Options::default(),
    );
    u.findings
        .into_iter()
        .filter(|x| x.rule == "control-operand")
        .map(|x| x.message)
        .collect()
}
#[test]
fn control_operands() {
    for (key, good, bad) in [
        ("ALLOC", "*TERASPACE", "*MIXED"),
        ("ALTSEQ", "*EXT", "*JOB"),
        ("ALWNULL", "*USRCTL", "*YES"),
        ("ALWUPD", "*NO", "*ALWAYS"),
        ("AUT", "*USE", "*YES"),
        ("BNDDIR", "'LIB/A':'LIB/B'", "1"),
        ("CCSID", "*EXACT", "*EXACT:555"),
        ("CCSID", "*CHAR:*UTF8", "*UCS2:*UTF8"),
        ("CCSIDCVT", "*LIST", "*NO"),
        ("CHARCOUNT", "*NATURAL", "*UTF8"),
        ("CHARCOUNTTYPES", "*UTF8:*UTF16", "*NATURAL"),
        ("COPYRIGHT", "'Example'", "*NO"),
        ("CVTOPT", "*NOGRAPHIC:*VARCHAR", "*VARCHAR:*NOVARCHAR"),
        ("DATEDIT", "*DMY/", "*USA"),
        ("DATEYY", "*WARN", "*NO"),
        ("DCLOPT", "*NOCHGDSLEN", "*YES"),
        ("DECPREC", "63", "64"),
        ("DFTNAME", "TESTMOD", "123"),
        ("ENBPFRCOL", "*PEP", "*DEBUG"),
        ("FIXNBR", "*ZONED:*NOINPUTPACKED", "*ZONED:*NOZONED"),
        ("FLTDIV", "*YES", "*FLOAT"),
        ("FORMSALIGN", "*YES", "*RIGHT"),
        ("FTRANS", "*SRC", "*YES"),
        ("GENLVL", "20", "21"),
        ("INDENT", "'..'", "'...'"),
        ("INTPREC", "20", "21"),
        ("LANGID", "*JOB", "*HEX"),
        ("OPENOPT", "*INZOFL:*NOCVTDATA", "*CVTDATA:*NOCVTDATA"),
        ("OPTIMIZE", "*BASIC", "*YES"),
        ("PGMINFO", "*PCML:*MODULE:*V8", "*PCML:*V7:*V8"),
        ("PRFDTA", "*COL", "*NO"),
        ("REQPREXP", "*REQUIRE", "*YES"),
        ("SRTSEQ", "*LANGIDSHR", "*NO"),
        ("STGMDL", "*SNGLVL", "*ALL"),
        ("TEXT", "'description'", "*YES"),
        ("THREAD", "*SERIALIZE", "*YES"),
        ("TRUNCNBR", "*NO", "*NONE"),
        ("VALIDATE", "*NODATETIME", "*DATE"),
    ] {
        for (p, s) in [("**free\nctl-opt ", ";"), ("     H ", "")] {
            let ok = format!("{p}{key}({good}){s}");
            let err = format!("{p}{key}({bad}){s}");
            assert!(bad_controls(&ok).is_empty(), "{ok}");
            assert_eq!(
                bad_controls(&err),
                [format!("Invalid control operand for {key}.")],
                "{err}"
            );
        }
    }
}
#[test]
fn control_bounds() {
    for (key, width) in [("COPYRIGHT", 256), ("TEXT", 50)] {
        for extra in 0..2 {
            let src = format!("**free\nctl-opt {key}('{}');", "a".repeat(width + extra));
            assert_eq!(bad_controls(&src).len(), extra);
        }
    }
    assert_eq!(
        bad_controls("**free\nctl-opt genlvl(35) intprec(2) text('genlvl(55)');").len(),
        2
    );
}

fn keyword_issues(source: &str) -> Vec<&'static str> {
    use rpgiv_rs::check::{Catalog, Options, check};
    check(
        "keywords.rpgle",
        &format!("**free\n{source}"),
        &|_: &str, _: &str| None,
        &Catalog::default(),
        &Options::default(),
    )
    .findings
    .into_iter()
    .filter(|x| {
        matches!(
            x.rule,
            "keyword-operand" | "format-selection" | "form-overflow"
        )
    })
    .map(|x| x.rule)
    .collect()
}
fn pair(prefix: &str, good: &str, bad: &str, suffix: &str) {
    assert!(
        keyword_issues(&format!("{prefix} {good};{suffix}")).is_empty(),
        "{good}"
    );
    assert_eq!(
        keyword_issues(&format!("{prefix} {bad};{suffix}")),
        ["keyword-operand"],
        "{bad}"
    );
}
#[test]
fn file_keywords() {
    for (good, bad) in [
        ("alias", "alias(*yes)"),
        ("datfmt(*ymd)", "datfmt(*hms)"),
        ("timfmt(*hms)", "timfmt(*ymd)"),
        ("block(*yes)", "block(*none)"),
        ("charcount(*natural)", "charcount(*ascii)"),
        ("data(*cvt)", "data(*none)"),
        ("extmbr('*FIRST')", "extmbr(*first)"),
        ("printer(132) formlen(255)", "printer(132) formlen(256)"),
        ("printer(132) formofl(40)", "printer(132) formofl(0)"),
        ("handler('READIO')", "handler(4)"),
        ("ignore(red:blue)", "ignore(red:3)"),
        ("include(red)", "include(red:)"),
        ("keyloc(1)", "keyloc(32767)"),
        ("workstn maxdev(*file)", "workstn maxdev(*yes)"),
        ("pass(*noind)", "pass(*no)"),
        ("special(5) pgmname(worker)", "special(5) pgmname(8)"),
        ("rafdata(datafile)", "rafdata(7)"),
        ("seq(32766)", "seq(32767)"),
        ("special(99999)", "special(100000)"),
        ("static", "static(*yes)"),
    ] {
        pair("dcl-f sample", good, bad, "");
    }
    assert_eq!(
        keyword_issues("dcl-f stock include(one) ignore(two);"),
        ["format-selection"]
    );
    assert_eq!(
        keyword_issues("dcl-f report printer(80) formlen(45) formofl(46);"),
        ["form-overflow"]
    );
    assert!(keyword_issues("dcl-f report printer(80) formlen(45) formofl(45);").is_empty());
}
#[test]
fn definitions() {
    for (good, bad) in [
        ("char(1) altseq(*none)", "char(1) altseq(*job)"),
        ("bindec(9:2)", "bindec(9:10)"),
        ("bindec(9)", "bindec(10)"),
        (
            "packed(5:0) dim(2) ctdata extfmt(s)",
            "packed(5:0) dim(2) ctdata extfmt(q)",
        ),
        ("float(8)", "float(5)"),
        ("char(1) ccsid(*utf8)", "char(1) ccsid(*bogus)"),
        (
            "object(*java:'Test')",
            "object(*java:'Test') class(*java:'Test')",
        ),
        (
            "char(2) dim(2) fromfile(readin)",
            "char(2) dim(2) fromfile(3)",
        ),
        ("char(2) dim(2) tofile(out)", "char(2) dim(2) tofile(1)"),
        ("graph(8386552)", "graph(8386553)"),
        ("int(10) noopt", "int(10) noopt(*yes)"),
        ("object(*java:'java.lang.String')", "object(*other:'X')"),
        ("ucs2(1)", "ucs2(0)"),
        ("vargraph(3:2)", "vargraph(3:3)"),
        ("varucs2(8:4)", "varucs2(8386551:4)"),
    ] {
        pair("dcl-s sample", good, bad, "");
    }
    pair("dcl-ds info", "psds", "psds(1)", "\nend-ds;");
    pair("dcl-ds record", "ext", "ext(1)", "\nend-ds;");
    pair("dcl-pr put", "opdesc", "opdesc(*yes)", "\nend-pr;");
    pair(
        "dcl-pr get",
        "int(10) rtnparm",
        "int(10) rtnparm(*yes)",
        "\nend-pr;",
    );
    pair("dcl-pr val", "overload(a:b)", "overload(a:2)", "");
    pair("dcl-pi *n", "reqproto(*no)", "reqproto(*yes)", "\nend-pi;");
}
#[test]
fn procedures() {
    for (good, bad) in [
        ("pgminfo(*yes)", "pgminfo(*all)"),
        ("reqproto(*no)", "reqproto(*yes)"),
        ("serialize", "serialize(*yes)"),
    ] {
        pair("dcl-proc worker export", good, bad, "\nend-proc;");
    }
}
#[test]
fn typed_defaults() {
    assert_eq!(run("dcl-enum sizes varchar(8) qualified; small 'S'; large 'Big' dft; end-enum;
 dcl-s a like(sizes); dcl-s b like(sizes) inz(sizes.small); dsply a; dsply b; clear b; dsply b; reset b; dsply b;").output(),["Big","S","Big","S"]);
    assert_eq!(run("dcl-enum color int(10) qualified; red 3; blue 4; end-enum; dcl-s c like(color); dsply c;").output(),["3"]);
    for items in ["", "a 1 dft; b 2 dft;", "a 'text';"] {
        assert!(
            parse(&format!(
                "**free\ndcl-enum sizes int(10) qualified; {items} end-enum;"
            ))
            .is_err()
        )
    }
}
#[test]
fn null_flags() {
    assert_eq!(run("ctl-opt alwnull(*usrctl); dcl-s flag ind; dcl-s a int(10) nullind(flag); dcl-s b char(2) nullind;
 %nullind(a)=*on; if flag; dsply 'set'; endif; flag=*off; if not %nullind(a); dsply 'off'; endif;
 mark(b); if %nullind(b); dsply 'null'; endif;
 dcl-proc mark; dcl-pi *n; p char(2) options(*nullind); end-pi; eval %nullind(p)=*on; end-proc;").output(),["set","off","null"]);
    assert!(parse("**free\ndcl-s x char(1) nullind;").is_err());
    for src in [
        "dcl-s x int(10); %nullind(x)=*on;",
        "dcl-s i char(1); dcl-s x int(10) nullind(i);",
        "dcl-s a int(10) nullind; f(a); dcl-proc f; dcl-pi *n; p int(10) const options(*nullind); end-pi; %nullind(p)=*on; end-proc;",
    ] {
        assert!(
            parse(&format!("**free\nctl-opt alwnull(*usrctl); {src}"))
                .unwrap()
                .run(&Fixture::default())
                .error
                .is_some()
        )
    }
}

#[test]
fn clock_defaults() {
    let src = "**free\ndcl-s today date inz(*sys); dcl-s job date(*dmy) inz(*job); dcl-s now time(*hms) inz(*sys); dsply today; dsply job; dsply now;";
    let program = parse(src).unwrap();
    let mut f = Fixture {
        date: Some("2028-02-29".into()),
        context: [("TIME".into(), "12:34:56".into())].into(),
        ..Default::default()
    };
    assert!(program.run(&f).error.is_some());
    let deps = program.dependencies(&f).unwrap();
    assert!(deps.dependencies["context"].contains("JOBDATE"));
    assert!(deps.dependencies["context"].contains("TIME"));
    assert!(deps.dependencies.contains_key("date"));
    f.context.insert("JOBDATE".into(), "2028-02-28".into());
    let r = program.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2028-02-29", "28/02/28", "12:34:56"]);
}
#[test]
fn positioned_precision() {
    use rpgiv_rs::check::{Catalog, Options, check};
    for (kw, count) in [("PACKEVEN", 0), ("", 1)] {
        let src = format!(
            "     D                 DS\n     D  {:17}{:7}{:7}P 0 {kw}\n     c     *YMD          test(de)                STAMP\n       *inlr = *on;",
            "STAMP", 1, 4
        );
        let unit = check(
            "stamp.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &Catalog::default(),
            &Options::default(),
        );
        assert_eq!(unit.warnings.len(), count, "{kw}");
    }
}
#[test]
fn entry_list() {
    let head = "     DX                S              3A\n     C     *ENTRY        PLIST";
    let parm = "     C                   PARM                    X";
    let program = parse(&format!("{head}\n{parm}\n     C     X             DSPLY")).unwrap();
    assert!(program.run(&Fixture::default()).error.is_some());
    let fixture = Fixture {
        context: [("ENTRY:X".into(), "ABC".into())].into(),
        ..Default::default()
    };
    let r = program.run(&fixture);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ABC"]);
    assert!(parse(head).is_err());
    assert!(parse(&format!("{head}\n{parm}\n{parm}")).is_err());
}

#[test]
fn numeric_conversion() {
    assert_eq!(run("dsply %editflt(10000); dsply %editflt(-0.125); dsply %float(' + 5 . 5 '); dsply %editflt(%float('5e-2')); dsply %editflt(0);").output(),["+1.000000000000000E+004","-1.250000000000000E-001","5.5","+5.000000000000000E-002","+0.000000000000000E+000"]);
    for invalid in ["NaN", "inf", "1e999", "wrong"] {
        assert_eq!(
            run(&format!(
                "monitor; dsply %float('{invalid}'); on-error; dsply 'caught'; endmon;"
            ))
            .output(),
            ["caught"]
        )
    }
}
#[test]
fn extract() {
    for (code, value, expected) in [
        ("*M", "2028-02-29", "2"),
        ("*D", "2028-02-29", "29"),
        ("*H", "12:34:56", "12"),
        ("*MN", "12.34.56", "34"),
        ("*MS", "2028-02-29-19.20.21.056789", "56789"),
    ] {
        let src = format!(
            "     DFIELD            S             26A   INZ('{value}')\n     DN                S              8P 0\n     C                   EXTRCT    {:14}N\n     C     N             DSPLY",
            format!("FIELD:{code}")
        );
        let src = src.replace("26A", &format!("{:2}A", value.len()));
        let r = parse(&src).unwrap().run(&Fixture::default());
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [expected]);
    }
    assert!(
        parse("**free\ndsply %subdt('99:00:00':*hours);")
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    )
}
#[test]
fn listing_options() {
    use rpgiv_rs::check::{Catalog, Options, check};
    for (key, choices) in [
        ("overload", ["detail", "nodetail"]),
        ("charcount", ["natural", "stdcharsize"]),
    ] {
        for prefix in ["**free\n", "      "] {
            for value in [choices[0], choices[1], "invalid", ""] {
                let u = check(
                    "sample.rpgle",
                    &format!("{prefix}/{key} {value}"),
                    &|_: &str, _: &str| None,
                    &Catalog::default(),
                    &Options::default(),
                );
                assert_eq!(
                    u.findings.iter().any(|x| x.rule == "directive"),
                    !choices.contains(&value),
                    "{key} {value}"
                );
            }
        }
    }
}
#[test]
fn end_data() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:WOOD":"     A          R WOODR\n     A            SKU            2A\n     A          K SKU"},"tables":{"WOOD":[{"SKU":"AB"},{"SKU":"CD"}]}})).unwrap();
    for next in ["read wood", "readp wood", "reade 'AB' wood"] {
        let r = parse(&format!(
            "**free\ndcl-f wood keyed; read wood; feod wood; {next};"
        ))
        .unwrap()
        .run(&f);
        assert_eq!(
            r.error.as_deref(),
            Some("sequential read requires repositioning after FEOD")
        );
    }
    let r = parse(
        "**free\ndcl-f wood keyed; read wood; feod wood; setll 'CD' wood; read wood; dsply sku;",
    )
    .unwrap()
    .run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["CD"]);
    let src = "     FWOOD    IF  E           K        DISK\n     C                     FEOD WOOD\n     C           'AB'      SETLLWOOD\n     C                     READ WOOD\n     C           SKU       DSPLY";
    let r = parse_rpg3(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["AB"]);
}

fn diagnostic(src: &str, rule: &str) -> bool {
    use rpgiv_rs::check::{Catalog, Options, check};
    check(
        "sample.rpgle",
        src,
        &|_: &str, _: &str| None,
        &Catalog::default(),
        &Options::default(),
    )
    .findings
    .iter()
    .any(|x| x.rule == rule)
}
#[test]
fn pages() {
    for name in [
        "PAGE", "PAGE1", "PAGE2", "PAGE3", "PAGE4", "PAGE5", "PAGE6", "PAGE7",
    ] {
        for scale in [0, 2] {
            let src = format!(
                "     D{name:17}S{:15}P{scale:2}\n     O{:23}{name}",
                "              7", ""
            );
            assert_eq!(diagnostic(&src, "page-scale"), scale != 0, "{src}");
        }
    }
}
#[test]
fn document_operands() {
    for (good, bad) in [
        (
            "data-into row %data(doc) %parser('P')",
            "data-into row %data(doc) %gen('G')",
        ),
        (
            "data-gen row %data(doc:'opt') %gen(%paddr(write))",
            "data-gen row %gen('G') %data(doc)",
        ),
        ("xml-into row %xml(doc)", "xml-into row %xml()"),
        (
            "xml-sax %handler(read:area) %xml(doc)",
            "xml-sax %handler(read) %xml(doc)",
        ),
        (
            "data-into %handler(read:area) %data(doc) %parser(p)",
            "data-into row %data(doc) %parser()",
        ),
        (
            "snd-msg 'message' %target(*caller)",
            "dsply %target(*caller)",
        ),
        ("x=%ucs2('a':1200)", "x=%ucs2()"),
        ("x=%graph('b')", "x=%graph(a:b:c)"),
        ("obj=%this", "obj=%this()"),
        ("dsply '%xml'", "x=%data(doc)"),
    ] {
        for (stmt, invalid) in [(good, false), (bad, true)] {
            assert_eq!(
                diagnostic(&format!("**free\n{stmt};"), "operation-operand"),
                invalid,
                "{stmt}"
            )
        }
    }
}
#[test]
fn info() {
    let p = parse("**free\ndsply %info(*pgm); dsply %info(*user);").unwrap();
    let mut f = Fixture::default();
    assert!(p.dependencies(&f).unwrap().dependencies["context"].contains("PGM"));
    assert!(p.run(&f).error.is_some());
    f.context.insert("PGM".into(), "SAMPLE".into());
    f.context.insert("USER".into(), "TEST".into());
    assert_eq!(p.run(&f).output(), ["SAMPLE", "TEST"]);
    assert!(parse("**free\ndsply %info(*unknown);").is_err());
}

#[test]
fn cleanup() {
    let r = run(
        "dsply task(); dcl-proc task; dcl-pi *n int(10); end-pi; dcl-s bad ind; dcl-s n int(10) inz(5); return n; on-exit bad; n=9; dsply bad; end-proc;",
    );
    assert_eq!(r.output(), ["0", "5"]);
    let r=parse("**free\ntask(); dcl-proc task; dcl-s bad ind; dsply 1/0; on-exit bad; dsply bad; end-proc;").unwrap().run(&Fixture::default());
    assert!(r.error.is_some());
    assert_eq!(r.output(), ["1"]);
    assert_eq!(
        run("task(); dcl-proc task; on-exit; dsply 'done'; end-proc;").output(),
        ["done"]
    );
    for bad in [
        "on-exit;",
        "dcl-proc bad; on-exit; on-exit; end-proc;",
        "dcl-proc bad; if *on; on-exit; endif; end-proc;",
    ] {
        assert!(parse(&format!("**free\n{bad}")).is_err())
    }
}
#[test]
fn devices() {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/edit-panel.json")).unwrap();
    f.workstations.get_mut("PANEL").unwrap().events.clear();
    let free = "**free\ndcl-s rrn int(10); dcl-f panel workstn sfile(rows:rrn);";
    let p = parse(&format!("{free} acq 'TEST' panel; rel 'TEST' panel;")).unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert!(matches!(
        r.effects.as_slice(),
        [
            rpgiv_rs::Effect::Device { acquire: true, .. },
            rpgiv_rs::Effect::Device { acquire: false, .. }
        ]
    ));
    let old=parse_rpg3("     FPANEL   CF  E                    WORKSTN\n     F                                        RRN   KSFILE ROWS\n     C           'TEST'    ACQ  PANEL\n     C           'TEST'    REL  PANEL").unwrap().run(&f);
    assert_eq!(old.error, None);
    assert_eq!(old.effects, r.effects);
    for bad in ["rel 'TEST' panel;", "acq 'TEST' panel; acq 'TEST' panel;"] {
        assert!(
            parse(&format!("{free} {bad}"))
                .unwrap()
                .run(&f)
                .error
                .is_some()
        )
    }
    f.deny.push("ACQ:PANEL".into());
    assert!(p.run(&f).error.is_some());
}
#[test]
fn post() {
    let mut f: Fixture = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
    f.members.insert(
        "DDS:FB".into(),
        "     A          R STATREC\n     A            CODE           3A".into(),
    );
    f.feedback
        .insert("BINS".into(), vec![[("CODE".into(), "ACK".into())].into()]);
    let p=parse("**free\ndcl-f bins keyed infds(status); dcl-ds status qualified extname('FB'); end-ds; post bins; dsply status.code;").unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ACK"]);
    let r=parse_rpg3(&format!("     FBINS    UF  E           K        DISK\n     F{:46}KINFDS INFO\n     IINFO      E DSFB\n     C                     POST BINS\n     C           INFO      DSPLY","")).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ACK"]);
    f.feedback.clear();
    assert!(p.run(&f).error.is_some());
}

#[test]
fn edit_word() {
    assert_eq!(run("dcl-s n packed(4:0) inz(156); dsply %editw(n:'0    '); dsply %editw(n:'0   '); n=-42; dsply %editw(n:' 0  CR'); dsply %editw(n:' *  -');").output(),[" 0156"," 156","  42CR","**42-"]);
    assert_eq!(
        run("dcl-s n zoned(5:2) inz(1.25); dsply %editw(n:'   .  ');").output(),
        ["  1.25"]
    );
    for edit in ["   ", "$   "] {
        assert!(
            parse(&format!(
                "**free\ndcl-s n packed(4:0); dsply %editw(n:'{edit}');"
            ))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
        );
    }
}
#[test]
fn special_literals() {
    for (ok, bad) in [
        ("*allu'0041'", "*allu'004'"),
        ("*allu'00410042'", "*allu'00qz'"),
        ("*allg'\x0eAB\x0f'", "*allg'AB'"),
        ("*allg'\x0eABCD\x0f'", "*allg'\x0eA\x0f'"),
    ] {
        for (s, invalid) in [(ok, false), (bad, true)] {
            assert_eq!(
                diagnostic(&format!("**free\nx = {s};"), "operation-operand"),
                invalid,
                "{s}"
            )
        }
    }
}
#[test]
fn translations() {
    for (header, valid, bad) in [
        ("**ALTSEQ", "ALTSEQ    C181", "ALTSEQ    C18"),
        ("**FTRANS", "ITEM      8141", "ITEM      814G"),
        (
            "**FTRANS\n*EQUATE   ONE,TWO",
            "*EQUATE   8182",
            "*EQUATE   818",
        ),
    ] {
        for (card, invalid) in [(valid, false), (bad, true)] {
            assert_eq!(
                diagnostic(&format!("**free\n{header}\n{card}"), "directive"),
                invalid,
                "{card}"
            )
        }
    }
    assert!(!diagnostic(
        "**free\n**CTDATA ARR\nALTSEQ    BAD",
        "directive"
    ));
}
#[test]
fn output_control() {
    for (good, bad) in [
        ("except detail", "except a b"),
        ("force stock", "force"),
        ("next 'TERM' panel", "next panel"),
    ] {
        for (s, invalid) in [(good, false), (bad, true)] {
            assert_eq!(
                diagnostic(&format!("**free\n{s};"), "operation-operand"),
                invalid,
                "{s}"
            )
        }
    }
    for (end, invalid) in [("40", false), ("+3", true), ("", true)] {
        let src = format!("     O{:23}{:16}{end:>6}", "", "*PLACE");
        assert_eq!(diagnostic(&src, "structure"), invalid, "{src}");
    }
}
#[test]
fn migration_review() {
    let text = "     FSTOCK   IP  E                    DISK\n     FPANEL   CF  E                    WORKSTN\n     C                     DEBUG\n     C                     FREE 'DEMO'\n     C                     EXCPTGROUP\n     C                     FORCESTOCK\n     C           'TERM'    NEXT PANEL\n     C                     FORCEUNKNOWN\n     C           'TERM'    NEXT STOCK\n     C*                    FREE 'OTHER'\n**\n     C                     DEBUG";
    let r = rpgiv_rs::inspect_rpg3(text).unwrap();
    assert!(!r.parses);
    assert_eq!(
        r.migration
            .iter()
            .map(|x| (x.line, x.operation))
            .collect::<Vec<_>>(),
        [
            (3, "DEBUG"),
            (4, "FREE"),
            (5, "EXCPT"),
            (6, "FORCE"),
            (7, "NEXT"),
            (8, "FORCE"),
            (9, "NEXT")
        ]
    );
    assert!(r.migration[3].reason.starts_with("Requires cycle"));
    assert!(r.migration[4].reason.starts_with("Requires multiple"));
    assert!(
        r.migration[5..]
            .iter()
            .all(|x| x.reason.starts_with("No matching"))
    );
    let json = serde_json::to_string(&r).unwrap();
    for name in ["STOCK", "PANEL", "DEMO", "GROUP", "TERM", "UNKNOWN"] {
        assert!(!json.contains(name))
    }
}

#[test]
fn documents() {
    let header =
        "dcl-ds product qualified; sku char(2); cost packed(7:2); end-ds; dcl-s doc varchar(128);";
    let src = format!(
        "{header} xml-into product %xml('<PRODUCT><COST>12.34</COST><SKU>AB</SKU></PRODUCT>'); data-gen product %data(doc) %gen('ROWJSON'); dsply doc; clear product; data-into product %data(doc) %parser('ROWJSON'); dsply product.sku; dsply product.cost;"
    );
    assert_eq!(
        run(&src).output(),
        [r#"{"COST":"12.34","SKU":"AB"}"#, "AB", "12.34"]
    );
    for bad in [
        r#"{"SKU":"AB","COST":"bad"}"#,
        r#"{"SKU":"AB","COST":"1","SKU":"ZZ"}"#,
        r#"{"SKU":"ABC","COST":"1"}"#,
        r#"{"SKU":"A","EXTRA":"99"}"#,
    ] {
        let p = parse(&format!(
            "**free\n{header} data-into product %data('{bad}') %parser('ROWJSON');"
        ))
        .unwrap();
        assert!(p.run(&Fixture::default()).error.is_some());
    }
    for bad in [
        "<OTHER/>",
        "<PRODUCT><SKU>AB</SKU></PRODUCT>",
        "<PRODUCT><SKU>AB</COST><COST>1</COST></PRODUCT>",
        "<PRODUCT><SKU>&x;</SKU><COST>1</COST></PRODUCT>",
    ] {
        let p = parse(&format!("**free\n{header} xml-into product %xml('{bad}');")).unwrap();
        assert!(p.run(&Fixture::default()).error.is_some());
    }
    assert!(
        parse(&format!(
            "**free\n{header} data-gen product %data(doc) %gen('OTHER');"
        ))
        .is_err()
    );
    let short = src.replace("varchar(128)", "char(4)");
    assert!(
        parse(&format!("**free\n{short}"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
}

proptest::proptest! {
 #[test]
 fn document_roundtrip(n in -99999i32..=99999, sku in "[A-Z]{1,6}"){
 let source=format!("dcl-ds item qualified; sku varchar(6); n int(10); end-ds; dcl-s data varchar(128); item.sku='{sku}'; item.n={n}; data-gen item %data(data) %gen('ROWJSON'); clear item; data-into item %data(data) %parser('ROWJSON'); dsply item.sku; dsply item.n;");
 let r=run(&source);
 proptest::prop_assert_eq!(r.output(),[sku,n.to_string()]);
 }
}

#[test]
fn document_names_allow_subtraction() {
    assert_eq!(
        run("dcl-s data int(10) inz(12); dcl-s xml int(10) inz(3); dsply data-xml;").output(),
        ["9"]
    );
}

fn print_card(fields: &[(usize, &str)]) -> String {
    let mut line = " ".repeat(80);
    for &(pos, s) in fields {
        line.replace_range(pos - 1..pos - 1 + s.len(), s)
    }
    line
}
fn printed(r: &Report) -> Vec<(usize, usize, &str)> {
    assert_eq!(r.error, None);
    r.effects
        .iter()
        .filter_map(|e| {
            if let rpgiv_rs::Effect::Print {
                page, line, text, ..
            } = e
            {
                Some((*page, *line, text.as_str()))
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn paginated() {
    let mut cards = vec![
        print_card(&[
            (6, "FROLL"),
            (17, "O    F"),
            (26, "32"),
            (36, "PRINTER"),
            (44, "formlen(2) formofl(2) oflind(*in71)"),
        ]),
        print_card(&[(6, "C"), (26, "EXCEPT"), (36, "LIST")]),
        "      /free\n       if *in71; except list; except list; endif;\n      /end-free".into(),
        print_card(&[(6, "OROLL"), (17, "E"), (30, "LIST"), (45, "1")]),
    ];
    for id in [
        "PAGE", "PAGE1", "PAGE2", "PAGE3", "PAGE4", "PAGE5", "PAGE6", "PAGE7",
    ] {
        cards.push(print_card(&[
            (6, "O"),
            (30, id),
            (45, if id == "PAGE1" { "B" } else { "" }),
        ]))
    }
    let program = parse(&cards.join("\n")).unwrap();
    for _ in 0..2 {
        let r = program.run(&Fixture::default());
        assert_eq!(
            printed(&r),
            [
                (1, 1, "   1   1   1   1   1   1   1   1"),
                (1, 2, "   2   1   2   2   2   2   2   2"),
                (2, 1, "   3   1   3   3   3   3   3   3")
            ]
        );
    }
}
#[test]
fn motion() {
    let src = format!(
        "      /free\n       dcl-f roll printer(8) prtctl(ctrl); dcl-ds ctrl qualified; sb char(3); sa char(3); kb char(3); ka char(3); count zoned(3:0); end-ds; ctrl.sa='002'; except; dsply ctrl.count; except;\n      /end-free\n{}\n{}\n{}",
        print_card(&[(6, "OROLL"), (17, "E")]),
        print_card(&[(6, "O"), (53, "'ab'")]),
        print_card(&[(6, "O"), (30, "*PLACE"), (51, "6")])
    );
    let r = parse(&src).unwrap().run(&Fixture::default());
    assert_eq!(printed(&r), [(1, 1, "ababab  "), (1, 3, "ababab  ")]);
    assert_eq!(r.output(), ["3"]);
    assert!(parse(&src.replace("*PLACE", "*BOGUS")).is_err());
    assert!(
        parse(&src.replace("printer(8)", "printer(4)"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
    for bad in [
        "except missing;",
        "dcl-f f printer(0);",
        "dcl-f f printer(10) formofl(2);",
        "dcl-f f printer(10) formlen(2) formofl(3);",
    ] {
        assert!(parse(&format!("**free\n{bad}")).is_err())
    }
}
#[test]
fn old_print() {
    let cards = [
        print_card(&[(6, "FROLL"), (15, "O   F"), (27, "8"), (40, "PRINTER")]),
        print_card(&[(6, "C"), (28, "EXCPTLIST")]),
        print_card(&[(6, "OROLL"), (15, "E"), (18, "1"), (32, "LIST")]),
        print_card(&[(6, "O"), (43, "5"), (46, "'abc'")]),
    ];
    let r = parse_rpg3(&cards.join("\n"))
        .unwrap()
        .run(&Fixture::default());
    assert_eq!(printed(&r), [(1, 1, "  abc   ")]);
}

#[test]
fn print_buffers() {
    let src = "**free\ndcl-f roll printer(4) usage(*output); dcl-f sheet printer(4); dcl-ds item qualified; name char(3); tag char(1); end-ds; item.name='ABC'; write roll item; write sheet item; item.tag='X'; write roll item;";
    let p = parse(src).unwrap();
    let mut f = Fixture::default();
    assert_eq!(
        printed(&p.run(&f)),
        [(1, 1, "ABC "), (1, 1, "ABC "), (1, 2, "ABCX")]
    );
    f.deny.push("WRITE:ROLL".into());
    let r = p.run(&f);
    assert!(r.error.unwrap().contains("permission denied"));
    assert!(r.effects.is_empty());
    assert!(
        parse(&src.replace("printer(4)", "printer(5)"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
    assert!(parse(&src.replace("write sheet item", "write sheet")).is_err());
}

#[test]
fn bind_models() {
    use rpgiv_rs::{Row, link_modules};
    let main = "**free\nctl-opt dftname(app) stgmdl(*teraspace) alloc(*stgmdl); dsply %info(*pgm); show();";
    let service = "**free\nctl-opt nomain dftname(unit) stgmdl(*inherit) alloc(*snglvl); dcl-proc show export; dsply %info(*module); end-proc;";
    let p = link_modules(main, &[service], &Row::new()).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["APP", "UNIT"]);
    assert_eq!(p.modules()[0].allocation_model(), "*TERASPACE");
    assert_eq!(p.modules()[1].allocation_model(), "*SNGLVL");
    assert!(
        link_modules(
            main,
            &[&service.replace("*inherit", "*snglvl")],
            &Row::new()
        )
        .is_err()
    );
}
#[test]
fn interface_contracts() {
    let src = "**free\nctl-opt reqprexp(*require) pgminfo(*pcml:*module:*v8); dcl-pr view extproc('SHOW'); end-pr; view(); hidden(); dcl-proc show export pgminfo(*yes); dsply 'Y'; end-proc; dcl-proc hidden export reqproto(*no); dsply 'H'; end-proc;";
    let p = parse(src).unwrap();
    assert_eq!(
        p.modules()[0].interfaces().iter().collect::<Vec<_>>(),
        ["SHOW"]
    );
    assert_eq!(p.run(&Fixture::default()).output(), ["Y", "H"]);
    assert!(parse(&src.replace("reqproto(*no)", "")).is_err());
    assert!(parse(&src.replace("reqproto(*no)", "pgminfo(*no) reqproto(*no)")).is_err());
    let warning = src
        .replace("reqproto(*no)", "")
        .replace("*require", "*warn")
        .replace("ctl-opt", "ctl-opt genlvl(10)");
    let p = parse(&warning).unwrap();
    assert!(p.modules()[0].warnings()[0].contains("HIDDEN"));
    assert_eq!(p.run(&Fixture::default()).output(), ["Y", "H"]);
    assert!(parse(&warning.replace("genlvl(10)", "genlvl(9)")).is_err());
}
#[test]
fn concurrent_contracts() {
    let src = "**free\nctl-opt thread(*concurrent); dsply sumdown(5); dcl-proc sumdown serialize; dcl-pi *n int(10); n int(10) value; end-pi; if n=0; return 0; endif; return n+sumdown(n-1); end-proc;";
    assert!(parse(&src.replace("*concurrent", "*serialize")).is_err());
    for source in [
        src.to_string(),
        src.replace("*concurrent", "*serialize")
            .replace("sumdown serialize", "sumdown"),
    ] {
        let p = parse(&source).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let r = p.run(&Fixture::default());
                    assert_eq!(r.error, None);
                    assert_eq!(r.output(), ["15"]);
                });
            }
        });
    }
}
#[test]
fn build_attributes() {
    let src = "**free\nctl-opt text('Notes') copyright('Test') aut(*use) bnddir('ONE':'TWO') indent('..') optimize(*full) prfdta(*col); dsply 'ok';";
    let p = parse(src).unwrap();
    let a = p.modules()[0].attributes();
    assert_eq!(a["TEXT"], ["Notes"]);
    assert_eq!(a["COPYRIGHT"], ["Test"]);
    assert_eq!(a["AUT"], ["*USE"]);
    assert_eq!(a["BNDDIR"], ["ONE", "TWO"]);
    assert_eq!(a["INDENT"], [".."]);
    assert_eq!(p.run(&Fixture::default()).output(), ["ok"]);
    assert!(parse(&src.replace("*full", "*basic")).is_err());
    assert!(parse(&src.replace("*use", "*open")).is_err());
}
#[test]
fn performance_options() {
    let f = Fixture {
        observe: [
            "*PROFILE.ENTRY",
            "*PROFILE.PROCEDURES",
            "*PROFILE.EXTERNAL",
            "*PROFILE.STEPS",
        ]
        .map(String::from)
        .to_vec(),
        ..Default::default()
    };
    for (mode, procs, external) in [
        ("*pep", "0", "0"),
        ("*entryexit", "2", "0"),
        ("*full", "2", "2"),
    ] {
        let src = format!(
            "**free\nctl-opt optimize(*full) prfdta(*col) enbpfrcol({mode}); go(); go(); dcl-proc go; callp send('done'); end-proc;"
        );
        for (flag, enabled) in [("*col", true), ("*nocol", false)] {
            let r = parse(&src.replace("*col", flag)).unwrap().run(&f);
            assert_eq!(r.error, None);
            assert_eq!(r.observed["*PROFILE.ENTRY"], "1");
            assert_eq!(r.observed["*PROFILE.PROCEDURES"], procs);
            assert_eq!(r.observed["*PROFILE.EXTERNAL"], external);
            assert_eq!(r.observed["*PROFILE.STEPS"] != "0", enabled);
        }
    }
}
#[test]
fn message_routing() {
    let r = run(
        "ctl-opt dftname(demo); a(); dcl-proc a; b(); end-proc; dcl-proc b; snd-msg 'here' %target(*self); snd-msg *status 'progress' %target(*ext); snd-msg 'step' %target('B':1); snd-msg 'top' %target(*caller:1); snd-msg 'group' %target(*pgmbdy); end-proc;",
    );
    let found: Vec<_> = r
        .effects
        .iter()
        .map(|e| match e {
            rpgiv_rs::Effect::RoutedMessage { target, .. } => target.as_str(),
            _ => panic!(),
        })
        .collect();
    assert_eq!(found, ["B", "*EXT", "A", "DEMO", "*PEP"]);
    for bad in ["*escape 'x' %target(*ext)", "'x' %target(*ext:0)"] {
        assert!(parse(&format!("**free\nsnd-msg {bad};")).is_err())
    }
    for bad in ["*caller:1", "'UNKNOWN'", "*self:-1", "*self:0.5"] {
        assert!(
            parse(&format!("**free\nsnd-msg 'x' %target({bad});"))
                .unwrap()
                .run(&Fixture::default())
                .error
                .is_some()
        )
    }
}

#[test]
fn sax_events() {
    let code = "**free
 dcl-s total int(10);
 xml-sax %handler(visit:total) %xml('<tree><leaf>hi</leaf><empty/></tree>');
 dsply total;
 dcl-proc visit;
 dcl-pi *n int(10);
    n int(10);
    event int(10) value;
    data pointer value;
    size int(20) value;
    exception int(10) value;
 end-pi;
 n+=1;
 if event=*xml_start_document; dsply 'begin'; dsply size; endif;
 if event=*xml_start_element; dsply %str(data:size); endif;
 if event=*xml_chars; dsply %str(data:size); endif;
 if event=*xml_end_element; dsply 'close'; endif;
 if event=*xml_end_document; dsply 'end'; endif;
 return exception;
 end-proc;";
    let p = parse(code).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "begin", "-1", "tree", "leaf", "hi", "close", "empty", "close", "close", "end", "9"
        ]
    );
    let early = parse(&code.replace("return exception", "return 1"))
        .unwrap()
        .run(&Fixture::default());
    assert_eq!(early.error, None);
    assert_eq!(early.output(), ["begin", "-1", "1"]);
    for bad in [
        "<a></b>",
        "<a/><b/>",
        "<a>&x;</a>",
        "<!DOCTYPE a><a/>",
        "<a x=\"x\"/>",
        "<a>",
    ] {
        let r = parse(&code.replace("<tree><leaf>hi</leaf><empty/></tree>", bad))
            .unwrap()
            .run(&Fixture::default());
        assert!(r.error.is_some(), "{bad}");
    }
    let r = parse(&code.replace("size int(20)", "size int(10)"))
        .unwrap()
        .run(&Fixture::default());
    assert!(r.error.unwrap().contains("signature"));
    assert!(
        p.run_with_limit(&Fixture::default(), 7)
            .error
            .unwrap()
            .contains("step limit")
    );
}

#[test]
fn signed_length() {
    let r = run(
        "dcl-s n int(20); n=*loval; dsply n; n=*hival; dsply n; dsply %size(n); dsply %len(n);",
    );
    assert_eq!(
        r.output(),
        ["-9223372036854775808", "9223372036854775807", "8", "20"]
    );
    for bad in ["-9223372036854775809", "9223372036854775808"] {
        assert!(
            parse(&format!("**free\ndcl-s n int(20); n={bad};"))
                .unwrap()
                .run(&Fixture::default())
                .error
                .is_some()
        );
    }
}

#[test]
fn binary_cells() {
    let r = run(
        "dcl-ds buf len(18); small bindec(4:2) pos(1); large bindec(5) pos(3); single float(4) pos(7); wide float(8) pos(11); end-ds; small=-1.23; large=40000; single=1.5; wide=-2; dsply buf; dsply small; dsply large; dsply single; dsply wide; dsply %size(small); dsply %size(large); dsply %len(small); dsply %decpos(small);",
    );
    assert_eq!(
        r.output(),
        [
            "hex:FF8500009C403FC00000C000000000000000",
            "-1.23",
            "40000",
            "1.5",
            "-2",
            "2",
            "4",
            "4",
            "2"
        ]
    );
    let r = run("dcl-s a float(4); dcl-s b float(8); a=16777217; b=16777217; dsply a; dsply b;");
    assert_eq!(r.output(), ["16777216", "16777217"]);
    for ty in ["bindec(10)", "bindec(3:4)", "float(2)", "float(4:0)"] {
        assert!(parse(&format!("**free\ndcl-s k {ty};")).is_err())
    }
    for stmt in [
        "dcl-s n bindec(4:2); n=100;",
        "dcl-ds d len(4); n float(4) pos(1); end-ds; d=*allx'7f800000';",
    ] {
        let r = parse(&format!("**free\n{stmt}"))
            .unwrap()
            .run(&Fixture::default());
        assert!(r.error.is_some())
    }
}
#[test]
fn packeven() {
    let cards=[print_card(&[(6,"DREC"),(24,"DS")]),print_card(&[(6,"DAMT"),(32,"1"),(39,"4P 2"),(44,"PACKEVEN")]),print_card(&[(6,"DOTHER"),(32,"5"),(39,"8P 0")]),"      /free\n       amt=-1234.56; other=1234567; dsply %len(amt); dsply %len(other); dsply rec;\n      /end-free".into()];
    let src = cards.join("\n");
    let r = parse(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["6", "7", "hex:0123456D1234567F"]);
    for bad in ["4S 2", "1P 2", "4A 2"] {
        assert!(parse(&src.replace("4P 2", bad)).is_err())
    }
}

fn array_rows(rows: &[&str]) -> Fixture {
    let mut f = Fixture::default();
    f.tables.insert(
        "SRC".into(),
        rows.iter()
            .map(|s| [("DATA".into(), s.to_string())].into())
            .collect(),
    );
    f
}
fn written(r: &Report) -> Vec<&str> {
    assert_eq!(r.error, None);
    r.effects
        .iter()
        .filter_map(|e| match e {
            rpgiv_rs::Effect::Write { row, .. } => Some(row["DATA"].as_str()),
            _ => None,
        })
        .collect()
}
#[test]
fn file_arrays() {
    for (fmt, rows, out) in [
        ("L", ["-123+456", "+789    "], ["+012+456", "+789    "]),
        ("R", ["123-456+", "789+    "], ["012+456+", "789+    "]),
    ] {
        let src = format!(
            "**free\ndcl-f src seq(8); dcl-f dest disk(8) usage(*output); dcl-s nums packed(3:1) dim(3) ascend fromfile(src) tofile(dest) extfmt({fmt}) perrcd(2); dsply nums(1); nums(1)=1.2; *inlr=*on;"
        );
        let p = parse(&src).unwrap();
        let mut f = array_rows(&rows);
        let r = p.run(&f);
        assert_eq!(written(&r), out);
        assert_eq!(r.output(), ["-12.3"]);
        assert!(written(&parse(&src.replace("*on", "*off")).unwrap().run(&f)).is_empty());
        f.deny.push("WRITE:DEST".into());
        let r = p.run(&f);
        assert!(r.error.unwrap().contains("permission denied"));
        for bad in [
            &[][..],
            &["00000000", "0000    "],
            &["x"],
            &[rows[1], rows[0]],
        ] {
            assert!(p.run(&array_rows(bad)).error.is_some())
        }
        assert!(parse(&src.replace("seq(8)", "seq(7)")).is_err());
    }
}
#[test]
fn translate_arrays() {
    let src = "**free
 ctl-opt ftrans(*src);
 dcl-f src disk(4) usage(*input:*output);
 dcl-s items char(2) dim(2) fromfile(src) tofile(src) perrcd(2);
 dsply items(1); items(2)='XY'; *inlr=*on;
**FTRANS
*EQUATE   SRC
*EQUATE   61586259";
    let f = array_rows(&["ab--"]);
    for s in [
        src.to_owned(),
        src.replace("*EQUATE   SRC\n*EQUATE   ", "SRC       "),
    ] {
        let r = parse(&s).unwrap().run(&f);
        assert_eq!(written(&r), ["abab"]);
        assert_eq!(r.output(), ["XY"]);
    }
    for bad in ["61586258", "6180", "615", "zzzz"] {
        assert!(parse(&src.replace("61586259", bad)).is_err())
    }
}

#[test]
fn wide_cells() {
    let r=run("ctl-opt ccsid(*ucs2:13488);
 dcl-ds buf len(12);
 one ucs2(2) ccsid(13488) pos(1);
 two varucs2(3) pos(5);
 end-ds;
 one=U'03A90041'; two=%ucs2('X':13488)+%subst(one:1:1);
 dsply one; dsply two; dsply %size(one); dsply %size(two); dsply %len(two); dsply %charcount(two); dsply buf;
 one=*allu'0042'; dsply one;");
    assert_eq!(
        r.output(),
        [
            "ΩA",
            "XΩ",
            "4",
            "8",
            "2",
            "2",
            "hex:03A900410002005803A90000",
            "BB"
        ]
    );
    let r = run(
        "dcl-s a graph(3); dcl-s b vargraph(5); a=%graph(U'03A90041'); b=%trim(a); dsply %ucs2(b); dsply %len(b); dsply %size(a); a=*allg'\u{e}AB\u{f}'; dsply a;",
    );
    assert_eq!(r.output(), ["ΩA", "2", "6", "䅂䅂䅂"]);
    for bad in [
        "dcl-s n ucs2(1) ccsid(37);",
        "dsply u'F';",
        "dsply u'D800';",
        "ctl-opt ccsid(*ucs2:37);",
    ] {
        assert!(parse(&format!("**free\n{bad}")).is_err())
    }
    for bad in [
        "dsply %ucs2('x':37);",
        "dcl-s n graph(2); n=*allu'1234';",
        "dcl-ds r len(4); x varucs2(1) pos(1); end-ds; r=*allx'00020041';",
        "dsply %char(u'03A9');",
    ] {
        let r = parse(&format!("**free\n{bad}"))
            .unwrap()
            .run(&Fixture::default());
        assert!(r.error.is_some(), "{bad}")
    }
}

#[test]
fn natural_counts() {
    let src = "**free
 ctl-opt charcounttypes(*utf16) charcount(*natural);
 dcl-ds buf len(8);
 name ucs2(4) ccsid(1200) pos(1);
 end-ds;
 buf=*allx'0041D83DDE420042';
 dsply %len(name); dsply %charcount(name); dsply %subst(name:2:1);
 /charcount stdcharsize
 dsply %subst(name:4:1);
 /charcount natural
 dsply %subst(name:3:1);";
    let p = parse(src).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["4", "3", "🙂", "B", "B"]);
    assert!(parse(&src.replace("charcounttypes(*utf16)", "")).is_err());
    assert!(
        parse(&src.replace("charcount(*natural)", "charcount(*stdcharsize)"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .unwrap()
            .contains("surrogate")
    );
}

#[test]
fn disk_selection() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:WOOD":"     A          R OTHER\n     A            COLOR          2A\n     A          R WOODR\n     A            SKU            2A          ALIAS(ITEM_CODE)\n     A          K SKU"},"tables":{"WOOD(RED)":[{"SKU":"AB"},{"SKU":"CD"}],"WOOD":[{"SKU":"XY"}]}})).unwrap();
    let src="**free
 dcl-f wood keyed alias include(woodr) extmbr('RED') recno(rrn) block(*no);
 dcl-s rrn int(10);
 setll 'BC' wood; dsply rrn; read wood; dsply item_code; readp wood; readp wood; dsply rrn; dsply item_code;";
    for select in ["include(woodr)", "ignore(other)"] {
        let r = parse(&src.replace("include(woodr)", select))
            .unwrap()
            .run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["2", "CD", "1", "AB"]);
    }
    for (a, b) in [
        ("RED", "NONE"),
        ("include(woodr)", "ignore(missing)"),
        ("int(10)", "packed(3:1)"),
        ("alias ", ""),
    ] {
        assert!(parse(&src.replace(a, b)).unwrap().run(&f).error.is_some());
    }
    assert!(parse(&src.replace("*no", "*yes")).is_err());
}
#[test]
fn input_blocks() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:LOGS":"     A          R LOGR\n     A            AMT            2S 0"},"tables":{"LOGS":[{"AMT":"13"},{"AMT":"bad"}]}})).unwrap();
    let src = "**free\ndcl-f logs block(*no); read logs; dsply amt;";
    assert_eq!(parse(src).unwrap().run(&f).output(), ["13"]);
    assert!(
        parse(&src.replace("*no", "*yes"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
}

#[test]
fn alternate_weights() {
    let body = "dcl-s term char(1) inz('a'); dcl-s code char(1) altseq(*none) inz('a'); if term='A'; dsply 'term'; endif; if code='A'; dsply 'code'; endif;";
    assert_eq!(
        run(&format!(
            "ctl-opt altseq(*src); {body}\n**ALTSEQ\nALTSEQ    6141"
        ))
        .output(),
        ["term"]
    );
    assert_eq!(
        run(&format!(
            "ctl-opt altseq(*ext) srtseq(*langidshr) langid('ENU'); {body}"
        ))
        .output(),
        ["term"]
    );
    assert!(
        run(&format!("ctl-opt altseq(*ext) srtseq(*hex); {body}"))
            .output()
            .is_empty()
    );
    for bad in ["ALTSEQ    61416142", "ALTSEQ    xx41", "ALTSEQ    61"] {
        assert!(parse(&format!("**free\nctl-opt altseq; {body}\n**ALTSEQ\n{bad}")).is_err());
    }
}
#[test]
fn numeric_options() {
    let expr = "dcl-s n packed(19:18); n=1 / 10; dsply n;";
    let exact = run(&format!("ctl-opt fltdiv(*no); {expr}"));
    let approx = run(&format!("ctl-opt fltdiv; {expr}"));
    assert_ne!(exact.output(), approx.output());
    let bad = "dcl-ds image len(4); digits zoned(4:1) pos(1); end-ds; image='1 3?'; dsply digits;";
    assert_eq!(
        run(&format!("ctl-opt fixnbr(*zoned); {bad}")).output(),
        ["103"]
    );
    assert!(
        parse(&format!("**free\nctl-opt fixnbr(*nozoned); {bad}"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
}
#[test]
fn fixed_overflow() {
    let src = [
        "     H TRUNCNBR(*YES)".to_string(),
        print_card(&[(6, "DN"), (24, "S"), (39, "3P 0")]),
        print_card(&[(6, "C"), (12, "998"), (26, "ADD"), (36, "13"), (50, "N")]),
        print_card(&[(6, "C"), (12, "N"), (26, "DSPLY")]),
    ]
    .join("\n");
    let r = parse(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["11"]);
    assert!(
        parse(&src.replace("*YES", "*NO"))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
    assert!(
        parse("**free\nctl-opt truncnbr(*yes); dcl-s n packed(3); n=998+13;")
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    );
}

#[test]
fn exact_width() {
    let src = "**free\ndcl-s x varchar(4) inz('a'); show(x); dcl-proc show; dcl-pi *n; a char(4) const options(*exact); end-pi; dsply %trim(a); end-proc;";
    for mode in ["value", "const"] {
        let src = src.replace("const", mode);
        assert_eq!(
            parse(&src).unwrap().run(&Fixture::default()).output(),
            ["a"]
        );
        for bad in [
            src.replace("varchar(4)", "varchar(5)"),
            src.replace("show(x)", "show('12345')"),
        ] {
            assert!(
                parse(&bad)
                    .unwrap()
                    .run(&Fixture::default())
                    .error
                    .unwrap()
                    .contains("*EXACT")
            );
        }
    }
}

#[test]
fn device_contexts() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"workstations":{"DSP":{"formats":{"CARD":{"keys":{"F03":"03"}}},"events":[{"device":"A","format":"CARD","key":"ENTER"},{"device":"B","format":"CARD","key":"ENTER"},{"device":"A","format":"CARD","key":"F03"}]}}})).unwrap();
    let src = "**free
 dcl-f dsp workstn maxdev(*file) devid(id) saveds(state) saveind(2) indds(buttons) sln(line);
 dcl-ds state len(3); code char(3) pos(1); end-ds;
 dcl-ds buttons len(99); quit ind pos(3); end-ds;
 acq 'A' dsp; acq 'B' dsp; line=4; exfmt card; dsply %trim(id);
 code='ONE'; *in02=*on; exfmt card; dsply %trim(id); if *in02 or code='ONE'; dsply 'leak'; endif;
 code='TWO'; *in02=*off; exfmt card; dsply %trim(id); dsply code;
 if *in02 and quit and not *in03; dsply 'ok'; endif;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["A", "B", "A", "ONE", "ok"]);
    assert_eq!(
        r.effects
            .iter()
            .filter(|e| matches!(e, rpgiv_rs::Effect::StartLine { line: 4, .. }))
            .count(),
        3
    );
    assert!(parse(&src.replace("*file", "*only")).is_err());
    assert!(
        parse(&src.replace("acq 'B' dsp;", ""))
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("not acquired")
    );
}

#[test]
fn program_status() {
    let f = Fixture {
        date: Some("2028-12-24".into()),
        context: [
            ("JOB".into(), "001234/USER/TEST".into()),
            ("ENTRY:X".into(), "14".into()),
        ]
        .into(),
        ..Default::default()
    };
    let src="**free
 ctl-opt dftname(sample) datedit(*ymd) dateyy(*warn) reqprexp(*require);
 dcl-pi *n reqproto(*no); x packed(3); end-pi;
 dcl-ds info psds;
 program char(10) pos(1); job char(10) pos(244); user char(10) pos(254); num zoned(6) pos(264); today zoned(6) pos(270);
 end-ds;
 dcl-s total packed(4) noopt;
 dcl-s day packed(8);
 day=*date; total=x+num; dsply %trim(program); dsply %trim(job); dsply %trim(user); dsply total; dsply today; dsply udate; dsply %editc(day:'Y');";
    let p = parse(src).unwrap();
    assert_eq!(p.modules()[0].warnings().len(), 1);
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(
        r.output(),
        [
            "SAMPLE",
            "TEST",
            "USER",
            "1248",
            "281224",
            "281224",
            "2028/12/24"
        ]
    );
    assert!(parse(&src.replace("*warn", "*noallow")).is_err());
    assert!(
        parse(&src.replace("pos(244)", "pos(240)"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
    assert!(parse(&src.replace("end-pi;", "")).is_err());
}
#[test]
fn named_external() {
    let f = Fixture {
        members: [(
            "DDS:THING".into(),
            "     A          R ITEM\n     A            SKU            2A".into(),
        )]
        .into(),
        ..Default::default()
    };
    let p = parse("**free\ndcl-ds thing ext qualified; end-ds; thing.sku='X1'; dsply thing.sku;")
        .unwrap();
    assert_eq!(p.run(&f).output(), ["X1"]);
    assert!(p.run(&Fixture::default()).error.is_some());
}

#[test]
fn expression_precision() {
    for (d, i, expected) in [
        (30, 10, ["30", "5", "16", "2"]),
        (31, 20, ["31", "6", "26", "2"]),
        (63, 10, ["34", "9", "16", "2"]),
    ] {
        let r = run(&format!(
            "ctl-opt decprec({d}) intprec({i}); dcl-s x packed(17:4); dcl-s y zoned(17:5); dcl-s a int(10); dcl-s b int(10); dcl-s c packed(6:2); dsply %len(x*y); dsply %decpos(x*y); dsply %len((a+b)*c); dsply %decpos((a+b)*c);"
        ));
        assert_eq!(r.output(), expected);
    }
    assert_eq!(run("ctl-opt decprec(30); dcl-s a packed(32:0); dcl-s b packed(5:2); dsply %len(a+b); dsply %decpos(a/b);").output(),["35","29"]);
}

#[test]
fn overload_dispatch() {
    let src = "**free
 dcl-pr choose int(10) overload(by_number:by_text);
 /overload detail
 dsply choose(5);
 /overload nodetail
 dsply choose('abc');
 dcl-proc by_number; dcl-pi *n int(10); n int(10) value; end-pi; return n+2; end-proc;
 dcl-proc by_text; dcl-pi *n int(10); s char(5) const; end-pi; return %len(%trim(s)); end-proc;";
    let p = parse(src).unwrap();
    assert_eq!(p.modules()[0].overload_listing().len(), 1);
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["7", "3"]);
    for bad in [
        src.replace("choose(5)", "choose(*on)"),
        src.replace("char(5)", "int(10)"),
    ] {
        assert!(
            parse(&bad)
                .unwrap()
                .run(&Fixture::default())
                .error
                .unwrap()
                .contains("OVERLOAD")
        )
    }
    for bad in [
        src.replace("by_number:", "other:"),
        src.replace("choose int", "choose char"),
        src.replace("by_number:", "choose:"),
    ] {
        assert!(parse(&bad).is_err())
    }
}
#[test]
fn calling_convention() {
    let src = "**free
 dcl-pr mark int(10) rtnparm opdesc; a char(6) const; end-pr;
 dsply mark('yes');
 dcl-proc mark export; dcl-pi *n int(10) rtnparm; a char(6) const; end-pi;
 dsply %parms(); dsply %parmnum(a); return %len(%trim(a)); end-proc;";
    let p = parse(src).unwrap();
    let r = p.run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2", "2", "3"]);
    assert!(r.effects.iter().any(|e| matches!(
        e,
        rpgiv_rs::Effect::Descriptor {
            parameter: 2,
            bytes: 6,
            ..
        }
    )));
    assert!(parse(&src.replace("rtnparm opdesc", "opdesc")).is_err());
}

#[test]
fn force_cycle() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:RED":"     A          R REDR\n     A            ID             1A","DDS:BLUE":"     A          R BLUER\n     A            ID             1A"},"tables":{"RED":[{"ID":"A"},{"ID":"B"}],"BLUE":[{"ID":"C"}]}})).unwrap();
    let old = "     FRED     IP  E                    DISK\n     FBLUE    IS  E                    DISK\n     C           ID        DSPLY\n     C                     FORCEBLUE";
    let fixed = [
        print_card(&[(6, "FRED"), (17, "IP   E"), (36, "DISK")]),
        print_card(&[(6, "FBLUE"), (17, "IS   E"), (36, "DISK")]),
        print_card(&[(6, "C"), (12, "ID"), (26, "DSPLY")]),
        print_card(&[(6, "C"), (26, "FORCE"), (36, "BLUE")]),
    ]
    .join("\n");
    for p in [parse_rpg3(old).unwrap(), parse(&fixed).unwrap()] {
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.output(), ["A", "C", "B"]);
        assert!(p.run_with_limit(&f, 3).error.is_some());
    }
    assert!(parse_rpg3(&old.replace("FORCEBLUE", "FORCEOTHER")).is_err());
}
#[test]
fn routed_read() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"workstations":{"DSP":{"formats":{"CARD":{"keys":{"F03":"03"}}},"events":[{"device":"A","format":"CARD","key":"F03"}]}}})).unwrap();
    let old = "     FDSP     CF  E                    WORKSTN\n     C           'A'       ACQ  DSP\n     C           'A'       NEXT DSP\n     C                     READ DSP";
    let fixed = [
        print_card(&[
            (6, "FDSP"),
            (17, "C    E"),
            (36, "WORKSTN"),
            (44, "MAXDEV(*FILE)"),
        ]),
        print_card(&[(6, "C"), (12, "'A'"), (26, "ACQ"), (36, "DSP")]),
        print_card(&[(6, "C"), (12, "'A'"), (26, "NEXT"), (36, "DSP")]),
        print_card(&[(6, "C"), (26, "READ"), (36, "DSP")]),
    ]
    .join("\n");
    for p in [parse_rpg3(old).unwrap(), parse(&fixed).unwrap()] {
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert!(matches!(r.effects.last(),Some(rpgiv_rs::Effect::Input{key,..}) if key=="F03"))
    }
    assert!(
        parse(&fixed.replace("'A'", "'B'"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
}
#[test]
fn legacy_lifecycle() {
    let f: Fixture = serde_json::from_value(serde_json::json!({"calls":{"TASK":{}}})).unwrap();
    let src = "     C                     CALL 'TASK'\n     C                     DEBUG\n     C                     FREE 'TASK'";
    let r = parse_rpg3(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert!(
        matches!(r.effects.as_slice(),[rpgiv_rs::Effect::Call{..},rpgiv_rs::Effect::Dump(_),rpgiv_rs::Effect::Deactivate(k)] if k=="TASK")
    );
    assert!(
        parse_rpg3(src.lines().last().unwrap())
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
}

#[test]
fn file_hooks() {
    let mut f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:WOOD":"     A          R WOODR\n     A            SKU            2A"},"tables":{"WOOD":[{"SKU":"AB"},{"SKU":"CD"}]},"calls":{"DRIVER":{}}})).unwrap();
    let src = "**free\ndcl-f wood extind(*inu1) handler('DRIVER') infsr(fail); if %open(wood); read wood; dsply sku; close wood; endif; begsr fail; dsply 'blocked'; endsr;";
    let p = parse(src).unwrap();
    assert!(p.run(&f).effects.is_empty());
    f.context.insert("*INU1".into(), "1".into());
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["AB"]);
    assert_eq!(
        r.effects
            .iter()
            .filter(|e| matches!(e, rpgiv_rs::Effect::Call { .. }))
            .count(),
        3
    );
    f.calls
        .get_mut("DRIVER")
        .unwrap()
        .insert("READ".into(), "42".into());
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output()[0], "blocked");
    f.calls.clear();
    assert!(p.run(&f).error.is_some());
    let local = "**free\nshow(); show(); dcl-proc show; dcl-pi *n; end-pi; dcl-f wood qualified static; read wood; dsply wood.sku; end-proc;";
    let p = parse(local).unwrap();
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["AB", "CD"]);
    assert!(parse(&local.replace(" qualified", "")).is_err());
}

#[test]
fn raw_inputs() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"tables":{"TAGS":[{"RECORD":"X01A"},{"RECORD":"Y02B"}],"CLOCK":[{"DATE":"2028-12-01","TIME":"18:30:00"}],"TEXTS":[{"CCSID37":"C1F2"}],"WIDE":[{"UTF16":"A🙂"}]}})).unwrap();
    let src="**free
 ctl-opt openopt(*nocvtdata) ccsidcvt(*list) charcounttypes(*utf16);
 dcl-f tags disk(4) keyed(*char:2) keyloc(2);
 dcl-f clock disk(18) datfmt(*eur) timfmt(*iso);
 dcl-f texts disk(2) data(*cvt);
 dcl-f wide disk(4) charcount(*natural);
 dcl-s a char(4); dcl-s b char(18); dcl-s c char(2);
 dcl-ds buf len(4); pair ucs2(2) ccsid(1200) pos(1); end-ds;
 chain '02' tags a; dsply a; read clock b; dsply b; read texts c; dsply c; read wide buf; dsply %trim(pair);";
    let p = parse(src).unwrap();
    assert!(!p.modules()[0].warnings().is_empty());
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["Y02B", "01.12.202818.30.00", "A2", "A"]);
    assert!(parse(&src.replace("keyloc(2)", "keyloc(4)")).is_err());
    assert!(
        parse(&src.replace("*natural", "*stdcharsize"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
    let src = "**free\nctl-opt openopt(*nocvtdata); dcl-f texts disk(2) keyloc(1) keyed(*char:1); dcl-s c char(2); dcl-s bytes char(2); bytes=*allx'C1F2'; read texts c; if c=bytes; dsply 'raw'; endif;";
    assert_eq!(parse(src).unwrap().run(&f).output(), ["raw"]);
}
#[test]
fn converted_dates() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:CAL":"     A          R CALR\n     A            DAY             L"},"tables":{"CAL":[{"DAY":"2028-12-24"}],"RAW":[{"DATE":"2028-13-31"}]}})).unwrap();
    let src = "**free\nctl-opt cvtopt(*datetime) validate(*nodatetime); dcl-f cal; dcl-f raw disk(10) datfmt(*iso); dcl-s x char(10); read cal; dsply day; read raw x; dsply x;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2028-12-24", "2028-13-31"]);
    for bad in ["cvtopt(*datetime)", "validate(*nodatetime)"] {
        assert!(
            parse(&src.replace(bad, ""))
                .unwrap()
                .run(&f)
                .error
                .is_some()
        )
    }
}
#[test]
fn address_order() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:WOOD":"     A          R WOODR\n     A            SKU            2A"},"tables":{"WOOD":[{"SKU":"AB"},{"SKU":"CD"}],"ORDER":[{"HEX":"00000002"},{"HEX":"FFFFFFFF"},{"HEX":"00000001"}]}})).unwrap();
    let src = [
        print_card(&[(6, "FWOOD"), (17, "I    E"), (36, "DISK")]),
        print_card(&[
            (6, "FORDER"),
            (17, "IR   F"),
            (27, "4"),
            (35, "TDISK"),
            (44, "RAFDATA(WOOD)"),
        ]),
        "      /free\n       read wood; dsply sku; read wood; dsply sku;\n      /end-free".into(),
    ]
    .join("\n");
    let r = parse(&src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["CD", "AB"]);
}
#[test]
fn special_device() {
    let f: Fixture = serde_json::from_value(
        serde_json::json!({"calls":{"DEVICE":{}},"tables":{"PORT":[{"RECORD":"YES"}]}}),
    )
    .unwrap();
    let src=["      /free\n       dcl-f port special(3) pgmname('DEVICE') plist(options); dcl-s flag char(1) inz('A'); dcl-s buf char(3);\n      /end-free".into(),print_card(&[(6,"C"),(12,"OPTIONS"),(26,"PLIST")]),print_card(&[(6,"C"),(26,"PARM"),(50,"FLAG")]),"      /free\n       read port buf; dsply buf;\n      /end-free".into()].join("\n");
    let r = parse(&src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["YES"]);
    assert!(
        matches!(&r.effects[0],rpgiv_rs::Effect::Call{name,args} if name=="DEVICE"&&args==&["READ","PORT","A"])
    );
}
#[test]
fn manual_panel() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"workstations":{"SCR":{"formats":{"CARD":{"fields":["C"],"input":["C"],"keys":{"F03":"03"}}},"events":[{"format":"CARD","key":"F03","fields":{"C":"Z"}}]}}})).unwrap();
    let src = "**free\ndcl-f scr workstn(1) pass(*noind); dcl-s c char(1); exfmt card; if not *in03; dsply c; endif;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["Z"]);
    assert!(
        parse(&src.replace("(1) pass", "(2) pass"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
    assert!(parse(&src.replace("pass(*noind)", "")).is_err());
}
#[test]
fn fixed_sizes() {
    let src = "ctl-opt dclopt(*nochgdslen); dcl-ds rec len(9); code char(9) pos(1); end-ds; dcl-s buf char(%size(rec)); dsply %len(buf);";
    assert_eq!(run(src).output(), ["9"]);
    assert!(
        parse(&format!(
            "**free\n{}",
            src.replace("size(rec)", "size(unknown)")
        ))
        .is_err()
    );
}
#[test]
fn alignment() {
    let src = [
        "     H FORMSALIGN(*YES)".into(),
        print_card(&[(6, "FROLL"), (17, "O    F"), (26, "32"), (36, "PRINTER")]),
        print_card(&[(6, "OROLL"), (17, "H"), (22, "1P"), (45, "1")]),
        print_card(&[(6, "O"), (47, "5"), (53, "'START'")]),
    ]
    .join("\n");
    let f = Fixture {
        context: [("ALIGN:ROLL".into(), "3".into())].into(),
        ..Default::default()
    };
    for (s, n) in [("*YES", 3), ("*NO", 1)] {
        let r = parse(&src.replace("*YES", s)).unwrap().run(&f);
        assert_eq!(printed(&r).len(), n)
    }
}
#[test]
fn local_policy() {
    let mut p = parse("**free\nctl-opt aut(*exclude) alwupd(*yes); dsply 'initial';").unwrap();
    let mut f = Fixture::default();
    f.context.insert("AUTHORITY".into(), "*PUBLIC".into());
    assert!(p.run(&f).error.unwrap().contains("excluded"));
    let src = "**free\nctl-opt aut(*use) alwupd(*no) text('Demo') copyright('First') copyright('Second') indent('..');\nif *on;\ndsply 'new';\nendif;";
    p.update_local(parse(src).unwrap()).unwrap();
    assert!(
        p.update_local(parse("**free\ndsply 'bad';").unwrap())
            .is_err()
    );
    f.observe = vec!["*MODULE.TEXT".into(), "*MODULE.COPYRIGHT".into()];
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["new"]);
    assert_eq!(r.observed["*MODULE.TEXT"], "Demo");
    assert_eq!(r.observed["*MODULE.COPYRIGHT"], "First\nSecond");
    assert!(p.statement_listing().contains(&"..4".to_owned()));
}
#[test]
fn allocation_and_binding() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"calls":{"A/GET":{"$RETURN":"8"},"B/GET":{"$RETURN":"5"}},"observe":["*HEAP.TERASPACE","*HEAP.SNGLVL"]})).unwrap();
    for (dirs, model, val, n) in [
        ("'A':'B'", "*teraspace", "8", "1"),
        ("'B':'A'", "*snglvl", "5", "0"),
    ] {
        let src = format!(
            "**free\nctl-opt bnddir({dirs}) alloc({model}); dcl-pr number int(10) extproc('GET'); end-pr; dcl-s p pointer; p=%alloc(2); dsply number(); dealloc(n) p;"
        );
        let p = parse(&src).unwrap();
        let deps = p.dependencies(&f).unwrap();
        assert!(deps.dependencies["calls"].contains(if val == "8" { "A/GET" } else { "B/GET" }));
        let r = p.run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.output(), [val]);
        assert_eq!(r.observed["*HEAP.TERASPACE"], n);
        assert_ne!(r.observed["*HEAP.SNGLVL"], n);
    }
}
#[test]
fn instance_method() {
    let src = "**free\ndcl-pr visit ind extproc(*java:'Shape':'inspect'); end-pr; dsply visit(); dcl-proc inspect export; dcl-pi *n ind; end-pi; dcl-s me object(*java:'Shape'); me=%this; return me<>*null and me=%this; end-proc;";
    let p = parse(src).unwrap();
    let mut f = Fixture::default();
    assert!(p.run(&f).error.unwrap().contains("receiver"));
    f.context.insert("JAVA:Shape:inspect".into(), "7".into());
    assert!(p.dependencies(&f).unwrap().dependencies["context"].contains("JAVA:Shape:inspect"));
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1"]);
    assert!(
        parse(&src.replace("object(*java:'Shape')", "object(*java:'Other')"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
    assert!(
        parse("**free\ndsply %this;")
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("instance")
    );
}
#[test]
fn class_card() {
    let src = [
        print_card(&[
            (6, "DREF"),
            (24, "S"),
            (40, "O"),
            (44, "CLASS(*JAVA:'Shape')"),
        ]),
        "      /free".into(),
        "       ref=*null; dsply ref=*null;".into(),
        "      /end-free".into(),
    ]
    .join("\n");
    let r = parse(&src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["1"]);
    assert!(parse(&src.replace("CLASS", "OTHER")).is_err());
}
#[test]
fn file_parameter() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:WOOD":"     A          R WOODR\n     A            SKU            2A"},"tables":{"BOX":[{"SKU":"AB"},{"SKU":"CD"}]}})).unwrap();
    let src = "**free\ndcl-f model template qualified extdesc('WOOD') rename(woodr:item); dcl-f stock likefile(model) extfile('BOX'); take(stock); read stock.item; dsply stock.sku; dcl-proc take; dcl-pi *n; input likefile(model); end-pi; read input; dsply input.sku; end-proc;";
    let p = parse(src).unwrap();
    let info = p.dependencies(&f).unwrap();
    assert!(info.missing.is_empty(), "{:?}", info.missing);
    let r = p.run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["AB", "CD"]);
    assert!(
        parse(&src.replace("woodr:item", "bad:item"))
            .unwrap()
            .run(&f)
            .error
            .is_some()
    );
    let bad = parse(&src.replace("input likefile(model)", "input likefile(other)")).unwrap();
    assert!(bad.run(&f).error.unwrap().contains("incompatible file"));
}
#[test]
fn external_names() {
    let mut f = Fixture::default();
    f.members.insert("DDS:WOOD".into(),format!("     A          R WOODR\n{:<44}ALIAS(LONGNAME)\n     A            XYCODE         2A\n     A            XYNOTE         2A","     A            XYNO           2A"));
    let src = "**free\ndcl-ds info extname('WOOD') qualified alias prefix(p_:2); local extfld('XYNOTE'); end-ds; info.p_longname='AB'; info.p_code='CD'; info.local='EF'; dsply info.p_longname+info.p_code+info.local;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["ABCDEF"]);
    for bad in ["UNKNOWN", "XYCODE"] {
        assert!(
            parse(&src.replace("XYNOTE", bad))
                .unwrap()
                .run(&f)
                .error
                .is_some()
        )
    }
}
#[test]
fn var_ref() {
    let src = "**free\ndcl-s text char(2) inz('AB'); change(text); dsply text; dcl-proc change; dcl-pi *n; arg char(9) options(*varsize); end-pi; arg='XY'; end-proc;";
    let r = parse(src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["XY"]);
    assert!(
        parse(&src.replace(" options(*varsize)", ""))
            .unwrap()
            .run(&Fixture::default())
            .error
            .is_some()
    )
}
#[test]
fn define_card() {
    let src = "     D field           S              9P 0\n     C     *LIKE         DEFINE    FIELD         KEYVAL\n     C                   EVAL      keyval = 42\n     C     keyval        DSPLY";
    let r = parse(src).unwrap().run(&Fixture::default());
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["42"]);
    assert!(parse(&src.replace("*LIKE", "*BAD ")).is_err());
}
#[test]
fn job_policy() {
    let mut f = Fixture {
        observe: vec!["*MODULE.ACTGRP".into()],
        deny: vec!["*USER:CALL:SEND".into()],
        ..Default::default()
    };
    f.context.insert("ACTGRP".into(), "TEST".into());
    for (opt, group) in [
        ("dftactgrp(*no) actgrp(*caller)", "TEST"),
        ("dftactgrp(*yes)", "*DFTACTGRP"),
    ] {
        let src = format!("**free\nctl-opt {opt} usrprf(*owner); callp send('ok');");
        let r = parse(&src).unwrap().run(&f);
        assert_eq!(r.error, None);
        assert_eq!(r.observed["*MODULE.ACTGRP"], group);
        assert!(
            parse(&src.replace("*owner", "*user"))
                .unwrap()
                .run(&f)
                .error
                .unwrap()
                .contains("permission")
        );
    }
}
#[test]
fn strict_keys() {
    let f:Fixture=serde_json::from_value(serde_json::json!({"members":{"DDS:WOOD":"     A          R WOODR\n     A            ID             3P 0\n     A          K ID"},"tables":{"WOOD":[{"ID":"2"}]}})).unwrap();
    let src = "**free\nctl-opt expropts(*strictkeys); dcl-f wood keyed; dcl-s id2 packed(3:0) inz(2); chain (id2) wood; dsply id;";
    let r = parse(src).unwrap().run(&f);
    assert_eq!(r.error, None);
    assert_eq!(r.output(), ["2"]);
    assert!(
        parse(&src.replace("packed(3", "packed(4"))
            .unwrap()
            .run(&f)
            .error
            .unwrap()
            .contains("strict key")
    );
}
