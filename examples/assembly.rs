use rpgiv_rs::{Fixture, link_modules};
fn main() -> Result<(), String> {
    let mut f = Fixture::default();
    f.members.insert(
        "LAB/SRC,API".into(),
        include_str!("interface.rpgleinc").into(),
    );
    let p = link_modules(
        include_str!("driver.rpgle"),
        &[include_str!("service.rpgle")],
        &f.members,
    )?;
    let r = p.run(&f);
    if let Some(e) = r.error {
        return Err(e);
    }
    println!("{:?}", r.output());
    Ok(())
}
