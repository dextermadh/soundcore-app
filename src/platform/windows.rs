//! WinRT Bluetooth for the control channel, Core Audio for the volume, and the
//! system media controls for the players.

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex, split};
use windows::{
    Devices::{
        Bluetooth::Rfcomm::{RfcommDeviceService, RfcommServiceId},
        Enumeration::DeviceInformation,
    },
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Sessions,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Networking::Sockets::StreamSocket,
    Storage::Streams::{DataReader, DataWriter, InputStreamOptions},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
            MMDeviceEnumerator, eRender,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, STGM_READ,
        },
    },
    core::GUID,
};

use crate::media::{Action, Track};

/// The speaker's name, which Windows also puts in its audio output's name.
pub type Address = String;

pub async fn connect() -> Result<(Address, DuplexStream, ()), String> {
    let bluetooth = |e: windows::core::Error| format!("Bluetooth error: {e}");
    let unreachable =
        |e: windows::core::Error| format!("Couldn't reach the speaker. Is it on and nearby? ({e})");

    let service =
        RfcommServiceId::FromUuid(GUID::from_u128(super::SELECT_4_GO)).map_err(bluetooth)?;
    let selector = RfcommDeviceService::GetDeviceSelector(&service).map_err(bluetooth)?;
    let found = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .map_err(bluetooth)?
        .await
        .map_err(bluetooth)?;
    // shortcut: uses the first paired Select 4 Go, add a picker when someone owns two
    if found.Size().map_err(bluetooth)? == 0 {
        return Err(
            "No Select 4 Go is paired. Pair it in your system's Bluetooth settings first.".into(),
        );
    }
    let id = found.GetAt(0).and_then(|d| d.Id()).map_err(bluetooth)?;
    let service = RfcommDeviceService::FromIdAsync(&id)
        .map_err(unreachable)?
        .await
        .map_err(unreachable)?;
    let name = service
        .Device()
        .and_then(|d| d.Name())
        .map_err(bluetooth)?
        .to_string();

    let socket = StreamSocket::new().map_err(bluetooth)?;
    let host = service.ConnectionHostName().map_err(bluetooth)?;
    let port = service.ConnectionServiceName().map_err(bluetooth)?;
    socket
        .ConnectAsync(&host, &port)
        .map_err(unreachable)?
        .await
        .map_err(unreachable)?;

    let reader = DataReader::CreateDataReader(&socket.InputStream().map_err(bluetooth)?)
        .map_err(bluetooth)?;
    reader
        .SetInputStreamOptions(InputStreamOptions::Partial)
        .map_err(bluetooth)?;
    let writer = DataWriter::CreateDataWriter(&socket.OutputStream().map_err(bluetooth)?)
        .map_err(bluetooth)?;

    let (app, link) = duplex(1024);
    let (mut from_app, mut to_app) = split(link);
    tokio::spawn(async move {
        let receive = async {
            loop {
                let n = reader.LoadAsync(512)?.await?;
                if n == 0 {
                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(());
                }
                let mut chunk = vec![0; n as usize];
                reader.ReadBytes(&mut chunk)?;
                to_app.write_all(&chunk).await?;
            }
        };
        let _ = receive.await;
        let _ = to_app.shutdown().await; // the app sees this as the speaker disconnecting
    });
    tokio::spawn(async move {
        let mut chunk = [0; 512];
        while let Ok(n @ 1..) = from_app.read(&mut chunk).await {
            let Ok(sent) = writer
                .WriteBytes(&chunk[..n])
                .and_then(|()| writer.StoreAsync())
            else {
                break;
            };
            if sent.await.is_err() {
                break;
            }
        }
        let _ = socket.Close(); // also ends the receiving task
    });
    Ok((name, app, ()))
}

pub fn set_volume(name: &Address, volume: f32) -> Result<(), String> {
    let set = || -> windows::core::Result<bool> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // already done on the UI thread, which is fine
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let outputs = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..outputs.GetCount()? {
                let output = outputs.Item(i)?;
                let label = output
                    .OpenPropertyStore(STGM_READ)?
                    .GetValue(&PKEY_Device_FriendlyName)?
                    .to_string();
                if label.contains(name.as_str()) {
                    let endpoint: IAudioEndpointVolume = output.Activate(CLSCTX_ALL, None)?;
                    endpoint.SetMasterVolumeLevelScalar(volume, std::ptr::null())?;
                    return Ok(true);
                }
            }
            Ok(false)
        }
    };
    match set() {
        Ok(true) => Ok(()),
        Ok(false) => {
            Err("To change the volume, connect the speaker as an audio output first.".into())
        }
        Err(e) => Err(format!("Couldn't set the volume: {e}")),
    }
}

/// Controls the player Windows itself shows in its media controls.
#[derive(Default)]
pub struct Media {
    session: Option<Session>,
}

impl Media {
    pub fn now_playing(&mut self) -> Option<Track> {
        let read = || -> windows::core::Result<(Session, Track)> {
            let session = Sessions::RequestAsync()?.join()?.GetCurrentSession()?;
            let details = session.TryGetMediaPropertiesAsync()?.join()?;
            let track = Track {
                title: details.Title()?.to_string(),
                artist: details.Artist()?.to_string(),
                playing: session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
            };
            Ok((session, track))
        };
        let (session, track) = read().ok().unzip(); // no session is reported as an error
        self.session = session;
        track
    }

    pub fn control(&mut self, action: Action) {
        let Some(session) = &self.session else {
            return;
        };
        // A player that ignores this simply keeps showing the same track.
        let _ = match action {
            Action::Previous => session.TrySkipPreviousAsync(),
            Action::PlayPause => session.TryTogglePlayPauseAsync(),
            Action::Next => session.TrySkipNextAsync(),
        }
        .and_then(|done| done.join());
    }
}
