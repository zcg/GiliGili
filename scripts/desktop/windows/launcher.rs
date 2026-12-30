#![windows_subsystem = "windows"]

use std::{env, io, process::Command};

fn main() -> io::Result<()> {
    let executable = env::current_exe()?;
    let app = executable
        .parent()
        .and_then(|bin| bin.parent())
        .ok_or_else(|| io::Error::other("Missing GiliGili installation directory"))?;
    Command::new(app.join("giligili.exe"))
        .args(env::args_os().skip(1))
        .spawn()?;
    Ok(())
}
