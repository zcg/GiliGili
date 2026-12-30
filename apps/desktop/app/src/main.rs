#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(test)]
mod subtitles;

use app_core::Application;
use storage::{backup::WebDav, cache::Cache, offline::LocalFiles};

fn main() {
    #[cfg(target_os = "linux")]
    memory_allocator::initialize_linux();

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    if let Some(status) = platform::uninstall::run_helper(storage::uninstall::clear) {
        std::process::exit(status);
    }

    #[cfg(target_os = "macos")]
    if let Err(error) = platform::desktop::launchers::open_from_terminal() {
        eprintln!("无法打开 GiliGili：{error}");
        std::process::exit(1);
    }

    app_ui::run(
        storage::backup::LocalFiles,
        |app| {
            media_mpv_desktop::MpvBackend::default()
                .with_relay(adapter::playback_relay)
                .with_component_download(move |tag, name| app.updates().download_component(tag, name))
        },
        |prefs| {
            let cache = Cache::open_or_memory(prefs.cache_max_bytes);
            Ok(Application::new(
                adapter::connect(
                    prefs,
                    cache,
                    adapter::MediaBudget::Standard,
                    env!("CARGO_PKG_VERSION"),
                ),
                storage::Repositories,
                WebDav,
                LocalFiles,
            )
            .with_snapshots(storage::snapshots::PageSnapshots::open_or_memory()))
        },
    );
}
