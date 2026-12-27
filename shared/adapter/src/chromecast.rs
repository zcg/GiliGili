use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::mpsc,
    thread,
    time::Duration,
};

use media_core::source::Media;
use oxicast::{
    Capability, CastApp, CastClient, CastEvent, DeviceInfo, MediaInfo, MediaMetadata, PlayerState,
};
use tokio::runtime::{Builder, Runtime};

use crate::cast_relay::{MIME_TYPE, Relay, cdn_client};

const SEARCH_TIME: Duration = Duration::from_secs(4);
const CONNECT_TIME: Duration = Duration::from_secs(18);
const STOP_TIME: Duration = Duration::from_secs(4);

pub(crate) fn discover() -> Result<Vec<DeviceInfo>, String> {
    let runtime = runtime()?;
    let devices = runtime
        .block_on(oxicast::discovery::discover_devices(SEARCH_TIME))
        .map_err(|error| error.to_string())?;
    Ok(devices
        .into_iter()
        .filter(|device| device.capabilities.contains(&Capability::VideoOutput))
        .collect())
}

enum Command {
    Play(mpsc::SyncSender<Result<(), String>>),
    Pause(mpsc::SyncSender<Result<(), String>>),
    Seek(f64, mpsc::SyncSender<Result<(), String>>),
    SetVolume(u8, mpsc::SyncSender<Result<(), String>>),
    Stop,
}

pub(crate) struct Session {
    commands: async_channel::Sender<Command>,
    stopped: mpsc::Receiver<Result<(), String>>,
}

impl Session {
    pub(crate) fn start(
        device: DeviceInfo,
        media: Media,
        title: &str,
        position: f64,
    ) -> Result<Self, String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .map_err(|error| format!("无法访问局域网。{error}"))?;
        socket
            .connect(SocketAddr::new(device.ip, device.port))
            .map_err(|error| format!("无法选择投屏网络接口。{error}"))?;
        let local = socket.local_addr().map_err(|error| error.to_string())?.ip();
        let relay = Relay::start(local, device.ip, media, cdn_client()?)?;
        let media = MediaInfo::new(relay.uri(), MIME_TYPE).metadata(MediaMetadata::Generic {
            title: Some(title.to_owned()),
            subtitle: None,
            images: Vec::new(),
        });
        let runtime = runtime()?;
        let (ready, started) = mpsc::sync_channel(1);
        let (finished, stopped) = mpsc::sync_channel(1);
        let (commands, rx) = async_channel::bounded(8);
        thread::Builder::new()
            .name("giligili-chromecast".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let _relay = relay;
                    let client = match tokio::time::timeout(CONNECT_TIME, device.connect()).await {
                        Ok(Ok(client)) => client,
                        Ok(Err(error)) => {
                            let _ = ready.send(Err(error.to_string()));
                            return;
                        }
                        Err(_) => {
                            let _ = ready.send(Err("Chromecast 连接超时。".into()));
                            return;
                        }
                    };
                    let result = tokio::time::timeout(CONNECT_TIME, load(&client, &media, position))
                        .await
                        .unwrap_or_else(|_| Err("Chromecast 未能开始播放。".into()));
                    let started = result.is_ok();
                    if ready.send(result).is_ok() && started {
                        while let Ok(command) = rx.recv().await {
                            match command {
                                Command::Play(reply) => {
                                    let res = tokio::time::timeout(STOP_TIME, client.play())
                                        .await
                                        .map_err(|_| "Chromecast 播放超时。".to_owned())
                                        .and_then(|r| r.map(|_| ()).map_err(|e| e.to_string()));
                                    let _ = reply.send(res);
                                }
                                Command::Pause(reply) => {
                                    let res = tokio::time::timeout(STOP_TIME, client.pause())
                                        .await
                                        .map_err(|_| "Chromecast 暂停超时。".to_owned())
                                        .and_then(|r| r.map(|_| ()).map_err(|e| e.to_string()));
                                    let _ = reply.send(res);
                                }
                                Command::Seek(pos, reply) => {
                                    let pos = if pos.is_finite() && pos >= 0. { pos } else { 0. };
                                    let res = tokio::time::timeout(STOP_TIME, client.seek(pos))
                                        .await
                                        .map_err(|_| "Chromecast 跳转超时。".to_owned())
                                        .and_then(|r| r.map(|_| ()).map_err(|e| e.to_string()));
                                    let _ = reply.send(res);
                                }
                                Command::SetVolume(vol, reply) => {
                                    let level = f32::from(vol.min(100)) / 100.0;
                                    let res = tokio::time::timeout(STOP_TIME, client.set_volume(level))
                                        .await
                                        .map_err(|_| "Chromecast 音量调节超时。".to_owned())
                                        .and_then(|r| r.map(|_| ()).map_err(|e| e.to_string()));
                                    let _ = reply.send(res);
                                }
                                Command::Stop => break,
                            }
                        }
                    }
                    let result = tokio::time::timeout(STOP_TIME, client.stop_media())
                        .await
                        .map_err(|_| "Chromecast 停止超时。".to_owned())
                        .and_then(|result| result.map(|_| ()).map_err(|error| error.to_string()));
                    let _ = client.close().await;
                    let _ = finished.send(result);
                });
            })
            .map_err(|error| format!("无法启动 Chromecast。{error}"))?;
        started.recv().map_err(|_| "Chromecast 已断开。")??;
        Ok(Self { commands, stopped })
    }

    fn send(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<(), String>>) -> Command,
    ) -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.commands
            .send_blocking(build(tx))
            .map_err(|_| "Chromecast 已断开。".to_owned())?;
        rx.recv_timeout(STOP_TIME + Duration::from_secs(2))
            .map_err(|_| "Chromecast 未响应控制指令。".to_owned())?
    }

    pub(crate) fn play(&self) -> Result<(), String> {
        self.send(Command::Play)
    }

    pub(crate) fn pause(&self) -> Result<(), String> {
        self.send(Command::Pause)
    }

    pub(crate) fn seek(&self, position: f64) -> Result<(), String> {
        self.send(|tx| Command::Seek(position, tx))
    }

    pub(crate) fn set_volume(&self, volume: u8) -> Result<(), String> {
        self.send(|tx| Command::SetVolume(volume, tx))
    }

    pub(crate) fn stop(self) -> Result<(), String> {
        let _ = self.commands.try_send(Command::Stop);
        self.commands.close();
        self.stopped
            .recv_timeout(STOP_TIME + Duration::from_secs(3))
            .map_err(|_| "Chromecast 未确认停止。".to_owned())?
    }
}

fn runtime() -> Result<Runtime, String> {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("无法启动 Chromecast 服务。{error}"))
}

async fn load(client: &CastClient, media: &MediaInfo, position: f64) -> Result<(), String> {
    client
        .launch_app(&CastApp::DefaultMediaReceiver)
        .await
        .map_err(|error| error.to_string())?;
    let status = client
        .load_media(media, true, position, None)
        .await
        .map_err(|error| error.to_string())?;
    let playing = |state| matches!(state, PlayerState::Playing | PlayerState::Paused);
    if playing(status.player_state) {
        return Ok(());
    }
    while let Some(event) = client.next_event().await {
        match event {
            CastEvent::MediaStatusChanged(next)
                if next.media_session_id == status.media_session_id && playing(next.player_state) =>
            {
                return Ok(());
            }
            CastEvent::LoadFailed { .. } => return Err("Chromecast 无法加载媒体。".into()),
            CastEvent::Disconnected(_) => break,
            _ => {}
        }
    }
    Err("Chromecast 已断开。".into())
}
