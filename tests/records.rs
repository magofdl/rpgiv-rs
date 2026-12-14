use rpgiv_rs::*;
fn run(s: &str) -> Report {
    parse(&format!("**free\n{s}"))
        .unwrap()
        .run(&Fixture::default())
}
#[test]
fn template_copy_reference_and_lookup() {
    let result = run(
        "dcl-ds item qualified template; code char(3); qty int(10); end-ds;
 dcl-ds parcel qualified template; part likeds(item); bins packed(4) dim(4); end-ds;
 dcl-ds a likeds(parcel) inz; dcl-ds b likeds(item);
 a.bins(2)=17; a.part.code='box'; fill(a); b=a.part; clear a;
 dsply b.code; dsply b.qty; dsply a.part.qty;
 dcl-proc fill; dcl-pi *n; x likeds(parcel); end-pi;
 add(x.part:%lookup(17:x.bins:1:3)); end-proc;
 dcl-proc add; dcl-pi *n; y likeds(item); n packed(4) const; end-pi;
 y.qty+=n; end-proc;",
    );
    assert_eq!(result.error, None);
    assert_eq!(result.output(), ["box", "2", "0"]);
}
#[test]
fn indirect_and_iteration() {
    let report = run("dcl-s f pointer(*proc); dcl-s i int(10) inz;
 dcl-pr step int(10) extproc(f); v int(10); end-pr;
 if f=*null; f=%paddr(inc); endif;
 dow i<4; if step(i)=2; iter; endif; dsply %char(i); enddo;
 dcl-proc inc; dcl-pi *n int(10); n int(10); end-pi; n+=1; return n; end-proc;");
    assert_eq!(report.error, None);
    assert_eq!(report.output(), ["1", "3", "4"]);
}
#[test]
fn no_mutating_const() {
    let r = run(
        "dcl-ds t qualified template; n int(10); end-ds; dcl-ds a likeds(t); change(a);
 dcl-proc change; dcl-pi *n; b likeds(t) const; end-pi; clear b; end-proc;",
    );
    assert!(r.error.unwrap().contains("CONST"));
}

#[test]
fn conditional_slice() {
    let r = run(
        "dcl-s s char(4) inz('abcd'); if *off; clear s; elseif *on; %subst(s:2:2)='x'; elseif *on; clear s; endif; dsply s;",
    );
    assert_eq!(r.output(), ["ax d"]);
    assert!(run("dcl-s s char(4); %subst(s:4:2)='x';").error.is_some());
}

#[test]
fn callp_aliases_and_signature_checks() {
    let code = "dcl-s x int(10); dcl-s f pointer(*proc);
 dcl-pr adjust extproc(f); a int(10); b int(10); end-pr;
 f=%paddr(step); callp adjust(x:x); dsply x;
 dcl-proc step; dcl-pi *n; a int(10); b int(10); end-pi;
 a=5; b+=a; end-proc;";
    assert_eq!(run(code).output(), ["10"]);
    let mismatch = code.replacen("a int(10);", "a int(10) const;", 1);
    assert!(
        run(&mismatch)
            .error
            .unwrap()
            .contains("incompatible prototype")
    );
}
#[test]
fn refuses_bad_indexes_and_readonly_escape() {
    assert!(
        run("dcl-s a char(1) dim(3); dsply %lookup('a':a:3:2);")
            .error
            .is_some()
    );
    assert!(run("dcl-s n int(10); first(n); dcl-proc first; dcl-pi *n; x int(10) const; end-pi; second(x); end-proc; dcl-proc second; dcl-pi *n; y int(10); end-pi; y=3; end-proc;").error.unwrap().contains("CONST"));
    assert!(
        run("dcl-s n int(10) inz(2147483647); n+=1;")
            .error
            .is_some()
    );
}
