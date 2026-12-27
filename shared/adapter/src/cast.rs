use std::net::SocketAddr;

use app_core::cast::{Device, DeviceId, Protocol, Receiver, ReceiverPlayback};
use media_core::source::Media;
use oxicast::DeviceInfo;

use crate::{chromecast, dlna};

pub(crate) fn discover(protocol: Protocol) -> Result<Vec<Device>, String> {
    match protocol {
        Protocol::Dlna => dlna::discover().map(|devices| {
            devices
                .into_iter()
                .map(|device| {
                    Device::new(
                        DeviceId::Dlna(device.id.clone()),
                        device.name.clone(),
                        device.address,
                        device,
                    )
                })
                .collect()
        }),
        Protocol::Chromecast => chromecast::discover().map(|devices| {
            devices
                .into_iter()
                .map(|device| {
                    Device::new(
                        DeviceId::Chromecast(SocketAddr::new(device.ip, device.port)),
                        device.name.clone(),
                        device.ip,
                        ChromecastReceiver(device),
                    )
                })
                .collect()
        }),
    }
}

impl Receiver for dlna::Device {
    fn start(
        &self,
        media: Media,
        title: &str,
        _position: f64,
    ) -> Result<Box<dyn ReceiverPlayback>, String> {
        Ok(Box::new(dlna::Session::start(self.clone(), media, title)?))
    }
}

impl ReceiverPlayback for dlna::Session {
    fn play(&self) -> Result<(), String> {
        dlna::Session::play_resume(self)
    }

    fn pause(&self) -> Result<(), String> {
        dlna::Session::pause(self)
    }

    fn seek(&self, position: f64) -> Result<(), String> {
        dlna::Session::seek(self, position)
    }

    fn set_volume(&self, volume: u8) -> Result<(), String> {
        dlna::Session::set_volume(self, volume)
    }

    fn stop(self: Box<Self>) -> Result<(), String> {
        dlna::Session::stop(&self)
    }
}

struct ChromecastReceiver(DeviceInfo);

impl Receiver for ChromecastReceiver {
    fn start(
        &self,
        media: Media,
        title: &str,
        position: f64,
    ) -> Result<Box<dyn ReceiverPlayback>, String> {
        Ok(Box::new(chromecast::Session::start(self.0.clone(), media, title, position)?))
    }
}

impl ReceiverPlayback for chromecast::Session {
    fn play(&self) -> Result<(), String> {
        chromecast::Session::play(self)
    }

    fn pause(&self) -> Result<(), String> {
        chromecast::Session::pause(self)
    }

    fn seek(&self, position: f64) -> Result<(), String> {
        chromecast::Session::seek(self, position)
    }

    fn set_volume(&self, volume: u8) -> Result<(), String> {
        chromecast::Session::set_volume(self, volume)
    }

    fn stop(self: Box<Self>) -> Result<(), String> {
        chromecast::Session::stop(*self)
    }
}
