//! Run only on explicit request. Never forward user input as shell code.
use std::{env, process::Command};

pub fn execute(args: &[String]) -> Result<u8, String> {
    let mode = match args {
        [] => "update",
        [flag] if matches!(flag.as_str(), "--check" | "--rollback") => flag,
        _ => return Err("usage: rpgiv update [--check | --rollback]".into()),
    };
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let status = Command::new(
        std::path::PathBuf::from(env::var_os("SystemRoot").ok_or("missing SystemRoot")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        concat!(
            "& {\n",
            include_str!("../distribution/update.ps1"),
            "\n} -Mode $env:RPGIV_MODE -Target $env:RPGIV_TARGET"
        ),
    ])
    .env("RPGIV_MODE", mode)
    .env("RPGIV_TARGET", exe)
    .status();
    #[cfg(not(windows))]
    let status = Command::new("/bin/sh")
        .args([
            "-c",
            include_str!("../distribution/update.sh"),
            "rpgiv",
            mode,
        ])
        .arg(exe)
        .status();
    match status {
        Ok(s) if s.success() => Ok(0),
        Ok(_) => Err("update failed".into()),
        Err(e) => Err(format!("cannot launch updater: {e}")),
    }
}
