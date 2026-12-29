//! IOBluetooth for the control channel, Core Audio for the volume, and AppleScript for the players.
//!
//! IOBluetooth only works on the main thread, so everything touching it is queued there, where the
//! window's event loop runs it.

use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    process::Command,
    ptr::NonNull,
};

use dispatch2::DispatchQueue;
use objc2::{AnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectSetPropertyData, kAudioDevicePropertyDeviceUID,
    kAudioHardwarePropertyDevices, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
};
use objc2_foundation::{NSObject, NSString};
use objc2_io_bluetooth::{IOBluetoothDevice, IOBluetoothRFCOMMChannel, IOBluetoothSDPUUID};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex, split},
    sync::{mpsc, oneshot},
};

use crate::media::{Action, Track};

/// The speaker's Bluetooth address, like "00-11-22-aa-bb-cc".
pub type Address = String;

type Opened = oneshot::Sender<Result<Address, String>>;

struct Events {
    address: Address,
    opened: Cell<Option<Opened>>,
    received: RefCell<Option<mpsc::UnboundedSender<Vec<u8>>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = Events]
    struct Delegate;

    impl Delegate {
        #[unsafe(method(rfcommChannelOpenComplete:status:))]
        fn open_complete(&self, _channel: Option<&IOBluetoothRFCOMMChannel>, status: i32) {
            if let Some(opened) = self.ivars().opened.take() {
                let _ = opened.send(if status == 0 { Ok(self.ivars().address.clone()) } else { Err(unreachable(status)) });
            }
        }

        #[unsafe(method(rfcommChannelData:data:length:))]
        fn data(&self, _channel: Option<&IOBluetoothRFCOMMChannel>, data: *mut c_void, length: usize) {
            if let (Some(received), false) = (&*self.ivars().received.borrow(), data.is_null()) {
                let _ = received.send(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) }.to_vec());
            }
        }

        #[unsafe(method(rfcommChannelClosed:))]
        fn closed(&self, _channel: Option<&IOBluetoothRFCOMMChannel>) {
            self.ivars().received.take(); // the app sees this as the speaker disconnecting
        }
    }
);

thread_local! {
    /// The open channel and its delegate. Only ever touched on the main thread.
    static LINK: RefCell<Option<(Retained<IOBluetoothRFCOMMChannel>, Retained<Delegate>)>> = const { RefCell::new(None) };
}

/// Closes the channel when dropped.
pub struct Link;

impl Drop for Link {
    fn drop(&mut self) {
        DispatchQueue::main().exec_async(close);
    }
}

fn close() {
    if let Some((channel, _delegate)) = LINK.take() {
        unsafe { channel.closeChannel() };
    }
}

fn unreachable(status: i32) -> String {
    format!("Couldn't reach the speaker. Is it on and nearby? (error {status:#x})")
}

pub async fn connect() -> Result<(Address, DuplexStream, Link), String> {
    let (opened, result) = oneshot::channel();
    let (received, mut incoming) = mpsc::unbounded_channel();
    DispatchQueue::main().exec_async(move || open(opened, received));
    let address = result
        .await
        .map_err(|_| "Bluetooth stopped responding.")??;

    let (app, link) = duplex(1024);
    let (mut from_app, mut to_app) = split(link);
    tokio::spawn(async move {
        while let Some(chunk) = incoming.recv().await {
            if to_app.write_all(&chunk).await.is_err() {
                break;
            }
        }
        let _ = to_app.shutdown().await;
    });
    tokio::spawn(async move {
        let mut chunk = [0; 512];
        while let Ok(n @ 1..) = from_app.read(&mut chunk).await {
            let mut data = chunk[..n].to_vec();
            DispatchQueue::main().exec_async(move || {
                LINK.with_borrow(|link| {
                    if let Some((channel, _)) = link {
                        // A failed write means the link is gone, which rfcommChannelClosed reports.
                        unsafe {
                            channel.writeSync_length(data.as_mut_ptr().cast(), data.len() as u16)
                        };
                    }
                });
            });
        }
    });
    Ok((address, app, Link))
}

/// Runs on the main thread. Reports through `opened`, now or from the delegate.
fn open(opened: Opened, received: mpsc::UnboundedSender<Vec<u8>>) {
    close();
    let start = || unsafe {
        let uuid = super::SELECT_4_GO.to_be_bytes();
        let uuid = IOBluetoothSDPUUID::uuidWithBytes_length(uuid.as_ptr().cast(), 16);
        let paired = IOBluetoothDevice::pairedDevices()
            .ok_or("Bluetooth is turned off or not allowed for this app.")?;
        let paired: Vec<_> = paired
            .iter()
            .filter_map(|d| d.downcast::<IOBluetoothDevice>().ok())
            .collect();
        // shortcut: uses the first paired Select 4 Go, add a picker when someone owns two
        let found = paired
            .iter()
            .find_map(|d| Some((d, d.getServiceRecordForUUID(uuid.as_deref())?)));
        let Some((device, service)) = found else {
            let named = |d: &&Retained<IOBluetoothDevice>| {
                let name: Option<Retained<NSString>> = msg_send![&***d, name];
                name.is_some_and(|n| n.to_string().contains("Select 4 Go"))
            };
            let device = paired.iter().find(named).ok_or(
                "No Select 4 Go is paired. Pair it in your system's Bluetooth settings first.",
            )?;
            device.performSDPQuery(None); // macOS hasn't looked up the speaker's services yet
            return Err(
                "Still reading the speaker's details. Try again in a few seconds.".to_owned(),
            );
        };
        let mut channel_id = 0;
        let status = service.getRFCOMMChannelID(&mut channel_id);
        if status != 0 {
            return Err(unreachable(status));
        }
        let address = device
            .addressString()
            .map(|a| a.to_string())
            .unwrap_or_default();
        Ok((device.clone(), channel_id, address))
    };
    let (device, channel_id, address) = match start() {
        Ok(found) => found,
        Err(message) => {
            let _ = opened.send(Err(message));
            return;
        }
    };
    let events = Events {
        address,
        opened: Cell::new(Some(opened)),
        received: RefCell::new(Some(received)),
    };
    let delegate = Delegate::alloc().set_ivars(events);
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    let mut channel = None;
    let target: &AnyObject = &delegate;
    let status = unsafe {
        device.openRFCOMMChannelAsync_withChannelID_delegate(
            Some(&mut channel),
            channel_id,
            Some(target),
        )
    };
    match channel {
        Some(channel) if status == 0 => LINK.set(Some((channel, delegate))),
        _ => {
            if let Some(opened) = delegate.ivars().opened.take() {
                let _ = opened.send(Err(unreachable(status)));
            }
        }
    }
}

pub fn set_volume(address: &Address, volume: f32) -> Result<(), String> {
    /// kAudioHardwareServiceDeviceProperty_VirtualMainVolume
    const MAIN_VOLUME: u32 = u32::from_be_bytes(*b"vmvc");
    let property = |selector, scope| AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    };
    let check = |status: i32| {
        if status == 0 {
            Ok(())
        } else {
            Err(format!("Couldn't set the volume (error {status})."))
        }
    };

    let system = kAudioObjectSystemObject as AudioObjectID;
    let mut list = property(
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
    );
    let mut size = 0;
    check(unsafe {
        AudioObjectGetPropertyDataSize(
            system,
            NonNull::from(&mut list),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    })?;
    let mut devices = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>() + 1];
    check(unsafe {
        let out = NonNull::new_unchecked(devices.as_mut_ptr()).cast();
        AudioObjectGetPropertyData(
            system,
            NonNull::from(&mut list),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            out,
        )
    })?;
    devices.truncate(size as usize / size_of::<AudioObjectID>());

    // A Bluetooth output's identifier looks like "00-11-22-AA-BB-CC:output".
    let wanted = format!("{address}:output");
    let output = devices.into_iter().find(|&device| {
        let mut uid = property(
            kAudioDevicePropertyDeviceUID,
            kAudioObjectPropertyScopeGlobal,
        );
        let mut text: *mut NSString = std::ptr::null_mut();
        let mut size = size_of::<*mut NSString>() as u32;
        let status = unsafe {
            let out = NonNull::from(&mut text).cast();
            AudioObjectGetPropertyData(
                device,
                NonNull::from(&mut uid),
                0,
                std::ptr::null(),
                NonNull::from(&mut size),
                out,
            )
        };
        // Core Audio hands over ownership of the string.
        status == 0
            && unsafe { Retained::from_raw(text) }
                .is_some_and(|uid| uid.to_string().eq_ignore_ascii_case(&wanted))
    });
    let output =
        output.ok_or("To change the volume, connect the speaker as an audio output first.")?;
    let mut main = property(MAIN_VOLUME, kAudioObjectPropertyScopeOutput);
    let mut volume = volume;
    check(unsafe {
        let value = NonNull::from(&mut volume).cast();
        AudioObjectSetPropertyData(
            output,
            NonNull::from(&mut main),
            0,
            std::ptr::null(),
            size_of::<f32>() as u32,
            value,
        )
    })
}

/// macOS has no public way to follow every player, so this asks the two that can be scripted.
#[derive(Default)]
pub struct Media {
    player: Option<&'static str>,
}

fn script(source: &str) -> Option<String> {
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", source])
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim_end().to_owned())
}

impl Media {
    pub fn now_playing(&mut self) -> Option<Track> {
        let read = |player: &'static str| {
            // Checked on its own first, because talking to a closed player would open it.
            if script(&format!("application \"{player}\" is running"))? != "true" {
                return None;
            }
            let details = script(&format!(
                "tell application \"{player}\" to return (player state as text) & linefeed & \
                 (name of current track) & linefeed & (artist of current track)"
            ))?;
            let mut lines = details.lines();
            let state = lines.next()?;
            let track = Track {
                title: lines.next()?.to_owned(),
                artist: lines.next().unwrap_or_default().to_owned(),
                playing: state == "playing",
            };
            (state != "stopped").then_some((player, track))
        };
        let (player, track) = ["Spotify", "Music"]
            .into_iter()
            .filter_map(read)
            .max_by_key(|(player, track)| (track.playing, self.player == Some(*player)))?;
        self.player = Some(player);
        Some(track)
    }

    pub fn control(&mut self, action: Action) {
        let command = match action {
            Action::Previous => "previous track",
            Action::PlayPause => "playpause",
            Action::Next => "next track",
        };
        if let Some(player) = self.player {
            script(&format!("tell application \"{player}\" to {command}"));
        }
    }
}
