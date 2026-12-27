use crate::platform::check_interrupted;
use anyhow::{Context, Result, ensure};

pub fn confirm() -> Result<()> {
    use std::io;
    let mut stdin = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        check_interrupted()?;
        let result = unsafe { libc::poll(&mut stdin, 1, 250) };
        if result > 0 {
            let mut line = String::new();
            ensure!(io::stdin().read_line(&mut line)? > 0, "操作确认前输入已关闭");
            return Ok(());
        }
        if result < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error).context("读取操作确认");
            }
        }
    }
}
