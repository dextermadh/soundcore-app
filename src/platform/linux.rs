//! BlueZ over D-Bus, and MPRIS for the media players.

use std::time::Duration;

use bluer::{
    Session, Uuid,
    rfcomm::{Profile, ProfileHandle, Role, Stream},
};
use dbus::arg::{PropMap, prop_cast};
use dbus::blocking::{
    Connection,
    stdintf::org_freedesktop_dbus::{ObjectManager, Properties},
};
use futures::StreamExt;

use crate::media::{Action, Track};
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

/// Controls the player that is playing, or else the one that played last.
#[derive(Default)]
pub struct Media {
    bus: Option<Connection>,
    player: Option<String>,
}

const MPRIS: &str = "org.mpris.MediaPlayer2.";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

fn player<'a>(bus: &'a Connection, name: &'a str) -> dbus::blocking::Proxy<'a, &'a Connection> {
    bus.with_proxy(name, "/org/mpris/MediaPlayer2", Duration::from_millis(500))
}

impl Media {
    pub fn now_playing(&mut self) -> Option<Track> {
        if self.bus.is_none() {
            self.bus = Connection::new_session().ok();
        }
        let bus = self.bus.as_ref()?;
        let daemon = bus.with_proxy("org.freedesktop.DBus", "/", Duration::from_millis(500));
        let names: Result<(Vec<String>,), _> =
            daemon.method_call("org.freedesktop.DBus", "ListNames", ());
        let Ok((names,)) = names else {
            self.bus = None; // reconnect next time
            return None;
        };
        let (name, track) = names
            .into_iter()
            .filter(|name| name.starts_with(MPRIS))
            .filter_map(|name| {
                let track = track(&player(bus, &name).get_all(PLAYER).ok()?)?;
                Some((name, track))
            })
            .max_by_key(|(name, track)| (track.playing, self.player.as_ref() == Some(name)))?;
        self.player = Some(name);
        Some(track)
    }

    pub fn control(&mut self, action: Action) {
        let (Some(bus), Some(name)) = (&self.bus, &self.player) else {
            return;
        };
        let method = match action {
            Action::Previous => "Previous",
            Action::PlayPause => "PlayPause",
            Action::Next => "Next",
        };
        // A player that ignores this simply keeps showing the same track.
        let _: Result<(), _> = player(bus, name).method_call(PLAYER, method, ());
    }
}

/// `None` for a player with nothing loaded.
fn track(properties: &PropMap) -> Option<Track> {
    let status = prop_cast::<String>(properties, "PlaybackStatus")?;
    if status == "Stopped" {
        return None;
    }
    let metadata = prop_cast::<PropMap>(properties, "Metadata")?;
    let artists = prop_cast::<Vec<String>>(metadata, "xesam:artist");
    Some(Track {
        title: prop_cast::<String>(metadata, "xesam:title")
            .cloned()
            .unwrap_or_default(),
        artist: artists.map(|a| a.join(", ")).unwrap_or_default(),
        playing: status == "Playing",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::arg::Variant;

    #[test]
    fn reads_a_track() {
        let properties = |status: &str| {
            let mut metadata = PropMap::new();
            metadata.insert("xesam:title".into(), Variant(Box::new("Song".to_owned())));
            let artists = vec!["A".to_owned(), "B".to_owned()];
            metadata.insert("xesam:artist".into(), Variant(Box::new(artists)));
            let mut all = PropMap::new();
            all.insert(
                "PlaybackStatus".into(),
                Variant(Box::new(status.to_owned())),
            );
            all.insert("Metadata".into(), Variant(Box::new(metadata)));
            all
        };
        let paused = track(&properties("Paused")).unwrap();
        assert_eq!(
            (&*paused.title, &*paused.artist, paused.playing),
            ("Song", "A, B", false)
        );
        assert!(track(&properties("Playing")).unwrap().playing);
        assert_eq!(track(&properties("Stopped")), None);
    }
}
