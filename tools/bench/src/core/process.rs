use crate::platform::{check_interrupted, wait_until};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub fn interrupted() -> bool {
    check_interrupted().is_err()
}

pub fn sleep(seconds: f64) -> Result<()> {
    check_interrupted()?;
    wait_until(
        Instant::now()
            .checked_add(Duration::try_from_secs_f64(seconds)?)
            .context("invalid duration")?,
    )
}

pub fn capture(cmd: &mut Command, timeout: Duration, limit: usize) -> Result<Vec<u8>> {
    ensure!(!interrupted(), "interrupted");
    let mut output = Vec::new();
    stream(cmd, timeout, limit, &[], &mut output, true)?;
    Ok(output)
}

pub fn capture_cleanup(cmd: &mut Command, timeout: Duration, limit: usize) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    stream(cmd, timeout, limit, &[], &mut output, false)?;
    Ok(output)
}

pub fn stream(
    cmd: &mut Command,
    timeout: Duration,
    limit: usize,
    input: &[u8],
    output: &mut impl Write,
    interruptible: bool,
) -> Result<usize> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let start = Instant::now();
    let mut child = cmd
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input)?;
        }
        let mut stdout = child.stdout.take().context("stdout unavailable")?;
        let (tx, rx) = mpsc::sync_channel(2);
        thread::Builder::new().spawn(move || {
            loop {
                let mut chunk = vec![0; 65536];
                let result = stdout.read(&mut chunk).map(|size| {
                    chunk.truncate(size);
                    chunk
                });
                let finished = !result.as_ref().is_ok_and(|bytes| !bytes.is_empty());
                if tx.send(result).is_err() || finished {
                    break;
                }
            }
        })?;
        let mut count = 0;
        let mut eof = false;
        loop {
            ensure!(!interruptible || !interrupted(), "interrupted");
            let wait = timeout
                .checked_sub(start.elapsed())
                .context("timeout")?
                .min(Duration::from_millis(20));
            if eof {
                if let Some(status) = child.try_wait()? {
                    ensure!(status.success(), "nonzero");
                    return Ok(count);
                }
                thread::sleep(wait.min(Duration::from_millis(2)));
                continue;
            }
            let chunk = match rx.recv_timeout(wait) {
                Ok(chunk) => chunk?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("collector failed"),
            };
            eof = chunk.is_empty();
            ensure!(chunk.len() <= limit - count, "output_limit");
            output.write_all(&chunk)?;
            count += chunk.len();
        }
    })();
    if result.is_err() && !matches!(child.try_wait(), Ok(Some(_))) {
        #[cfg(unix)]
        if let Ok(group) = i32::try_from(child.id()) {
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn collector_limits_output_time_and_drops_stderr() -> Result<()> {
        let run = |script: &str| {
            capture(Command::new("sh").args(["-c", script]), Duration::from_millis(300), 4)
        };
        assert_eq!(run("echo bad >&2; printf good")?, b"good");
        assert_eq!(run("printf 12345").unwrap_err().to_string(), "output_limit");
        assert_eq!(run("sleep 5").unwrap_err().to_string(), "timeout");
        assert!(run("exit 1").is_err());
        Ok(())
    }
}
