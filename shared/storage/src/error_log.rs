use std::{
    any::Any,
    cell::RefCell,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    panic,
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use tempfile::NamedTempFile;

const LOG_LIMIT: u64 = 128 * 1024;
const MAX_SCOPES: usize = 8;
pub(crate) const FILENAME: &str = "errors.log";
static LOG: Mutex<()> = Mutex::new(());
static LOGGER_PERSISTS_WARNINGS: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

struct ScopeStack {
    entries: [Option<&'static str>; MAX_SCOPES],
    depth: usize,
}

thread_local! {
    static SCOPES: RefCell<ScopeStack> = const {
        RefCell::new(ScopeStack { entries: [None; MAX_SCOPES], depth: 0 })
    };
}

pub struct ScopeGuard {
    pushed: bool,
}

pub fn push_scope(scope: &'static str) -> bool {
    SCOPES.with(|stack| {
        let Ok(mut stack) = stack.try_borrow_mut() else {
            return false;
        };
        let depth = stack.depth;
        if let Some(slot) = stack.entries.get_mut(depth) {
            *slot = Some(scope);
            stack.depth = depth + 1;
            true
        } else {
            false
        }
    })
}

pub fn pop_scope() {
    SCOPES.with(|stack| {
        let Ok(mut stack) = stack.try_borrow_mut() else {
            return;
        };
        if stack.depth > 0 {
            let depth = stack.depth - 1;
            stack.depth = depth;
            if let Some(slot) = stack.entries.get_mut(depth) {
                *slot = None;
            }
        }
    });
}

pub fn enter_scope(scope: &'static str) -> ScopeGuard {
    ScopeGuard { pushed: push_scope(scope) }
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        if self.pushed {
            pop_scope();
        }
    }
}

pub fn active_scope() -> String {
    SCOPES.with(|stack| {
        let Ok(stack) = stack.try_borrow() else {
            return String::new();
        };
        let mut out = String::new();
        for scope in stack.entries.iter().take(stack.depth).flatten() {
            if !out.is_empty() {
                out.push('>');
            }
            out.push_str(scope);
        }
        out
    })
}

fn panic_payload_message(payload: &(dyn Any + Send)) -> Option<&str> {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
}

fn format_panic_detail(
    scope: &str,
    thread: &str,
    location: Option<&str>,
    message: Option<&str>,
) -> String {
    let mode = if cfg!(panic = "abort") { "abort" } else { "unwind" };
    let mut detail = format!("mode={mode} thread={thread}");
    if !scope.is_empty() {
        detail.push_str(" scope=");
        detail.push_str(scope);
    }
    if let Some(loc) = location.filter(|loc| !loc.is_empty()) {
        detail.push_str(" at=");
        detail.push_str(loc);
    }
    if let Some(msg) = message.filter(|msg| !msg.is_empty()) {
        detail.push_str(" msg=");
        detail.push_str(msg);
    }
    detail
}

#[cfg(target_os = "android")]
fn emit_platform_panic(detail: &str) {
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(
            prio: std::ffi::c_int,
            tag: *const std::ffi::c_char,
            text: *const std::ffi::c_char,
        ) -> std::ffi::c_int;
    }
    let text = std::ffi::CString::new(format!("panic: {detail}").replace('\0', " ")).unwrap_or_default();
    unsafe {
        __android_log_write(6, c"GiliGili".as_ptr(), text.as_ptr());
    }
}

#[cfg(not(target_os = "android"))]
fn emit_platform_panic(_detail: &str) {}

pub fn install_panic_hook() {
    PANIC_HOOK_INSTALLED.get_or_init(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let scope = active_scope();
            let current = std::thread::current();
            let thread = current.name().unwrap_or("unnamed");
            let location = info.location().map(ToString::to_string);
            let message = panic_payload_message(info.payload());
            let detail = format_panic_detail(&scope, thread, location.as_deref(), message);
            let sanitized = sanitize_detail(&detail);
            emit_platform_panic(&sanitized);
            record("程序异常退出", &sanitized);
            previous(info);
        }));
    });
}

pub fn record_caught_panic(scope: &str, payload: &(dyn Any + Send)) {
    let current = std::thread::current();
    let thread = current.name().unwrap_or("unnamed");
    let message = panic_payload_message(payload);
    let detail = format_panic_detail(scope, thread, None, message);
    let sanitized = sanitize_detail(&detail);
    emit_platform_panic(&sanitized);
    record("捕获异常恢复", &sanitized);
}

pub fn mark_logger_persisting() {
    LOGGER_PERSISTS_WARNINGS.store(true, Ordering::Relaxed);
}

pub fn logger_persists_warnings() -> bool {
    LOGGER_PERSISTS_WARNINGS.load(Ordering::Relaxed)
}

pub fn record(event: &str, detail: &str) {
    let Ok(_guard) = LOG.try_lock() else { return };
    let sanitized = sanitize_detail(detail);
    let detail: String = sanitized.chars().take(300).collect();
    let line = format!("{} {event} {detail}\n", chrono::Local::now().format("%F %T"));
    let _ = append(&line);
}

pub fn sanitize_detail(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|char| if char.is_control() { ' ' } else { char })
        .collect();
    let urls = redact_urls(&cleaned);
    let envelopes = redact_envelopes(&urls);
    redact_secrets(&envelopes)
}

fn redact_urls(input: &str) -> String {
    const SCHEMES: [&str; 6] = ["https://", "http://", "wss://", "ws://", "socks5h://", "socks5://"];
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        let matched = SCHEMES.iter().find(|scheme| {
            rest.len() >= scheme.len()
                && rest.is_char_boundary(scheme.len())
                && rest[..scheme.len()].eq_ignore_ascii_case(scheme)
        });
        let Some(scheme) = matched else {
            let Some(ch) = rest.chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
            continue;
        };
        let end = rest
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']' | '}' | ',')
            })
            .unwrap_or(rest.len());
        let token = &rest[..end];
        let scheme_len = scheme.len();
        out.push_str(&token[..scheme_len]);
        let after_scheme = &token[scheme_len..];
        let (before_query, sep) = match after_scheme.find(['?', '#']) {
            Some(pos) => (&after_scheme[..pos], &after_scheme[pos..pos + 1]),
            None => (after_scheme, ""),
        };
        let authority_end = before_query.find('/').unwrap_or(before_query.len());
        let authority = &before_query[..authority_end];
        let path = &before_query[authority_end..];
        if let Some(at) = authority.rfind('@') {
            out.push_str("<redacted>@");
            out.push_str(&authority[at + 1..]);
        } else {
            out.push_str(authority);
        }
        out.push_str(path);
        if !sep.is_empty() {
            out.push_str(sep);
            out.push_str("<redacted>");
        }
        i += end;
    }
    out
}

fn redact_envelopes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        if rest.starts_with("g1:") && (i == 0 || !is_word_byte(input.as_bytes()[i - 1])) {
            let body = &rest[3..];
            let len = body
                .bytes()
                .take_while(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-')
                })
                .count();
            if len >= 8 {
                out.push_str("g1:<redacted>");
                i += 3 + len;
                continue;
            }
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_secrets(input: &str) -> String {
    const KEYS: [&str; 20] = [
        "dedeuserid__ckmd5",
        "refresh_token",
        "authorization",
        "set-cookie",
        "access_key",
        "dedeuserid",
        "sessdata",
        "password",
        "bili_jct",
        "auth_key",
        "cookie",
        "passwd",
        "buvid3",
        "buvid4",
        "secret",
        "token",
        "upsig",
        "csrf",
        "sign",
        "sid",
    ];
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        let at_boundary = i == 0 || !is_word_byte(input.as_bytes()[i - 1]);
        let matched = at_boundary.then(|| {
            KEYS.iter().find(|key| {
                rest.len() > key.len()
                    && rest.is_char_boundary(key.len())
                    && rest[..key.len()].eq_ignore_ascii_case(key)
                    && matches!(rest.as_bytes()[key.len()], b'=' | b':')
            })
        });
        let Some(Some(key)) = matched else {
            let Some(ch) = rest.chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
            continue;
        };
        let sep = rest.as_bytes()[key.len()] as char;
        out.push_str(&rest[..key.len()]);
        out.push(sep);
        let mut cursor = key.len() + 1;
        while cursor < rest.len() && rest.as_bytes()[cursor] == b' ' {
            out.push(' ');
            cursor += 1;
        }
        if key.eq_ignore_ascii_case("authorization") {
            let tail = &rest[cursor..];
            for prefix in ["Bearer ", "Basic ", "bearer ", "basic "] {
                if tail.starts_with(prefix) {
                    out.push_str(prefix);
                    cursor += prefix.len();
                    break;
                }
            }
        }
        let value_rest = &rest[cursor..];
        let value_len = value_rest
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '&' | ';' | ',' | '"' | '\'' | ')' | ']' | '}')
            })
            .unwrap_or(value_rest.len());
        if value_len > 0 {
            out.push_str("<redacted>");
        }
        i += cursor + value_len;
    }
    out
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

pub fn size() -> io::Result<u64> {
    match fs::metadata(log_path()?) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

pub fn error_log() -> io::Result<String> {
    let _guard = LOG.lock().map_err(|_| io::Error::other("错误日志不可用"))?;
    let path = log_path()?;
    match File::open(path) {
        Ok(file) => Ok(String::from_utf8_lossy(&tail(file, LOG_LIMIT)?).into_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

pub fn clear_log() -> io::Result<()> {
    let _guard = LOG.lock().map_err(|_| io::Error::other("错误日志不可用"))?;
    match fs::remove_file(log_path()?) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn log_path() -> io::Result<PathBuf> {
    let directory = crate::paths::data_dir().map_err(io::Error::other)?;
    Ok(directory.join(FILENAME))
}

fn tail(mut file: File, limit: u64) -> io::Result<Vec<u8>> {
    let start = file.metadata()?.len().saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    if start > 0
        && let Some(end) = bytes.iter().position(|&byte| byte == b'\n')
    {
        bytes.drain(..=end);
    }
    Ok(bytes)
}

fn append(line: &str) -> io::Result<()> {
    let directory = crate::paths::data_dir().map_err(io::Error::other)?;
    let path = directory.join(FILENAME);
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    if file.metadata()?.len() + line.len() as u64 <= LOG_LIMIT {
        return file.write_all(line.as_bytes());
    }
    let bytes = tail(file, LOG_LIMIT / 2)?;
    let mut temp = NamedTempFile::new_in(directory)?;
    temp.write_all(&bytes)?;
    temp.write_all(line.as_bytes())?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_guards_nest_and_restore_on_drop() {
        assert_eq!(active_scope(), "");
        {
            let _outer = enter_scope("download_offline");
            assert_eq!(active_scope(), "download_offline");
            {
                let _inner = enter_scope("transfer");
                assert_eq!(active_scope(), "download_offline>transfer");
            }
            assert_eq!(active_scope(), "download_offline");
        }
        assert_eq!(active_scope(), "");
    }

    #[test]
    fn panic_detail_preserves_scope_and_redacts_secrets() {
        let raw = format_panic_detail(
            "android_bridge::proxy",
            "giligili-download",
            Some("downloads.rs:932:9"),
            Some("failed https://cdn.example/a.m4s?auth_key=secret123 SESSDATA=cookie456"),
        );
        let sanitized = sanitize_detail(&raw);
        assert!(sanitized.contains("scope=android_bridge::proxy"));
        assert!(sanitized.contains("thread=giligili-download"));
        assert!(sanitized.contains("at=downloads.rs:932:9"));
        assert!(!sanitized.contains("secret123"));
        assert!(!sanitized.contains("cookie456"));
    }
}
