use nsh_engine::HostCall;
use serde_json::Value;
use std::sync::Mutex;

const MAX_QR_BYTES: usize = 4096;

static SCAN: Mutex<Option<HostCall>> = Mutex::new(None);

pub(super) fn start(parent: usize, call: HostCall) {
    {
        let mut pending = SCAN.lock().unwrap_or_else(|e| e.into_inner());
        if pending.is_some() {
            return call.reject("QR scanner already active");
        }
        *pending = Some(call);
    }
    unsafe extern "C" {
        fn giligili_scan_qr(parent: usize);
    }
    unsafe { giligili_scan_qr(parent) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn giligili_scan_qr_result(status: i32, bytes: *const u8, count: usize) {
    let call = SCAN.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(call) = call else {
        return;
    };
    match status {
        1 if !bytes.is_null() && count > 0 && count <= MAX_QR_BYTES => {
            let slice = unsafe { std::slice::from_raw_parts(bytes, count) };
            match std::str::from_utf8(slice) {
                Ok(text) if !text.is_empty() => call.resolve(Value::String(text.to_owned())),
                _ => call.resolve(Value::Null),
            }
        }
        2 => call.resolve(serde_json::json!({ "paste": true })),
        0 | 1 => call.resolve(Value::Null),
        _ => call.reject("Cannot open QR scanner"),
    }
}
