use std::io::{Read, Write};

use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use http::{HeaderMap, HeaderValue, header};
use prost::Message;
use reqwest::IntoUrl;

use super::{
    ANDROID_USER_AGENT, RequestError, api_error, http_error,
    network::{ResponseRead, Transport},
};

pub(super) fn sensitive_header(value: &str) -> Result<HeaderValue, RequestError> {
    let mut value = HeaderValue::from_str(value)
        .map_err(|_| RequestError::Unavailable("登录凭据无效，请重新登录。".into()))?;
    value.set_sensitive(true);
    Ok(value)
}

pub(super) fn frame_bytes(mut body: Vec<u8>, gzip: bool) -> Result<Vec<u8>, RequestError> {
    if gzip {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        body = encoder
            .write_all(&body)
            .and_then(|_| encoder.finish())
            .map_err(|_| RequestError::Retryable("无法编码请求。".into()))?;
    }
    let length =
        u32::try_from(body.len()).map_err(|_| RequestError::Retryable("无法编码请求。".into()))?;
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.push(u8::from(gzip));
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

pub(super) fn check_status(headers: &HeaderMap) -> Result<(), (Option<i32>, Option<String>)> {
    let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
    if header("grpc-status") == Some("0") {
        return Ok(());
    }
    let code = header("bili-status-code")
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|code| *code != 0);
    let message = header("grpc-message")
        .filter(|message| !message.is_empty())
        .map(str::to_owned);
    Err((code, message))
}

pub(super) fn decode_frame<T: Message + Default>(bytes: &[u8], limit: u64) -> Option<T> {
    let ([flag, length @ ..], data) = bytes.split_first_chunk::<5>()?;
    if u32::from_be_bytes(*length) as usize != data.len() {
        return None;
    }
    match flag {
        0 => T::decode(data).ok(),
        1 => {
            let mut decoded = Vec::new();
            GzDecoder::new(data).take(limit + 1).read_to_end(&mut decoded).ok()?;
            if decoded.len() as u64 > limit {
                return None;
            }
            T::decode(decoded.as_slice()).ok()
        }
        _ => None,
    }
}

pub(super) fn android_rpc<T: Message + Default>(
    transport: &Transport,
    url: impl IntoUrl,
    payload: &impl Message,
    access_key: Option<&str>,
    limit: u64,
    missing: impl FnOnce() -> RequestError,
    invalid: impl FnOnce() -> RequestError,
) -> Result<T, RequestError> {
    let frame = frame_bytes(payload.encode_to_vec(), false)?;
    let mut request = transport
        .grpc_post(url)
        .header(header::USER_AGENT, ANDROID_USER_AGENT)
        .header("te", "trailers")
        .header("env", "prod")
        .header("app-key", "android64")
        .header("x-bili-aurora-zone", "sh001");
    if let Some(key) = access_key {
        request =
            request.header(header::AUTHORIZATION, sensitive_header(&format!("identify_v1 {key}"))?);
    }
    let mut response = request.send(frame).map_err(http_error)?;
    if let Err((code, message)) = check_status(response.headers()) {
        return Err(code.map_or_else(missing, |code| api_error(code, message)));
    }
    let body = response.read_bytes(limit).map_err(http_error)?;
    decode_frame(&body, limit).ok_or_else(invalid)
}
