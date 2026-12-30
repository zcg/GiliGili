use std::num::NonZeroU64;

use app_core::accounts::{
    Account, Identity,
    auth::authorize::{DeviceAuthError, DeviceLoginScene},
};

pub const TITLE: &str = "扫码授权";
const CONFIRM: &str = "确认登录";
pub const VERIFY: &str = "请用哔哩哔哩 App 扫码验证";
pub const INVALID: &str = "未识别到哔哩哔哩登录二维码";
pub const SHORT_LOGIN: &str = "仅登录 24 小时";

pub fn default_account(accounts: &[Account], main: Identity) -> Option<NonZeroU64> {
    accounts
        .iter()
        .find(|account| Identity::Saved(account.mid) == main)
        .or_else(|| accounts.first())
        .map(|account| account.mid)
}

pub fn title(scene: &DeviceLoginScene) -> &'static str {
    if scene.requires_phone_verification {
        VERIFY
    } else {
        CONFIRM
    }
}

pub fn details(scene: &DeviceLoginScene) -> Option<String> {
    let location = match (scene.location_diff, &scene.location) {
        (true, Some(place)) => Some(format!("异地登录 · {place}。非本人操作请取消。")),
        (true, None) => Some("异地登录，非本人操作请取消。".into()),
        (false, Some(place)) => Some(format!("登录地点 · {place}")),
        (false, None) => None,
    };
    match (&scene.app_title, location) {
        (Some(app), Some(place)) => Some(format!("登录应用 · {app}\n{place}")),
        (Some(app), None) => Some(format!("登录应用 · {app}")),
        (None, place) => place,
    }
}

pub fn confirm_label(remote: bool, submitting: bool) -> &'static str {
    match (submitting, remote) {
        (true, _) => "正在授权…",
        (_, true) => "仍允许登录",
        _ => CONFIRM,
    }
}

pub fn error(error: DeviceAuthError) -> String {
    match error {
        DeviceAuthError::Expired => "二维码已过期，请刷新后重试".into(),
        DeviceAuthError::InvalidQr => INVALID.into(),
        DeviceAuthError::RequiresPhoneVerification => VERIFY.into(),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::accounts::{LoginMethod, auth::authorize::DeviceLoginTarget};

    #[test]
    fn prefers_the_main_account_and_falls_back_to_a_saved_one() {
        let account = |mid| Account {
            mid, name: "同名".into(), method: LoginMethod::App
        };
        let first = NonZeroU64::MIN;
        let second = NonZeroU64::new(2).unwrap();
        let accounts = [account(first), account(second)];
        assert_eq!(default_account(&accounts, Identity::Saved(second)), Some(second));
        assert_eq!(default_account(&accounts[..1], Identity::Saved(second)), Some(first));
        assert_eq!(default_account(&accounts, Identity::Guest), Some(first));
        assert_eq!(default_account(&[], Identity::Guest), None);
    }

    #[test]
    fn confirmation_does_not_infer_a_device_from_the_login_protocol() -> Result<(), &'static str> {
        let mut scene = DeviceLoginScene {
            target: DeviceLoginTarget::parse(concat!(
                "https://passport.bilibili.com/h5-app/passport/login/scan-pad?",
                "auth_code=test&mobi_app=android_hd"
            ))
            .ok_or("target")?,
            app_title: None,
            location: None,
            location_diff: false,
            checked: false,
            requires_phone_verification: false,
            supports_transient: false,
            environments: vec![],
        };
        assert_eq!(title(&scene), "确认登录");
        assert_eq!(confirm_label(false, false), "确认登录");
        assert_eq!(details(&scene), None);
        scene.location = Some("上海".into());
        assert_eq!(details(&scene).as_deref(), Some("登录地点 · 上海"));
        scene.app_title = Some("哔哩哔哩".into());
        assert_eq!(title(&scene), "确认登录");
        assert_eq!(details(&scene).as_deref(), Some("登录应用 · 哔哩哔哩\n登录地点 · 上海"));
        scene.location = None;
        scene.location_diff = true;
        assert!(details(&scene).is_some_and(|text| text.contains("异地登录")));
        assert_eq!(confirm_label(true, false), "仍允许登录");
        scene.requires_phone_verification = true;
        assert_eq!(title(&scene), VERIFY);
        Ok(())
    }
}
