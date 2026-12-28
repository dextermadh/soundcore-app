//! BlueZ over D-Bus.

use std::time::Duration;

use bluer::{
    Session, Uuid,
    rfcomm::{Profile, ProfileHandle, Role, Stream},
};
use dbus::blocking::{
    Connection,
    stdintf::org_freedesktop_dbus::{ObjectManager, Properties},
};
use futures::StreamExt;

pub use bluer::Address;

const SELECT_4_GO: Uuid = Uuid::from_u128(super::SELECT_4_GO);

/// The profile handle must outlive the stream: dropping it makes BlueZ close the channel.
pub async fn connect() -> Result<(Address, Stream, ProfileHandle), String> {
    let bluetooth = |e: bluer::Error| format!("Bluetooth error: {e}");
    let session = Session::new().await.map_err(bluetooth)?;
    let adapter = session.default_adapter().await.map_err(bluetooth)?;
    if !adapter.is_powered().await.map_err(bluetooth)? {
        return Err("Bluetooth is turned off.".into());
    }

    // shortcut: uses the first paired Select 4 Go, add a picker when someone owns two
    let mut found = None;
    for address in adapter.device_addresses().await.map_err(bluetooth)? {
        let device = adapter.device(address).map_err(bluetooth)?;
        if device.is_paired().await.map_err(bluetooth)?
            && device
                .uuids()
                .await
                .map_err(bluetooth)?
                .is_some_and(|u| u.contains(&SELECT_4_GO))
        {
            found = Some(device);
            break;
        }
    }
    let device = found
        .ok_or("No Select 4 Go is paired. Pair it in your system's Bluetooth settings first.")?;

    let mut profile = session
        .register_profile(Profile {
            uuid: SELECT_4_GO,
            role: Some(Role::Client),
            auto_connect: Some(false),
            ..Default::default()
        })
        .await
        .map_err(bluetooth)?;
    // BlueZ only finishes connect_profile once the incoming channel is accepted.
    let accept = async {
        match profile.next().await {
            Some(request) => request.accept(),
            None => std::future::pending().await,
        }
    };
    let (_, stream) = tokio::try_join!(device.connect_profile(&SELECT_4_GO), accept)
        .map_err(|e| format!("Couldn't reach the speaker. Is it on and nearby? ({e})"))?;
    Ok((device.address(), stream, profile))
}

/// The speaker rejects volume on its control channel, so this uses standard Bluetooth remote volume.
/// Going through BlueZ and not the audio server matters: PipeWire holds changes back while idle.
pub fn set_volume(address: &Address, volume: f32) -> Result<(), String> {
    const TRANSPORT: &str = "org.bluez.MediaTransport1";
    let bluetooth = |e: dbus::Error| format!("Couldn't set the volume: {e}");
    let bus = Connection::new_system().map_err(bluetooth)?;
    let bluez = |path| bus.with_proxy("org.bluez", path, Duration::from_secs(2));
    let device = format!("/dev_{}/", address.to_string().replace(':', "_"));
    let objects = bluez(dbus::Path::from("/"))
        .get_managed_objects()
        .map_err(bluetooth)?;
    let (path, _) = objects
        .into_iter()
        .find(|(path, interfaces)| path.contains(&device) && interfaces.contains_key(TRANSPORT))
        .ok_or("To change the volume, connect the speaker as an audio output first.")?;
    let level = (volume * 127.0).round() as u16;
    bluez(path)
        .set(TRANSPORT, "Volume", level)
        .map_err(bluetooth)
}
