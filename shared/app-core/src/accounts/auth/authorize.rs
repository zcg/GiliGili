use std::fmt;

use url::Url;

use super::{AuthError, Buvid, Session};

const MAX_INPUT_BYTES: usize = 4096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeviceLoginKind {
    Web {
        qrcode_key: String,
    },
    TvApp {
        auth_code: String,
        mobi_app: Option<String>,
        login_session_id: Option<String>,
        spm_id: Option<String>,
        gourl: Option<String>,
        ignore_login_expire: Option<String>,
        need_upgrade: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceLoginTarget {
    kind: DeviceLoginKind,
}

impl DeviceLoginTarget {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_INPUT_BYTES
            || trimmed.bytes().any(|byte| byte.is_ascii_control())
        {
            return None;
        }
        let url = unwrap_url(trimmed)?;
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let host = url.host_str()?;
        let path = url.path().trim_end_matches('/');
        let kind = match (host, path) {
            ("account.bilibili.com", "/h5/account-h5/auth/scan-web")
            | ("passport.bilibili.com", "/h5-app/passport/login/scan") => {
                let qrcode_key = query_token(&url, "qrcode_key")?;
                DeviceLoginKind::Web { qrcode_key }
            }
            ("passport.bilibili.com", "/x/passport-tv-login/h5/qrcode/auth")
            | ("passport.bilibili.com", "/h5-app/passport/login/scan-pad")
            | ("passport.snm0516.aisee.tv", "/x/passport-tv-login/h5/qrcode/auth")
            | ("passport-xds.bestv.com.cn", "/x/passport-tv-login/h5/qrcode/auth") => {
                let auth_code = query_token(&url, "auth_code")?;
                DeviceLoginKind::TvApp {
                    auth_code,
                    mobi_app: optional_token(&url, "mobi_app"),
                    login_session_id: optional_token(&url, "login_session_id"),
                    spm_id: optional_token(&url, "spm_id"),
                    gourl: optional_safe_gourl(&url),
                    ignore_login_expire: optional_token(&url, "ignore_login_expire"),
                    need_upgrade: optional_token(&url, "need_upgrade"),
                }
            }
            _ => return None,
        };
        Some(Self { kind })
    }

    pub fn kind(&self) -> &DeviceLoginKind {
        &self.kind
    }

    pub fn is_web(&self) -> bool {
        matches!(self.kind, DeviceLoginKind::Web { .. })
    }
}

fn unwrap_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() == "bilibili" && url.host_str() == Some("browser") {
        let inner = url
            .query_pairs()
            .find_map(|(key, value)| (key == "url").then(|| value.into_owned()))?;
        if inner.len() > MAX_INPUT_BYTES || inner.bytes().any(|byte| byte.is_ascii_control()) {
            return None;
        }
        return Url::parse(&inner).ok();
    }
    Some(url)
}

fn query_token(url: &Url, name: &str) -> Option<String> {
    let mut found = None;
    for (key, value) in url.query_pairs() {
        if key != name {
            continue;
        }
        if found.is_some() || !valid_token(&value) {
            return None;
        }
        found = Some(value.into_owned());
    }
    found
}

fn optional_token(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find_map(|(key, value)| (key == name && valid_token(&value)).then(|| value.into_owned()))
}

fn optional_safe_gourl(url: &Url) -> Option<String> {
    let raw = url
        .query_pairs()
        .find_map(|(key, value)| (key == "gourl").then(|| value.into_owned()))?;
    if raw.is_empty() || raw.len() > 1024 || raw.bytes().any(|byte| byte.is_ascii_control()) {
        return None;
    }
    let parsed = Url::parse(&raw).ok()?;
    let host = parsed.host_str()?;
    let trusted = host == "bilibili.com"
        || host.ends_with(".bilibili.com")
        || host == "snm0516.aisee.tv"
        || host.ends_with(".snm0516.aisee.tv")
        || host == "bestv.com.cn"
        || host.ends_with(".bestv.com.cn");
    (parsed.scheme() == "https" && parsed.port().is_none() && trusted).then_some(raw)
}

fn valid_token(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoginEnvironmentOption {
    pub key: String,
    pub description: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceLoginScene {
    pub target: DeviceLoginTarget,
    pub app_title: Option<String>,
    pub location: Option<String>,
    pub location_diff: bool,
    pub supports_transient: bool,
    pub environments: Vec<LoginEnvironmentOption>,
    pub requires_phone_verification: bool,
    pub checked: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DeviceLoginConfirmation {
    pub transient: bool,
    pub env_key: Option<String>,
}

impl DeviceLoginScene {
    pub fn confirmation(
        &self,
        environment: Option<usize>,
        transient: bool,
    ) -> Option<DeviceLoginConfirmation> {
        if self.requires_phone_verification {
            return None;
        }
        let env_key = if self.environments.is_empty() {
            None
        } else {
            Some(self.environments.get(environment?)?.key.clone())
        };
        Some(DeviceLoginConfirmation {
            transient: self.supports_transient && transient,
            env_key,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceAuthError {
    InvalidQr,
    Expired,
    RequiresPhoneVerification,
    VersionBlocked,
    Auth(AuthError),
}

impl fmt::Display for DeviceAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidQr => f.write_str("不是有效的哔哩哔哩登录二维码或链接。"),
            Self::Expired => f.write_str("二维码已失效，请在对端刷新后重新扫描。"),
            Self::RequiresPhoneVerification => {
                f.write_str("当前登录触发了高风险验证，请使用哔哩哔哩官方客户端确认。")
            }
            Self::VersionBlocked => f.write_str("对端哔哩哔哩版本过低，请更新后重试。"),
            Self::Auth(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for DeviceAuthError {}

impl From<AuthError> for DeviceAuthError {
    fn from(error: AuthError) -> Self {
        Self::Auth(error)
    }
}

pub trait DeviceAuthorization {
    fn inspect_device_login(
        &self,
        target: &DeviceLoginTarget,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<DeviceLoginScene, DeviceAuthError>;

    fn confirm_device_login(
        &self,
        target: &DeviceLoginTarget,
        decision: &DeviceLoginConfirmation,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<(), DeviceAuthError>;

    fn cancel_device_login(
        &self,
        target: &DeviceLoginTarget,
        session: &Session,
        buvid: Option<&Buvid>,
    ) -> Result<(), DeviceAuthError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_requires_the_current_environment_and_allows_only_supported_options() {
        let mut scene = DeviceLoginScene {
            target: DeviceLoginTarget {
                kind: DeviceLoginKind::Web { qrcode_key: "test".into() },
            },
            app_title: None,
            location: None,
            location_diff: false,
            checked: true,
            requires_phone_verification: false,
            supports_transient: true,
            environments: vec![LoginEnvironmentOption {
                key: "public".into(),
                description: "公共设备".into(),
            }],
        };
        assert_eq!(scene.confirmation(None, true), None);
        assert_eq!(scene.confirmation(Some(1), false), None);
        assert_eq!(
            scene.confirmation(Some(0), true),
            Some(DeviceLoginConfirmation { env_key: Some("public".into()), transient: true })
        );
        scene.requires_phone_verification = true;
        assert_eq!(scene.confirmation(Some(0), true), None);
        scene.requires_phone_verification = false;
        scene.environments.clear();
        scene.supports_transient = false;
        assert_eq!(scene.confirmation(Some(0), true), Some(DeviceLoginConfirmation::default()));
    }

    #[test]
    fn parses_supported_web_and_tv_login_urls() {
        let web = DeviceLoginTarget::parse(
            "https://account.bilibili.com/h5/account-h5/auth/scan-web?navhide=1&callback=close&qrcode_key=7bbb2ab13767db26fefba5b9998cfc86&from=",
        );
        assert_eq!(
            web,
            Some(DeviceLoginTarget {
                kind: DeviceLoginKind::Web {
                    qrcode_key: "7bbb2ab13767db26fefba5b9998cfc86".into()
                }
            })
        );

        let legacy_web = DeviceLoginTarget::parse(
            "https://passport.bilibili.com/h5-app/passport/login/scan?navhide=1&qrcode_key=abc123",
        );
        assert_eq!(
            legacy_web,
            Some(DeviceLoginTarget {
                kind: DeviceLoginKind::Web { qrcode_key: "abc123".into() }
            })
        );

        let wrapped = DeviceLoginTarget::parse(
            "bilibili://browser?url=https%3A%2F%2Faccount.bilibili.com%2Fh5%2Faccount-h5%2Fauth%2Fscan-web%3Fqrcode_key%3Dwrap123",
        );
        assert_eq!(
            wrapped,
            Some(DeviceLoginTarget {
                kind: DeviceLoginKind::Web { qrcode_key: "wrap123".into() }
            })
        );

        let tv = DeviceLoginTarget::parse(
            "https://passport.bilibili.com/x/passport-tv-login/h5/qrcode/auth?auth_code=ed65a6268d0930a9682c9b4c2d61dbd1&mobi_app=android_hd",
        );
        assert!(matches!(
            tv.as_ref().map(DeviceLoginTarget::kind),
            Some(DeviceLoginKind::TvApp { auth_code, mobi_app, .. })
                if auth_code == "ed65a6268d0930a9682c9b4c2d61dbd1" && mobi_app.as_deref() == Some("android_hd")
        ));

        let aisee = DeviceLoginTarget::parse(
            "https://passport.snm0516.aisee.tv/x/passport-tv-login/h5/qrcode/auth?auth_code=0183dcae28a0b03fd7aa4c512923d581",
        );
        assert!(aisee.is_some());
    }

    #[test]
    fn rejects_untrusted_or_malformed_login_urls() {
        for raw in [
            "",
            "https://example.com/h5/account-h5/auth/scan-web?qrcode_key=abc",
            "http://account.bilibili.com/h5/account-h5/auth/scan-web?qrcode_key=abc",
            "https://account.bilibili.com:8443/h5/account-h5/auth/scan-web?qrcode_key=abc",
            "https://account.bilibili.com/h5/account-h5/auth/scan-web?qrcode_key=a&qrcode_key=b",
            "https://account.bilibili.com/h5/account-h5/auth/scan-web?qrcode_key=../bad",
            "https://passport.bilibili.com/x/passport-tv-login/h5/qrcode/auth",
            "https://www.bilibili.com/video/BV1GJ411x7h7",
            "bilibili://browser?url=https%3A%2F%2Fevil.example%2Fscan-web%3Fqrcode_key%3D123",
        ] {
            assert!(DeviceLoginTarget::parse(raw).is_none(), "expected rejection for {raw}");
        }
    }
}
