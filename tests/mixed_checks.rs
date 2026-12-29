use rpgiv_rs::check::{Catalog, Options, Unit, check};
const FILE: &str = "     FSTOCK     IF   E           K DISK";
fn scan(src: &str, width: usize) -> Unit {
    let mut cat = Catalog::default();
    cat.add_dds("STOCK",&format!("     A          R RF\n     A            CLAVE          9P 0\n     A            ARG        {width:5}P 0\n     A          K CLAVE")).unwrap();
    check(
        "demo.rpgle",
        src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    )
}
fn ids(u: &Unit) -> Vec<&str> {
    u.findings
        .iter()
        .map(|f| f.ibm_message.unwrap_or(f.rule))
        .collect()
}
fn c(a: &str, op: &str, b: &str, r: &str) -> String {
    format!("     C     {a:<14}{op:<10}{b:<14}{r}")
}
fn d(name: &str, ty: &str, keys: &str) -> String {
    let w = if ty.ends_with('A') { 15 } else { 17 };
    format!(
        "     D{name:<15}  S {ty:>w$}{:pad$}{keys}",
        "",
        pad = 18 - w
    )
}
#[test]
fn mixed_key_list_and_single() {
    for call in [
        c("LISTA", "CHAIN", "STOCK", ""),
        "      /free\n       chain lista stock;\n      /end-free".into(),
    ] {
        let src = format!(
            "{FILE}\n{}\n{}\n{call}",
            c("LISTA", "KLIST", "", ""),
            c("", "KFLD", "", "ARG")
        );
        assert_eq!(ids(&scan(&src, 12)), ["RNF7073"]);
        assert!(ids(&scan(&src, 9)).is_empty());
        assert_eq!(ids(&scan(&src.replace("ARG", "MISSING"), 9)), ["RNF7030"]);
    }
    for call in [
        c("ARG", "CHAIN", "RF", ""),
        "       chain arg stock;".into(),
    ] {
        let src = format!("{FILE}\n{call}");
        assert_eq!(ids(&scan(&src, 12)), ["RNF7078"]);
        assert!(ids(&scan(&src, 9)).is_empty());
    }
}
#[test]
fn fixed_lookup_and_time() {
    for (left, right, valid) in [("12A", "4A", "4A"), ("4S 0", "9P 0", "9P 0")] {
        let source = |t| {
            format!(
                "{}\n{}\n{:<74}01",
                d("ELEM", t, ""),
                d("ARR", right, "DIM(5)"),
                c("ELEM", "LOOKUP", "ARR", "")
            )
        };
        assert_eq!(ids(&scan(&source(left), 9)), ["RNF7021"]);
        assert!(ids(&scan(&source(valid), 9)).is_empty());
    }
    for t in ["6P 0", "12P 0", "14P 0", "9P 0"] {
        let src = format!("{}\n{}", d("RECIBO", t, ""), c("", "TIME", "", "RECIBO"));
        assert_eq!(
            ids(&scan(&src, 9)),
            if t == "9P 0" { vec!["RNF7056"] } else { vec![] }
        );
    }
}
#[test]
fn input_rename_and_output_field() {
    let source = |out| {
        format!(
            "{FILE}\n{}\n     IRF\n     I              {:<28}ALIAS\n     ORF        E\n     O                       {out}",
            d("ALIAS", "9P 0", ""),
            "ARG"
        )
    };
    let u = scan(&source("ALIAS"), 12);
    assert_eq!(ids(&u), ["RNF6033", "RNF7408"]);
    assert!(u.incomplete.iter().any(|g| g.check == "io-specifications"));
    assert!(ids(&scan(&source("ALIAS"), 9)).is_empty());
    assert_eq!(ids(&scan(&source("UNKNOWN"), 9)), ["RNF7030"]);
}

#[test]
fn compound_keys_follow_logical_key_order_and_fixed_result_lengths() {
    let mut cat = Catalog::default();
    cat.add_dds("BASE","     A          R RF\n     A            SHORT          2P 0\n     A            LONG          12P 0").unwrap();
    cat.add_dds(
        "STOCK",
        &format!(
            "{:<44}PFILE(BASE)\n     A          K LONG\n     A          K SHORT",
            "     A          R RF"
        ),
    )
    .unwrap();
    let source = |a, b| {
        format!(
            "{FILE}\n{}\n{}\n{}\n       chain liste stock;",
            c("LISTE", "KLIST", "", ""),
            c("", "KFLD", "", a),
            c("", "KFLD", "", b)
        )
    };
    let run = |src: &str| {
        check(
            "test.rpgle",
            src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let bad = run(&source("SHORT", "LONG"));
    assert_eq!(ids(&bad), ["RNF7073", "RNF7073"]);
    assert!(ids(&run(&source("LONG", "SHORT"))).is_empty());
    let declared = |w| {
        format!(
            "{FILE}\n{:<63}{w:5} 0\n       chain localkey stock;",
            c("", "Z-ADD", "1", "LOCALKEY")
        )
    };
    assert_eq!(ids(&run(&declared(9))), ["RNF7078"]);
    assert!(ids(&run(&declared(12))).is_empty());
}

#[test]
fn free_key_after_fixed_declaration_and_catalog_without_types() {
    let src = format!(
        "{FILE}\n{}\n       chain localkey stock;",
        d("LOCALKEY", "12P 0", "")
    );
    assert_eq!(ids(&scan(&src, 9)), ["RNF7078"]);
    let mut cat = Catalog::default();
    cat.add_json(r#"{"STOCK":{"RF":["CLAVE"]}}"#).unwrap();
    let u = check(
        "test.rpgle",
        &src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert!(u.findings.is_empty());
}

#[test]
fn global_define_resolves_before_and_after_kfld_across_procedures() {
    let list = format!(
        "{}\n{}",
        c("LISTA", "KLIST", "", ""),
        c("", "KFLD", "", "ALIAS")
    );
    let define = c("*LIKE", "DEFINE", "ARG", "ALIAS");
    for cards in [format!("{define}\n{list}"), format!("{list}\n{define}")] {
        for (key, code) in [("lista", "RNF7073"), ("alias", "RNF7078")] {
            let src = format!(
                "{FILE}\n{cards}\n       dcl-proc work;\n       chain {key} stock;\n       end-proc;"
            );
            assert!(
                ids(&scan(&src, 9)).is_empty(),
                "{:#?}",
                scan(&src, 9).findings
            );
            assert_eq!(ids(&scan(&src, 12)), [code]);
        }
    }
}

#[test]
fn output_array_uses_the_declared_base_name() {
    let mut src = format!("{}\n     OREPORT    E", d("ARR", "4A", "DIM(4)"));
    for i in 1..=4 {
        src.push_str(&format!("\n     O                       ARR({i})"));
    }
    assert!(ids(&scan(&src, 9)).is_empty());
    src.push_str("\n     O                       ABSENT(1)");
    assert_eq!(ids(&scan(&src, 9)), ["RNF7030"]);
}

#[test]
fn mixed_unit_resolves_eighteen_key_fields_one_direct_key_and_five_outputs() {
    let mut src = format!("{FILE}\n{}", d("ARR", "4A", "DIM(5)"));
    for i in 1..=18 {
        let key = format!("A{i}");
        let define = c("*LIKE", "DEFINE", "ARG", &key);
        if i % 2 == 0 {
            src.push_str(&format!("\n{define}"));
        }
        src.push_str(&format!(
            "\n{}\n{}\n{}",
            c(&format!("LIST{i}"), "KLIST", "", ""),
            c("", "KFLD", "", &key),
            c(&format!("LIST{i}"), "CHAIN", "STOCK", "")
        ));
        if i % 2 != 0 {
            src.push_str(&format!("\n{define}"));
        }
    }
    src.push_str("\n     OREPORT    E");
    for i in 1..=5 {
        src.push_str(&format!("\n     O                       ARR({i})"));
    }
    src.push_str("\n       dcl-proc readOne;\n       chain a1 stock;\n       end-proc;");
    let good = scan(&src, 9);
    assert!(good.findings.is_empty(), "{:?}", good.findings);
    let bad = scan(&src, 12);
    assert_eq!(ids(&bad).iter().filter(|m| **m == "RNF7073").count(), 18);
    assert_eq!(ids(&bad).iter().filter(|m| **m == "RNF7078").count(), 1);
}

fn external_keys(src: &str, width: usize) -> Unit {
    let mut cat = Catalog::default();
    cat.add_dds(
        "CLIENTE",
        "     A          R INPUTREC\n     A            CODIGO        12P 0",
    )
    .unwrap();
    cat.add_dds("PEDIDOS",&format!("     A          R ORDREC\n     A            ID         {width:5}P 0\n     A          K ID")).unwrap();
    check(
        "demo.rpgle",
        src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    )
}
const ORDERS: &str = "     FPEDIDOS   IF   E           K DISK";
const INPUT: &str = "     D CLIENTE       E DS                  EXTNAME(CLIENTE) INZ";
#[test]
fn fixed_external_ds_supplies_simple_key_types_in_mixed_code() {
    let src = format!(
        "{ORDERS}\n{INPUT}\n       setll codigo pedidos;
       reade(n) codigo pedidos;
       reade(n) codigo pedidos;
       setll codigo pedidos;
       reade(n) codigo pedidos;
{}",
        c("CODIGO", "CHAIN(N)", "PEDIDOS", "")
    );
    let bad = external_keys(&src, 9);
    assert_eq!(ids(&bad), ["RNF7078"; 6]);
    assert_eq!(
        bad.findings.iter().map(|f| f.at.line).collect::<Vec<_>>(),
        [3, 4, 5, 6, 7, 8]
    );
    assert!(ids(&external_keys(&src, 12)).is_empty());
    assert!(
        ids(&external_keys(&src.replace(" INZ", " QUALIFIED INZ"), 9))
            .iter()
            .all(|id| *id != "RNF7078")
    );
}
#[test]
fn global_define_with_local_file_checks_keys_without_exposing_file_fields() {
    let src = format!(
        "{INPUT}\n{}\n       dcl-proc work;
       dcl-f pedidos keyed;
       dcl-ds row likerec(ordrec:*input);
       chain alias pedidos row;
       end-proc;",
        c("*LIKE", "DEFINE", "CODIGO", "ALIAS")
    );
    assert_eq!(ids(&external_keys(&src, 9)), ["RNF7078"]);
    assert!(ids(&external_keys(&src, 12)).is_empty());
    assert_eq!(
        ids(&external_keys(&src.replace("chain alias", "chain id"), 12)),
        ["RNF7030"]
    );
}
#[test]
fn external_alias_supplies_klist_type_for_each_use() {
    let src = format!(
        "{ORDERS}\n{INPUT}\n{}\n{}\n{}\n       chain lista pedidos;\n       setll lista pedidos;",
        c("LISTA", "KLIST", "", ""),
        c("", "KFLD", "", "ALIAS"),
        c("*LIKE", "DEFINE", "CODIGO", "ALIAS")
    );
    assert_eq!(ids(&external_keys(&src, 9)), ["RNF7073"; 2]);
    assert!(ids(&external_keys(&src, 12)).is_empty());
}

#[test]
fn one_shared_definition_can_conflict_with_several_input_sites() {
    let src = format!(
        "{FILE}\n{}\n     IRF\n     I              {:<28}SHARED\n     I              {:<28}SHARED",
        d("SHARED", "4P 0", ""),
        "CLAVE",
        "ARG"
    );
    let u = scan(&src, 12);
    assert_eq!(ids(&u), ["RNF6033", "RNF7408", "RNF7408"]);
    assert_eq!(u.findings[0].at.line, 2);
    for (i, f) in u.findings.iter().skip(1).enumerate() {
        assert_eq!(f.at.line, 4 + i);
        assert_eq!(f.declared_at.as_ref().unwrap().line, 2);
    }
}
#[test]
fn external_field_rename_and_prefix_preserve_key_attributes() {
    for (definition, key) in [
        (
            "dcl-ds base extname('CLIENTE') prefix('X');\nend-ds;",
            "xcodigo",
        ),
        (
            "dcl-ds base extname('CLIENTE');\nrenamed extfld('CODIGO');\nend-ds;",
            "renamed",
        ),
    ] {
        let src = format!("**free\ndcl-f pedidos keyed;\n{definition}\nchain {key} pedidos;");
        assert_eq!(ids(&external_keys(&src, 9)), ["RNF7078"]);
        assert!(ids(&external_keys(&src, 12)).is_empty());
    }
}

#[test]
fn nullable_key_indicator_preserves_list_order() {
    let mut cat = Catalog::default();
    cat.add_dds("STOCK","     A          R RF\n     A            FIRST          9P 0       ALWNULL\n     A            SECOND         4P 0\n     A          K FIRST\n     A          K SECOND").unwrap();
    let run = |w1, w2| {
        let src = format!(
            "     H                                     ALWNULL(*USRCTL)\n{FILE}\n{}\n{}\n{}\n{}\n{}\n       chain seq stock;",
            d("A1", w1, ""),
            d("A2", w2, ""),
            c("SEQ", "KLIST", "", ""),
            c("", "KFLD", "*IN01", "A1"),
            c("", "KFLD", "", "A2")
        );
        check(
            "demo.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    assert_eq!(ids(&run("4P 0", "9P 0")), ["RNF7073", "RNF7073"]);
    assert_eq!(run("9P 0", "4P 0").findings.len(), 0);
    assert_eq!(run("9P 0", "7P 0").findings[0].at.line, 7);
}

#[test]
fn key_types_follow_unqualified_like_members_and_delete() {
    let src = "**free\ndcl-f stock keyed usage(*input:*delete);\ndcl-ds work;\nitem like(arg);\nend-ds;\nchain item stock;\ndelete item stock;";
    assert_eq!(ids(&scan(src, 12)), ["RNF7078", "RNF7078"]);
    assert!(scan(src, 9).findings.is_empty());
}
#[test]
fn unrenamed_external_input_length_conflict() {
    let src = format!("{FILE}\n{}", d("ARG", "9P 0", ""));
    let bad = scan(&src, 12);
    assert!(ids(&bad).contains(&"RNF7408"));
    assert!(scan(&src, 9).findings.is_empty());
}

#[test]
fn renamed_global_controls_both_direct_and_inherited_local_searches() {
    let run = |width, first: bool| {
        let mut cat = Catalog::default();
        cat.add_dds(
            "MASTER",
            &format!("     A          R MASTERREC\n     A            EXTID      {width:5}P 0"),
        )
        .unwrap();
        for (name, fmt) in [
            ("OTHER", "OTHERREC"),
            ("INDEX", "INDEXREC"),
            ("FICHERO", "FORMATO1"),
        ] {
            cat.add_dds(name,&format!("     A          R {fmt}\n     A            GLOBALID       9P 0\n     A          K GLOBALID")).unwrap();
        }
        let master = "     FMASTER    IF   E             DISK";
        let other = "     FOTHER     IF   E           K DISK";
        let (a, b) = if first {
            (master, other)
        } else {
            (other, master)
        };
        let src=format!("{a}\n{b}\n     FINDEX     IF   E           K DISK\n     IMASTERREC\n     I              {:<28}GLOBALID\n{}\n{}\n       dcl-proc work;
       dcl-f fichero keyed rename(formato1:formato2);
       dcl-ds ds likerec(formato2:*input);
       chain aliasid formato2 ds;
       end-proc;","EXTID",c("*LIKE","DEFINE","GLOBALID","ALIASID"),c("GLOBALID","CHAIN","INDEX",""));
        check(
            "demo.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    for first in [true, false] {
        let bad = run(12, first);
        let lines = bad
            .findings
            .iter()
            .filter(|f| f.ibm_message == Some("RNF7078"))
            .map(|f| f.at.line)
            .collect::<Vec<_>>();
        assert_eq!(lines, [7, 11], "{:#?}", bad.findings);
        assert_eq!(ids(&bad).iter().filter(|m| **m == "RNF7408").count(), 2);
        assert!(run(9, first).findings.is_empty());
    }
}

#[test]
fn conflicting_external_widths_are_checked_at_the_actual_call_sites() {
    let run = |num, text, first: bool| {
        let mut cat = Catalog::default();
        cat.add_dds("BASE","     A          R BASEREC\n     A            GNUM           9P 0\n     A            GTEXT         25A\n     A          K GNUM").unwrap();
        cat.add_dds(
            "NUMBERS",
            &format!("     A          R NUMREC\n     A            NUM        {num:5}P 0"),
        )
        .unwrap();
        cat.add_dds(
            "WORDS",
            &format!("     A          R TEXTREC\n     A            TXT        {text:5}A"),
        )
        .unwrap();
        cat.add_dds("TEXTKEY","     A          R SEARCHREC\n     A            TERM          25A\n     A          K TERM").unwrap();
        cat.add_dds("LOCALFILE","     A          R ORIGINAL\n     A            GNUM           9P 0\n     A          K GNUM").unwrap();
        let base = "     FBASE      IF   E           K DISK";
        let numbers = "     FNUMBERS   IF   E             DISK";
        let (a, b) = if first {
            (base, numbers)
        } else {
            (numbers, base)
        };
        let src=format!("{a}\n     FWORDS     IF   E             DISK\n{b}\n     INUMREC\n     I              {:<28}GNUM\n     ITEXTREC\n     I              {:<28}GTEXT\n{}\n{}\n       dcl-proc work;
       dcl-f localfile keyed rename(original:renamed);
       dcl-ds row likerec(renamed:*input);
       chain(n) aliasid renamed row;
       end-proc;
       dcl-proc search;
       dcl-pi *n;
         ide like(gtext) const;
       end-pi;
       dcl-f textkey keyed;
       dcl-ds foundrow likerec(searchrec:*input);
       chain ide textkey foundrow;
       end-proc;","NUM","TXT",c("*LIKE","DEFINE","GNUM","ALIASID"),c("GNUM","CHAIN","BASE",""));
        check(
            "demo.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    for first in [true, false] {
        let u = run(12, 12, first);
        let lines = |u: &Unit| {
            u.findings
                .iter()
                .filter(|f| f.ibm_message == Some("RNF7078"))
                .map(|f| f.at.line)
                .collect::<Vec<_>>()
        };
        assert_eq!(lines(&u), [9, 13]);
        assert_eq!(
            u.warnings
                .iter()
                .map(|w| (w.ibm_message, w.at.line))
                .collect::<Vec<_>>(),
            [("RNF5277", 13)]
        );
        let checks = &u.key_trace.checks;
        assert_eq!(checks.len(), 3);
        assert_eq!(checks[1].target, "RENAMED");
        assert_eq!(checks[1].actual.as_deref(), Some("PACKED(12:0)"));
        assert_eq!(checks[1].expected.as_deref(), Some("PACKED(9:0)"));
        assert_eq!(checks[2].status, "match");
        assert_eq!(checks[2].actual.as_deref(), Some("CHAR(25)"));
        assert!(lines(&run(9, 12, first)).is_empty());
        assert!(run(9, 25, first).findings.is_empty());
    }
}

#[test]
fn trace_distinguishes_a_parenthesized_key_from_unknown_operands_and_targets() {
    let u = scan(
        &format!(
            "{FILE}\n       chain(n) (arg) rf;\n       chain unknown stock;\n       chain arg missing;"
        ),
        12,
    );
    let statuses = u
        .key_trace
        .checks
        .iter()
        .map(|c| c.status)
        .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        ["convertible", "unknown_operand_type", "unknown_target"]
    );
    assert_eq!(
        u.findings
            .iter()
            .filter(|f| f.ibm_message == Some("RNF7078"))
            .count(),
        0
    );
}

#[test]
fn repeated_fixed_list_uses_keep_individual_lock_warnings() {
    use rpgiv_rs::check::Occurrence;
    let src = format!(
        "{FILE}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n       chain(n) keys stock;\n       reade keys stock;",
        c("KEYS", "KLIST", "", ""),
        c("", "KFLD", "", "ARG"),
        c("KEYS", "CHAIN(N)", "STOCK", ""),
        c("KEYS", "CHAIN", "STOCK", ""),
        c("KEYS", "READE(N)", "RF", ""),
        c("KEYS", "READE", "RF", ""),
        c("KEYS", "SETLL", "STOCK", "")
    );
    let u = scan(&src, 12);
    assert_eq!(ids(&u), ["RNF7073"; 7]);
    assert_eq!(
        u.findings
            .iter()
            .map(|f| f.used_at.as_ref().unwrap().line)
            .collect::<Vec<_>>(),
        [4, 5, 6, 7, 8, 9, 10]
    );
    assert_eq!(
        u.findings
            .iter()
            .filter(|f| matches!(f.occurrence, Occurrence::Repeated))
            .count(),
        5
    );
    assert_eq!(
        u.warnings
            .iter()
            .map(|w| (w.at.line, w.ibm_message, w.severity))
            .collect::<Vec<_>>(),
        [(4, "RNF5277", 10), (6, "RNF5277", 10), (9, "RNF5277", 10)]
    );
    let good = scan(&src, 9);
    assert!(good.findings.is_empty());
    assert_eq!(good.warnings.len(), 3);
    assert!(
        scan(&src.replace("IF   E", "UF   E"), 9)
            .warnings
            .is_empty()
    );
}

#[test]
fn shared_input_name_has_one_conflict_and_one_consequence_per_short_file() {
    use rpgiv_rs::check::Occurrence;
    let mut cat = Catalog::default();
    for (file, width) in [("LONGFILE", 12), ("SHORTONE", 9), ("SHORTTWO", 9)] {
        cat.add_dds(file,&format!("     A          R R{file}\n     A            IDENT      {width:5}P 0\n     A          K IDENT")).unwrap();
    }
    let src = "**free
dcl-f shortone keyed;
dcl-f longfile keyed;
dcl-f shorttwo keyed;
chain(n) ident shortone;
reade ident shorttwo;
chain ident longfile;";
    let u = check(
        "shared.rpgle",
        src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert_eq!(
        ids(&u),
        ["RNF7408", "RNF6033", "RNF7408", "RNF7078", "RNF7078"]
    );
    for i in [0, 2] {
        assert!(matches!(u.findings[i].occurrence, Occurrence::Derived));
        assert_eq!(u.findings[i].declared_at.as_ref().unwrap().line, 3);
    }
    assert_eq!(u.warnings.len(), 1);
    assert_eq!(u.warnings[0].at.line, 5);
}

#[test]
fn parenthesized_numeric_keys_allow_conversion_unless_strict() {
    let src = format!(
        "{FILE}\n{}\n     Pwork             B\n     Dwork             PI\n     D @arg                                LIKE(p12) CONST\n       setll (@arg) stock;\n       reade(n) (@arg) stock;\n       setll @arg stock;\n       reade(n) @arg stock;\n     Pwork             E",
        d("P12", "12P 0", "")
    );
    let u = scan(&src, 9);
    assert_eq!(
        u.findings
            .iter()
            .filter(|f| f.ibm_message == Some("RNF7078"))
            .map(|f| f.at.line)
            .collect::<Vec<_>>(),
        [8, 9],
        "{:?}",
        u.key_trace
    );
    for ctl in [
        "       ctl-opt expropts(*strictkeys);",
        "     H EXPROPTS(*STRICTKEYS)",
    ] {
        assert_eq!(ids(&scan(&format!("{ctl}\n{src}"), 9)), ["RNF7078"; 4]);
    }
}

#[test]
fn external_define_across_files_and_renamed_local_receiver() {
    let mut cat = Catalog::default();
    cat.add_dds(
        "BASE",
        "     A          R BASEREC\n     A            SOURCE        12P 0",
    )
    .unwrap();
    for name in ["ONE", "TWO", "THREE"] {
        cat.add_dds(name,&format!("     A          R R{name}\n     A            ID             9P 0\n     A          K ID")).unwrap();
    }
    let mut src = format!(
        "     FBASE      IF   E             DISK\n     FONE       IF   E           K DISK\n     FTWO       IF   E           K DISK\n{}\n{}\n{}",
        c("*LIKE", "DEFINE", "SOURCE", "@DERIVED"),
        c("KEYS", "KLIST", "", ""),
        c("", "KFLD", "", "@DERIVED")
    );
    for i in 0..26 {
        src.push_str(&format!(
            "\n{}",
            c(
                "KEYS",
                ["CHAIN", "READE", "SETLL"][i % 3],
                ["ONE", "TWO"][i % 2],
                ""
            )
        ));
    }
    src.push_str("\n       dcl-proc work;\n       dcl-f three keyed rename(rthree:localrec);\n       dcl-ds row likerec(localrec:*input);\n       chain @derived localrec row;\n       end-proc;");
    let run = |text: &str| {
        check(
            "keys.rpgle",
            text,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let u = run(&src);
    assert_eq!(ids(&u).iter().filter(|id| **id == "RNF7073").count(), 26);
    assert_eq!(ids(&u).last(), Some(&"RNF7078"));
    assert_eq!(u.key_trace.klist_mismatch_uses, 26);
    assert_eq!(u.key_trace.checks.len(), 27);
    assert!(
        u.key_trace
            .checks
            .iter()
            .all(|c| c.like_source.as_deref() == Some("SOURCE"))
    );
    assert!(
        u.key_trace
            .checks
            .iter()
            .all(|c| c.actual.as_deref() == Some("PACKED(12:0)"))
    );
}

#[test]
fn parenthesized_character_keys_use_each_procedures_parameter_type() {
    let mut cat = Catalog::default();
    cat.add_dds(
        "T",
        "     A          R RT\n     A            K             12A\n     A          K K",
    )
    .unwrap();
    let source = "**free
dcl-f T keyed usage(*input);
dcl-proc first;
dcl-pi *n;
valor char(8) const;
end-pi;
setll (valor) T;
end-proc;
dcl-proc second;
dcl-pi *n;
valor char(8) const;
end-pi;
reade(n) (valor) T;
end-proc;";
    let run = |s: &str| {
        check(
            "probe.rpgle",
            s,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    let good = run(source);
    assert!(good.findings.is_empty(), "{:?}", good.findings);
    assert_eq!(good.warnings.len(), 1);
    assert_eq!(good.warnings[0].ibm_message, "RNF5277");
    assert_eq!(
        ids(&run(&source.replace("(valor)", "valor"))),
        ["RNF7078"; 2]
    );
    assert_eq!(
        ids(&run(&source.replace("char(8)", "packed(8:0)"))),
        ["RNF7078"; 2]
    );
    let strict = source.replace("**free", "**free\nctl-opt expropts(*strictkeys);");
    assert!(run(&strict).findings.is_empty());
    assert_eq!(
        ids(&run(&strict.replace("char(8)", "char(15)"))),
        ["RNF7078"; 2]
    );
}

#[test]
fn expression_list_checks_each_named_operand_in_key_order() {
    let mut cat = Catalog::default();
    cat.add_dds("STOCK","     A          R REC\n     A            ID             9P 0\n     A            REGION        12A\n     A          K ID\n     A          K REGION").unwrap();
    let src = "**free
dcl-f stock keyed;
dcl-s number packed(12:0);
dcl-s area char(8);
chain (number:area) stock;
chain (area:number) stock;";
    let u = check(
        "multi.rpgle",
        src,
        &|_: &str, _: &str| None,
        &cat,
        &Options::default(),
    );
    assert_eq!(ids(&u), ["RNF7078"; 2]);
    assert!(u.findings.iter().all(|f| f.at.line == 6));
    assert_eq!(u.key_trace.checks[1].key, "AREA");
    assert_eq!(u.key_trace.checks[1].status, "convertible");
}

#[test]
fn define_type_is_not_lost_to_a_same_named_implicit_input() {
    let run = |source_width, reverse| {
        let mut cat = Catalog::default();
        cat.add_dds(
            "BASE",
            &format!("     A          R RB\n     A            SOURCE     {source_width:5}P 0"),
        )
        .unwrap();
        for file in ["ONE", "TWO", "THREE"] {
            cat.add_dds(file,&format!("     A          R R{file}\n     A            DERIVED        9P 0\n     A          K DERIVED")).unwrap();
        }
        let mut files = [
            "     FBASE      IF   E             DISK",
            "     FONE       IF   E           K DISK",
            "     FTWO       IF   E           K DISK",
        ];
        if reverse {
            files.reverse();
        }
        let mut src = format!(
            "{}\n{}\n{}\n{}",
            files.join("\n"),
            c("*LIKE", "DEFINE", "SOURCE", "DERIVED"),
            c("SEARCH", "KLIST", "", ""),
            c("", "KFLD", "", "DERIVED")
        );
        for i in 0..26 {
            src.push_str(&format!(
                "\n{}",
                c(
                    "SEARCH",
                    ["CHAIN", "SETLL", "READE"][i % 3],
                    ["ONE", "RONE", "TWO", "RTWO"][i % 4],
                    ""
                )
            ));
        }
        src.push_str("\n       dcl-proc work;\n       dcl-f three keyed rename(rthree:renamed);\n       dcl-ds row likerec(renamed:*input);\n       chain derived renamed row;\n       end-proc;");
        check(
            "same.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        )
    };
    for reverse in [false, true] {
        let u = run(12, reverse);
        assert_eq!(u.key_trace.klist_mismatch_uses, 26);
        let checks = &u.key_trace.checks;
        assert_eq!(checks.len(), 27);
        for (i, check) in checks.iter().enumerate() {
            assert_eq!(check.declared_at.as_ref().unwrap().line, 4);
            assert_eq!(
                check.type_origin.as_ref().unwrap().line,
                if reverse { 3 } else { 1 }
            );
            assert_eq!(
                check.target_file.as_deref(),
                Some(if i == 26 {
                    "THREE"
                } else if i % 4 < 2 {
                    "ONE"
                } else {
                    "TWO"
                })
            );
        }
        assert_eq!(u.key_trace.klist_additional_mismatches, 0);
        assert_eq!(ids(&u).iter().filter(|&&id| id == "RNF7078").count(), 1);
        assert_eq!(ids(&u).iter().filter(|&&id| id == "RNF7408").count(), 2);
        assert!(run(9, reverse).findings.is_empty());
    }
}

#[test]
fn unresolved_define_does_not_borrow_an_implicit_type() {
    let src = format!(
        "{FILE}\n{}\n       chain arg stock;",
        c("*LIKE", "DEFINE", "NOTFOUND", "ARG")
    );
    let u = scan(&src, 12);
    assert!(!ids(&u).contains(&"RNF7078"));
    assert_eq!(u.key_trace.checks[0].status, "unknown_operand_type");
}

#[test]
fn input_conflicts_distinguish_family_scale_and_binary_storage() {
    for (a, b, expected) in [
        ("9B 0", "4B 0", "RNF7408"),
        ("9B 0", "9P 0", "RNF7408"),
        ("9P 0", "9B 0", "RNF7408"),
        ("L", "10A", "RNF7406"),
        ("9P 0", "9A", "RNF7406"),
        ("9P 0", "9P 2", "RNF7407"),
        ("9B 0", "9B 0", ""),
        ("9B 0", "10P 0", ""),
        ("L", "L", ""),
        ("9S 2", "9P 2", ""),
        ("9B 0", "", "RNF7408"),
    ] {
        let mut cat = Catalog::default();
        let mut src = "**free\nctl-opt extbinint(*yes);\n".to_string();
        for (file, ty) in [("ONE", a), ("TWO", b)] {
            if ty.is_empty() {
                src.push_str("dcl-ds row;\n item packed(9:0);\nend-ds;");
                continue;
            }
            let width = if ty.contains(' ') { 10 } else { 8 };
            cat.add_dds(
                file,
                &format!("     A          R R{file}\n     A            ITEM     {ty:>width$}"),
            )
            .unwrap();
            src.push_str(&format!("dcl-f {file} usage(*input);\n"));
        }
        let u = check(
            "demo.rpgle",
            &src,
            &|_: &str, _: &str| None,
            &cat,
            &Options::default(),
        );
        assert_eq!(
            ids(&u),
            expected.split_whitespace().collect::<Vec<_>>(),
            "{a}/{b}"
        );
    }
}

#[test]
fn varying_input_conflicts_depend_on_the_first_definition() {
    for (first, second, code) in [
        ("", "VARLEN", "RNF7455"),
        ("VARLEN(5)", "", "RNF7456"),
        ("VARLEN", "VARLEN", ""),
        ("", "", ""),
    ] {
        let mut cat = Catalog::default();
        for (name, kw) in [("ALPHA", first), ("BETA", second)] {
            cat.add_dds(
                name,
                &format!(
                    "     A          R R{name}\n     A            TITLE         30A         {kw}"
                ),
            )
            .unwrap();
        }
        let u = check(
            "main.rpgle",
            "**free\ndcl-f alpha;\ndcl-f beta;",
            &|_, _| None,
            &cat,
            &Options::default(),
        );
        assert_eq!(ids(&u), code.split_whitespace().collect::<Vec<_>>());
    }
}
