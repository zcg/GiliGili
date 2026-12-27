#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::{
    ffi::CString,
    fs,
    path::{Path, PathBuf},
    ptr,
};

use libmpv2::Mpv;
use libmpv2_sys as sys;
use media_core::playback::{EnhancementPipeline as Pipeline, EnhancementTier, SuperResolution};

pub type Shader = (&'static str, &'static [u8]);

macro_rules! shader {
    ($path:literal) => {
        ($path, include_bytes!(concat!("../shaders/", $path)) as &[u8])
    };
}

pub const SMALL: Shader = shader!("Anime4K_Upscale_CNN_x2_S.glsl");
pub const MEDIUM: Shader = shader!("Anime4K_Upscale_CNN_x2_M.glsl");
pub const RESTORE_S: Shader = shader!("Anime4K_Restore_CNN_Soft_S.glsl");
pub const RESTORE_M: Shader = shader!("Anime4K_Restore_CNN_M.glsl");
pub const FSRCNNX: Shader = shader!("fsrcnnx/FSRCNNX_x2_8-0-4-1.glsl");
pub const CAS: Shader = shader!("CAS.glsl");
pub const DEBAND: Shader = shader!("Deband.glsl");
pub const CFL: Shader = shader!("CfL_Prediction.glsl");
pub const ART: Shader = shader!("ArtCNN_C4F16.glsl");
pub const ART_FRAGMENT: Shader = shader!("ArtCNN_C4F16_Fragment.glsl");
pub const FSR_EASU: Shader = shader!("fsr/FSR_EASU.glsl");
pub const FSR_RCAS: Shader = shader!("fsr/FSR_RCAS.glsl");

pub const FSRCNNX_SOURCE: &str = include_str!("../shaders/fsrcnnx/FSRCNNX_x2_8-0-4-1.glsl");
pub const ART_FRAGMENT_SOURCE: &str = include_str!("../shaders/ArtCNN_C4F16_Fragment.glsl");

pub fn stages(pipeline: Pipeline, compute: bool) -> &'static [Shader] {
    use SuperResolution::*;

    match pipeline {
        Pipeline::Anime4kRestore(plan) => match (plan.tier, plan.upscale) {
            (EnhancementTier::Performance, false) => &[RESTORE_S],
            (EnhancementTier::Quality, false) => &[RESTORE_M],
            (EnhancementTier::Performance, true) => &[RESTORE_S, SMALL],
            (EnhancementTier::Quality, true) => &[RESTORE_M, MEDIUM],
        },
        Pipeline::Cas => &[CAS],
        Pipeline::CasDeband => &[DEBAND, CAS],
        Pipeline::CasCflDeband => &[DEBAND, CAS, CFL],
        Pipeline::Anime4kSCfl => &[CFL, SMALL],
        Pipeline::Anime4kMCfl => &[CFL, MEDIUM],
        Pipeline::FsrcnnxCfl => &[CFL, FSRCNNX],
        Pipeline::ArtCnnCfl if compute => &[CFL, ART],
        Pipeline::ArtCnnCfl => &[CFL, ART_FRAGMENT],
        Pipeline::Preset(ArtCnnC4F16) if compute => &[ART],
        Pipeline::Preset(ArtCnnC4F16) => &[ART_FRAGMENT],
        Pipeline::Preset(Fsr) => &[FSR_EASU, FSR_RCAS],
        Pipeline::Preset(Fsrcnnx) => &[FSRCNNX],
        Pipeline::Preset(Anime4kS) => &[SMALL],
        Pipeline::Preset(Anime4kM) => &[MEDIUM],
        Pipeline::Preset(Off | Apple | Automatic | Eco | ClassicAnime(_))
        | Pipeline::Bilinear
        | Pipeline::D3d11
        | Pipeline::Spatial(_)
        | Pipeline::MetalFsr
        | Pipeline::MetalCas(_)
        | Pipeline::MetalFsrcnnx
        | Pipeline::MetalArtCnn
        | Pipeline::MetalAnime4kRestore(_)
        | Pipeline::MetalAnime4kS
        | Pipeline::MetalAnime4kM => &[],
    }
}

pub fn notices(pipeline: Pipeline) -> &'static [Shader] {
    match pipeline {
        Pipeline::FsrcnnxCfl | Pipeline::Preset(SuperResolution::Fsrcnnx) => {
            &[shader!("fsrcnnx/COPYING"), shader!("fsrcnnx/COPYING.LESSER")]
        }
        Pipeline::Preset(SuperResolution::Fsr) => &[shader!("fsr/LICENSE.AMD")],
        Pipeline::Cas | Pipeline::CasDeband | Pipeline::CasCflDeband => &[shader!("LICENSE.CAS")],
        _ => &[],
    }
}

pub fn stage_pipeline(
    directory: &Path,
    pipeline: Pipeline,
    compute: bool,
) -> Result<Vec<PathBuf>, String> {
    let write = |name: &str, bytes: &[u8]| -> std::io::Result<PathBuf> {
        let path = directory.join(name);
        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, bytes)?;
        }
        Ok(path)
    };
    for &(name, bytes) in notices(pipeline) {
        write(name, bytes).map_err(|e| e.to_string())?;
    }
    let mut paths = Vec::new();
    if let Pipeline::Anime4kRestore(plan) = pipeline
        && let Some([w, h]) = plan.downscale
    {
        let name = format!("resize-{w}x{h}.glsl");
        let shader = format!(
            "//!HOOK MAIN\n//!BIND HOOKED\n//!WIDTH {w}\n//!HEIGHT {h}\nvec4 hook() {{ return HOOKED_tex(HOOKED_pos); }}\n"
        );
        paths.push(write(&name, shader.as_bytes()).map_err(|e| e.to_string())?);
    }
    for &(name, bytes) in stages(pipeline, compute) {
        paths.push(write(name, bytes).map_err(|e| e.to_string())?);
    }
    Ok(paths)
}

pub fn stage_preset(
    directory: &Path,
    preset: SuperResolution,
    compute: bool,
) -> Result<Vec<PathBuf>, String> {
    if preset == SuperResolution::Off {
        return Ok(Vec::new());
    }
    stage_pipeline(directory, Pipeline::Preset(preset), compute)
}

pub fn shader_cpath(path: &Path) -> Result<CString, String> {
    #[cfg(unix)]
    let bytes = path.as_os_str().as_bytes();
    #[cfg(windows)]
    let bytes = path.to_str().ok_or("播放器无法识别 shader 路径")?.as_bytes();
    CString::new(bytes).map_err(|error| error.to_string())
}

pub fn apply_glsl_shaders(mpv: &Mpv, paths: &[CString]) -> Result<(), String> {
    let mut values: Vec<_> = paths
        .iter()
        .map(|path| sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 { string: path.as_ptr().cast_mut() },
            format: sys::mpv_format_MPV_FORMAT_STRING,
        })
        .collect();
    let mut list = sys::mpv_node_list {
        num: values.len() as i32,
        values: values.as_mut_ptr(),
        keys: ptr::null_mut(),
    };
    let mut node = sys::mpv_node {
        u: sys::mpv_node__bindgen_ty_1 { list: &mut list },
        format: sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
    };
    let status = unsafe {
        sys::mpv_set_property(
            mpv.ctx.as_ptr(),
            c"glsl-shaders".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            ptr::from_mut(&mut node).cast(),
        )
    };
    if status < 0 {
        return Err(libmpv2::Error::Raw(status).to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_staging_writes_expected_glsl_files_and_notices() {
        let base =
            std::env::temp_dir().join(format!("giligili-shader-stage-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);

        assert!(stage_preset(&base, SuperResolution::Off, false).unwrap().is_empty());

        let anime_s = stage_preset(&base, SuperResolution::Anime4kS, false).unwrap();
        assert_eq!(anime_s.len(), 1);
        assert!(anime_s[0].ends_with("Anime4K_Upscale_CNN_x2_S.glsl"));
        assert!(anime_s[0].is_file());

        let anime_m = stage_preset(&base, SuperResolution::Anime4kM, false).unwrap();
        assert_eq!(anime_m.len(), 1);
        assert!(anime_m[0].ends_with("Anime4K_Upscale_CNN_x2_M.glsl"));
        assert!(anime_m[0].is_file());

        let fsrcnnx = stage_preset(&base, SuperResolution::Fsrcnnx, false).unwrap();
        assert_eq!(fsrcnnx.len(), 1);
        assert!(fsrcnnx[0].ends_with("fsrcnnx/FSRCNNX_x2_8-0-4-1.glsl"));
        assert!(base.join("fsrcnnx/COPYING").is_file());

        let art_frag = stage_preset(&base, SuperResolution::ArtCnnC4F16, false).unwrap();
        assert_eq!(art_frag.len(), 1);
        assert!(art_frag[0].ends_with("ArtCNN_C4F16_Fragment.glsl"));

        let art_compute = stage_preset(&base, SuperResolution::ArtCnnC4F16, true).unwrap();
        assert_eq!(art_compute.len(), 1);
        assert!(art_compute[0].ends_with("ArtCNN_C4F16.glsl"));

        let _ = fs::remove_dir_all(&base);
    }
}
