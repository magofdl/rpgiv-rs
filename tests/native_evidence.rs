//! Optional comparison with a local synthetic listing-derived evidence bundle.
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
    process::Command,
};

#[test]
#[ignore = "requires RPGIV_NATIVE_CASES pointing to the external synthetic evidence bundle"]
fn native_check_bundle() {
    let root = PathBuf::from(env::var_os("RPGIV_NATIVE_CASES").expect("set RPGIV_NATIVE_CASES"));
    let mut cases = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("esperado.json").is_file())
        .collect::<Vec<_>>();
    cases.sort();
    assert!(!cases.is_empty(), "no evidence cases found");
    for case in cases {
        let expected: Value =
            serde_json::from_slice(&fs::read(case.join("esperado.json")).unwrap()).unwrap();
        let src = case.join("src");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rpgiv"));
        cmd.arg("check")
            .arg(&src)
            .arg("--catalog")
            .arg(case.join("cat"))
            .args([
                "--objtype",
                "module",
                "--tgtccsid",
                "37",
                "--rpgppopt",
                "lvl2",
                "--json",
            ]);
        if let Some(define) = expected["define"].as_str() {
            cmd.args(["--define", define]);
        } else {
            cmd.args(["--naming", "sys"]);
        }
        let units = expected["unidades"].as_object().unwrap();
        assert!(!units.is_empty());
        for name in units.keys() {
            cmd.arg("--unit").arg(name);
        }
        for (operand, file) in expected["copias"].as_object().into_iter().flatten() {
            cmd.arg("--member").arg(format!(
                "{operand}={}",
                src.join(file.as_str().unwrap()).display()
            ));
        }
        let out = cmd.output().unwrap();
        assert!(
            matches!(out.status.code(), Some(0 | 1)),
            "{case:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut pending = units.keys().map(String::as_str).collect::<BTreeSet<_>>();
        for u in report["units"].as_array().unwrap() {
            let name = u["source"].as_str().unwrap();
            assert!(pending.remove(name), "unexpected unit {name}");
            let want = &units[name];
            let mut codes = BTreeMap::new();
            let mut views = BTreeSet::new();
            for finding in u["findings"].as_array().unwrap() {
                let rule = finding["rule"].as_str().unwrap();
                if matches!(rule, "based-storage" | "prototype-storage") {
                    for word in finding["message"].as_str().unwrap().split_whitespace() {
                        if let Some(view) = word.strip_prefix("RV_") {
                            views.insert(view);
                        }
                    }
                } else {
                    *codes
                        .entry(finding["ibm_message"].as_str().unwrap_or(rule))
                        .or_insert(0u64) += 1;
                }
            }
            let counts = want["codigos"].as_object();
            let key = if let Some(counts) = counts {
                for (id, n) in counts {
                    let actual = codes.remove(id.as_str()).unwrap_or_default();
                    if !matches!(
                        id.as_str(),
                        "RNF7030" | "RNF7503" | "RNF7416" | "RNF7421" | "RNF7536"
                    ) {
                        assert_eq!(actual, n.as_u64().unwrap(), "{name}: {id}");
                    }
                }
                "vistas_con_otro_atributo"
            } else {
                for id in want["codigos"].as_array().unwrap() {
                    let id = id.as_str().unwrap();
                    assert!(
                        codes.remove(id).is_some()
                            || matches!(id, "RNF7503" | "RNF7416" | "RNF7421" | "RNF7536"),
                        "{name}: missing {id}"
                    );
                }
                "vistas_con_otro_formato"
            };
            assert!(codes.is_empty(), "{name}: unexpected {codes:?}");
            let expected_views = want[key]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>();
            assert_eq!(views, expected_views, "{name}");
            println!("{name}: {} views", views.len());
        }
        assert!(pending.is_empty(), "missing units {pending:?}");
        println!("passed {:?}", case.file_name().unwrap());
    }
}
