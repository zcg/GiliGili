use super::*;
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString},
    sys::{jlong, jstring},
};
use std::{ffi::c_void, path::Path};

pub(super) struct Target {
    vm: JavaVM,
    surface: Option<GlobalRef>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Runtime {
    pub audio_only: bool,
    pub gpu_vo: bool,
    pub hardware: DecodeMode,
}

fn validate_state(
    runtime: &Runtime,
    current_vo: Option<&str>,
    hwdec: Option<&str>,
) -> Result<(), String> {
    if runtime.audio_only {
        return Ok(());
    }
    let hwdec = hwdec.unwrap_or("");
    if runtime.gpu_vo {
        if !matches!(current_vo, Some("gpu-next" | "gpu")) {
            return Err("gpu video output unavailable".into());
        }
        if runtime.hardware == DecodeMode::Software {
            if !matches!(hwdec, "" | "no") {
                return Err("software decoder unavailable".into());
            }
        } else if !matches!(hwdec, "mediacodec-copy" | "mediacodec" | "no" | "") {
            return Err("native decoder unavailable".into());
        }
        return Ok(());
    }
    if current_vo != Some("mediacodec_embed") || hwdec != "mediacodec" {
        return Err("native decoder unavailable".into());
    }
    Ok(())
}

pub(super) fn validate(mpv: &Mpv, runtime: &Runtime) -> Result<(), String> {
    let vo = mpv.get_property::<String>("current-vo").ok();
    let hwdec = mpv.get_property::<String>("hwdec-current").ok();
    validate_state(runtime, vo.as_deref(), hwdec.as_deref())
}

pub(super) fn resize(mpv: &Mpv, runtime: &Runtime, width: u32, height: u32) {
    if runtime.gpu_vo && width > 0 && height > 0 {
        let value = format!("{width}x{height}");
        let _ = mpv.set_property("android-surface-size", value.as_str());
    }
}

impl Target {
    pub(super) fn runtime(&self, request: &Request) -> Runtime {
        let audio_only = request.audio_only || self.surface.is_none();
        let gpu_vo = !audio_only
            && (request.hardware == DecodeMode::Software || request.super_resolution.is_active());
        Runtime {
            audio_only,
            gpu_vo,
            hardware: request.hardware,
        }
    }

    pub(super) fn initialize(&self) -> Result<jni::AttachGuard<'_>, String> {
        let vm = &self.vm;
        let attached = vm.attach_current_thread().map_err(|e| e.to_string())?;
        unsafe {
            libmpv2_sys::load_checked(Path::new("libmpv.so"), |lib| {
                let set_vm = lib
                    .get::<unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32>(
                        c"av_jni_set_java_vm".to_bytes_with_nul(),
                    )
                    .map_err(std::io::Error::other)?;
                if set_vm(vm.get_java_vm_pointer().cast(), std::ptr::null_mut()) < 0 {
                    return Err(std::io::Error::other("JNI initialization"));
                }
                Ok(())
            })
        }
        .map_err(|e| e.to_string())?;
        Ok(attached)
    }

    pub(super) fn configure(
        &self,
        init: &libmpv2::MpvInitializer,
        request: &Request,
    ) -> libmpv2::Result<()> {
        init.set_option("ao", "audiotrack")?;
        if let Some(ca) = &request.ca {
            init.set_option("tls-ca-file", ca.as_str())?;
        }
        let runtime = self.runtime(request);
        if let Some(surface) = &self.surface {
            init.set_option("wid", surface.as_obj().as_raw() as i64)?;
            if runtime.gpu_vo {
                init.set_option("vo", "gpu-next,gpu")?;
                init.set_option("gpu-context", "android")?;
                if let Some([w, h]) = request.surface_size
                    && w > 0
                    && h > 0
                {
                    let size = format!("{w}x{h}");
                    set_optional(init, "android-surface-size", size.as_str())?;
                }
                if request.hardware == DecodeMode::Software {
                    init.set_option("hwdec", "no")?;
                } else {
                    init.set_option("hwdec", "mediacodec-copy")?;
                    init.set_option("hwdec-codecs", "all")?;
                }
                if request.hdr.enabled() {
                    set_optional(init, "target-colorspace-hint", "yes")?;
                }
            } else {
                init.set_option("vo", "mediacodec_embed")?;
                init.set_option("hwdec", "mediacodec")?;
                init.set_option("hwdec-codecs", "all")?;
            }
        } else {
            init.set_option("vid", "no")?;
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_giligili_MpvPlayer_open(
    mut env: JNIEnv,
    _: JClass,
    surface: JObject,
    data: JString,
) -> jlong {
    let Ok(vm) = env.get_java_vm() else { return 0 };
    let Ok(data) = env.get_string(&data) else {
        return 0;
    };
    let Ok(request) = serde_json::from_str::<Request>(&String::from(data)) else {
        return 0;
    };
    let surface = if surface.is_null() {
        None
    } else {
        env.new_global_ref(surface).ok()
    };
    if request.audio_only != surface.is_none() {
        return 0;
    }
    open(Target { vm, surface }, request)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_giligili_MpvPlayer_control(
    _: JNIEnv,
    _: JClass,
    id: jlong,
    op: i32,
    value: jlong,
) {
    control(id, op, value)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_giligili_MpvPlayer_poll(
    env: JNIEnv,
    _: JClass,
    id: jlong,
) -> jstring {
    poll(id)
        .and_then(|data| env.new_string(data).ok())
        .map(JString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_validation_matches_zero_copy_gpu_and_software_modes() {
        let zero_copy = Runtime {
            audio_only: false,
            gpu_vo: false,
            hardware: DecodeMode::Auto,
        };
        assert!(validate_state(&zero_copy, Some("mediacodec_embed"), Some("mediacodec")).is_ok());
        assert!(validate_state(&zero_copy, Some("gpu-next"), Some("mediacodec")).is_err());
        assert!(validate_state(&zero_copy, Some("mediacodec_embed"), Some("no")).is_err());

        let software = Runtime {
            audio_only: false,
            gpu_vo: true,
            hardware: DecodeMode::Software,
        };
        assert!(validate_state(&software, Some("gpu-next"), Some("no")).is_ok());
        assert!(validate_state(&software, Some("gpu"), Some("")).is_ok());
        assert!(validate_state(&software, Some("gpu-next"), Some("mediacodec")).is_err());
        assert!(validate_state(&software, Some("mediacodec_embed"), Some("no")).is_err());

        let hw_sr = Runtime {
            audio_only: false,
            gpu_vo: true,
            hardware: DecodeMode::Auto,
        };
        assert!(validate_state(&hw_sr, Some("gpu-next"), Some("mediacodec-copy")).is_ok());
        assert!(validate_state(&hw_sr, Some("gpu"), Some("mediacodec")).is_ok());
        assert!(validate_state(&hw_sr, Some("gpu-next"), Some("no")).is_ok());
        assert!(validate_state(&hw_sr, Some("mediacodec_embed"), Some("mediacodec")).is_err());

        let audio = Runtime {
            audio_only: true,
            gpu_vo: false,
            hardware: DecodeMode::Auto,
        };
        assert!(validate_state(&audio, None, None).is_ok());
    }
}
