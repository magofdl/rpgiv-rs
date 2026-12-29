//! Acceptance probes only. They make no runtime or IBM i equivalence claim.
use rpgiv_rs::parse;

#[test]
fn workstation_declaration() {
    parse("**free\ndcl-s rrn int(10); dcl-f panel workstn sfile(rows:rrn);").unwrap();
}

#[test]
fn standalone_usropn() {
    let result = parse("**free\ndcl-f stock keyed usropn; open stock; close stock;");
    result.unwrap();
}
