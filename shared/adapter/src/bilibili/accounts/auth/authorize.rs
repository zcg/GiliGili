use app_core::accounts::auth::{
    AuthError,
    authorize::{
        DeviceAuthError, DeviceAuthorization, DeviceLoginConfirmation, DeviceLoginKind,
        DeviceLoginScene, DeviceLoginTarget, LoginEnvironmentOption,
    },
};
use reqwest::header;
use serde::Deserialize;

use super::{
    Api, Buvid, Session, auth_envelope, checked_response, decode_data, platform_error, sign_app_query,
};

const WEB_QR_CHECK: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/check";
const WEB_QR_SCENE: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/scene";
const WEB_QR_CONFIRM: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/confirm";
const WEB_QR_CANCEL: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/cancel";
const TV_QR_SCENE: &str = "https://passport.bilibili.com/x/passport-tv-login/h5/qrcode/scene";
const TV_QR_CONFIRM: &str = "https://passport.bilibili.com/x/passport-tv-login/h5/qrcode/confirm";
const ACCOUNT_ORIGIN: &str = "https://account.bilibili.com";
const ACCOUNT_REFERER: &str = "https://account.bilibili.com/";
const PASSPORT_ORIGIN: &str = "https://passport.bilibili.com";
const PASSPORT_REFERER: &str = "https://passport.bilibili.com/";
const QR_EXPIRED: i32 = 86038;

impl DeviceAuthorization for Api {
    fn inspect_device_login(
        &self,
        target: &DeviceLoginTarget,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<DeviceLoginScene, DeviceAuthError> {
        match target.kind() {
            DeviceLoginKind::Web { qrcode_key } => {
                self.inspect_web_login(target, qrcode_key, session, buvid)
            }
            DeviceLoginKind::TvApp { auth_code, need_upgrade, .. } => {
                if need_upgrade.as_deref() == Some("2") {
                    return Err(DeviceAuthError::VersionBlocked);
                }
                self.inspect_tv_login(target, auth_code, session, buvid)
            }
        }
    }

    fn confirm_device_login(
        &self,
        target: &DeviceLoginTarget,
        decision: &DeviceLoginConfirmation,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<(), DeviceAuthError> {
        match target.kind() {
            DeviceLoginKind::Web { qrcode_key } => {
                self.confirm_web_login(qrcode_key, decision, session, buvid)
            }
            DeviceLoginKind::TvApp {
                auth_code,
                mobi_app,
                login_session_id,
                spm_id,
                gourl,
                ignore_login_expire,
                need_upgrade,
            } => {
                if need_upgrade.as_deref() == Some("2") {
                    return Err(DeviceAuthError::VersionBlocked);
                }
                self.confirm_tv_login(
                    auth_code,
                    mobi_app.as_deref(),
                    login_session_id.as_deref(),
                    spm_id.as_deref(),
                    gourl.as_deref(),
                    ignore_login_expire.as_deref(),
                    session,
                    buvid,
                )
            }
        }
    }

    fn cancel_device_login(
        &self,
        target: &DeviceLoginTarget,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<(), DeviceAuthError> {
        let DeviceLoginKind::Web { qrcode_key } = target.kind() else {
            return Ok(());
        };
        let csrf = session.csrf().ok_or(AuthError::MissingCsrf)?;
        let mut fields = vec![("qrcode_key", qrcode_key.as_str()), ("csrf", csrf)];
        if let Some(access_key) = session.access_key() {
            fields.push(("access_key", access_key));
        }
        let params = sign_app_query(fields).map_err(|_| AuthError::InvalidResponse)?;
        let mut response = checked_response(
            self.transport
                .post(WEB_QR_CANCEL)
                .no_redirect()
                .no_retry()
                .header(header::COOKIE, session.cookie_header(buvid))
                .header(header::ORIGIN, ACCOUNT_ORIGIN)
                .header(header::REFERER, ACCOUNT_REFERER)
                .header(header::ACCEPT, "application/json")
                .header("native_api_from", "h5")
                .send_form(params),
        )?;
        let envelope = auth_envelope(&mut response)?;
        match envelope.code {
            0 | QR_EXPIRED => Ok(()),
            code => Err(device_error(code)),
        }
    }
}

impl Api {
    fn inspect_web_login(
        &self,
        target: &DeviceLoginTarget,
        qrcode_key: &str,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<DeviceLoginScene, DeviceAuthError> {
        let mut check_fields = vec![("qrcode_key", qrcode_key)];
        if let Some(access_key) = session.access_key() {
            check_fields.push(("access_key", access_key));
        }
        let check_params = sign_app_query(check_fields).map_err(|_| AuthError::InvalidResponse)?;
        let mut check_response = checked_response(
            self.transport
                .get(WEB_QR_CHECK)
                .no_redirect()
                .no_retry()
                .query_pairs(check_params)
                .header(header::COOKIE, session.cookie_header(buvid))
                .header(header::ORIGIN, ACCOUNT_ORIGIN)
                .header(header::REFERER, ACCOUNT_REFERER)
                .header(header::ACCEPT, "application/json")
                .header("native_api_from", "h5")
                .call(),
        )?;
        let check_envelope = auth_envelope(&mut check_response)?;
        if check_envelope.code != 0 {
            return Err(device_error(check_envelope.code));
        }

        let mut scene_response = checked_response(
            self.transport
                .get(WEB_QR_SCENE)
                .no_redirect()
                .no_retry()
                .query_pairs([("qrcode_key", qrcode_key)])
                .header(header::COOKIE, session.cookie_header(buvid))
                .header(header::REFERER, ACCOUNT_REFERER)
                .header(header::ACCEPT, "application/json")
                .header("native_api_from", "h5")
                .call(),
        )?;
        let scene_envelope = auth_envelope(&mut scene_response)?;
        if scene_envelope.code != 0 {
            return Err(device_error(scene_envelope.code));
        }
        let scene: WebSceneData = decode_data(scene_envelope.data.as_deref())?;
        Ok(scene.into_scene(target.clone()))
    }

    fn confirm_web_login(
        &self,
        qrcode_key: &str,
        decision: &DeviceLoginConfirmation,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<(), DeviceAuthError> {
        let csrf = session.csrf().ok_or(AuthError::MissingCsrf)?;
        let mut fields = vec![
            ("qrcode_key", qrcode_key),
            ("csrf", csrf),
            ("transient", if decision.transient { "true" } else { "false" }),
            ("env_key", decision.env_key.as_deref().unwrap_or("")),
            ("verify_type", ""),
            ("verify_code", ""),
            ("verify_key", ""),
        ];
        if let Some(access_key) = session.access_key() {
            fields.push(("access_key", access_key));
        }
        let params = sign_app_query(fields).map_err(|_| AuthError::InvalidResponse)?;
        let mut response = checked_response(
            self.transport
                .post(WEB_QR_CONFIRM)
                .no_redirect()
                .no_retry()
                .header(header::COOKIE, session.cookie_header(buvid))
                .header(header::ORIGIN, ACCOUNT_ORIGIN)
                .header(header::REFERER, ACCOUNT_REFERER)
                .header(header::ACCEPT, "application/json")
                .header("native_api_from", "h5")
                .send_form(params),
        )?;
        let envelope = auth_envelope(&mut response)?;
        if envelope.code != 0 {
            return Err(device_error(envelope.code));
        }
        Ok(())
    }

    fn inspect_tv_login(
        &self,
        target: &DeviceLoginTarget,
        auth_code: &str,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<DeviceLoginScene, DeviceAuthError> {
        let mut response = checked_response(
            self.transport
                .get(TV_QR_SCENE)
                .no_redirect()
                .no_retry()
                .query_pairs([("auth_code", auth_code)])
                .header(header::COOKIE, session.cookie_header(buvid))
                .header(header::REFERER, PASSPORT_REFERER)
                .header(header::ACCEPT, "application/json")
                .call(),
        )?;
        let envelope = auth_envelope(&mut response)?;
        if envelope.code != 0 {
            return Err(device_error(envelope.code));
        }
        let scene: TvSceneData = decode_data(envelope.data.as_deref())?;
        Ok(DeviceLoginScene {
            target: target.clone(),
            app_title: None,
            location: clean_text(scene.qrcode_location),
            location_diff: scene.location_diff,
            supports_transient: false,
            environments: Vec::new(),
            requires_phone_verification: false,
            checked: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn confirm_tv_login(
        &self,
        auth_code: &str,
        mobi_app: Option<&str>,
        login_session_id: Option<&str>,
        spm_id: Option<&str>,
        gourl: Option<&str>,
        ignore_login_expire: Option<&str>,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<(), DeviceAuthError> {
        let csrf = session.csrf().ok_or(AuthError::MissingCsrf)?;
        let mut fields = vec![("auth_code", auth_code), ("csrf", csrf), ("scanning_type", "1")];
        if let Some(value) = mobi_app {
            fields.push(("mobi_app", value));
        }
        if let Some(value) = login_session_id {
            fields.push(("login_session_id", value));
        }
        if let Some(value) = spm_id {
            fields.push(("spm_id", value));
        }
        if let Some(value) = gourl {
            fields.push(("gourl", value));
        }
        if let Some(value) = ignore_login_expire {
            fields.push(("ignore_login_expire", value));
        }
        let mut response = checked_response(
            self.transport
                .post(TV_QR_CONFIRM)
                .no_redirect()
                .no_retry()
                .header(header::COOKIE, session.cookie_header(buvid))
                .header(header::ORIGIN, PASSPORT_ORIGIN)
                .header(header::REFERER, PASSPORT_REFERER)
                .header(header::ACCEPT, "application/json")
                .send_form(fields),
        )?;
        let envelope = auth_envelope(&mut response)?;
        if envelope.code != 0 {
            return Err(device_error(envelope.code));
        }
        Ok(())
    }
}

fn device_error(code: i32) -> DeviceAuthError {
    match code {
        QR_EXPIRED => DeviceAuthError::Expired,
        code => DeviceAuthError::Auth(platform_error(code)),
    }
}

fn clean_text(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
}

#[derive(Deserialize)]
struct WebSceneApp {
    title: Option<String>,
}

#[derive(Deserialize)]
struct WebSceneEnv {
    env_key: String,
    env_desc: String,
}

#[derive(Deserialize)]
struct WebSceneData {
    app: Option<WebSceneApp>,
    #[serde(default)]
    location_diff: bool,
    qrcode_location: Option<String>,
    #[serde(default)]
    transient: bool,
    #[serde(default)]
    obtain_env: bool,
    #[serde(default)]
    env_show_list: Option<Vec<WebSceneEnv>>,
    #[serde(default, deserialize_with = "bool_or_int")]
    verify_tel: bool,
}

impl WebSceneData {
    fn into_scene(self, target: DeviceLoginTarget) -> DeviceLoginScene {
        let environments = if self.obtain_env {
            self.env_show_list
                .unwrap_or_default()
                .into_iter()
                .filter_map(|item| {
                    let key = clean_text(Some(item.env_key))?;
                    let description = clean_text(Some(item.env_desc))?;
                    Some(LoginEnvironmentOption { key, description })
                })
                .collect()
        } else {
            Vec::new()
        };
        DeviceLoginScene {
            target,
            app_title: clean_text(self.app.and_then(|app| app.title)),
            location: clean_text(self.qrcode_location),
            location_diff: self.location_diff,
            supports_transient: self.transient,
            environments,
            requires_phone_verification: self.verify_tel,
            checked: true,
        }
    }
}

#[derive(Deserialize)]
struct TvSceneData {
    #[serde(default)]
    location_diff: bool,
    qrcode_location: Option<String>,
}

fn bool_or_int<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Bool(bool),
        Int(i64),
    }
    Ok(match Value::deserialize(deserializer)? {
        Value::Bool(flag) => flag,
        Value::Int(number) => number != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_web_scene_with_int_or_bool_verify_tel() {
        let target = DeviceLoginTarget::parse(
            "https://account.bilibili.com/h5/account-h5/auth/scan-web?qrcode_key=abc123",
        )
        .unwrap();
        let data: WebSceneData = serde_json::from_str(
            r#"{"app":{"title":"哔哩哔哩"},"location_diff":true,"qrcode_location":"中国-杭州","transient":true,"obtain_env":true,"env_show_list":[{"env_key":"public","env_desc":"公共设备"}],"verify_tel":1}"#,
        )
        .unwrap();
        let scene = data.into_scene(target.clone());
        assert_eq!(scene.app_title.as_deref(), Some("哔哩哔哩"));
        assert_eq!(scene.location.as_deref(), Some("中国-杭州"));
        assert!(scene.location_diff);
        assert!(scene.supports_transient);
        assert!(scene.requires_phone_verification);
        assert_eq!(scene.environments.len(), 1);
        assert_eq!(scene.environments[0].key, "public");

        let data: WebSceneData = serde_json::from_str(
            r#"{"location_diff":false,"qrcode_location":"中国-上海","transient":false,"obtain_env":false,"env_show_list":null,"verify_tel":false}"#,
        )
        .unwrap();
        let scene = data.into_scene(target);
        assert!(!scene.requires_phone_verification);
        assert!(scene.environments.is_empty());
    }

    #[test]
    fn maps_expired_qrcode_to_device_auth_expired() {
        assert_eq!(device_error(86038), DeviceAuthError::Expired);
        assert_eq!(device_error(-101), DeviceAuthError::Auth(AuthError::Expired));
        assert_eq!(device_error(-352), DeviceAuthError::Auth(AuthError::RiskControl));
    }
}
