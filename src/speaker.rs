//! Bluetooth side: finds the paired speaker, keeps its control channel open and polls its state.

use std::{sync::mpsc::Sender, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::mpsc::UnboundedReceiver,
    time::{interval, timeout},
};

use crate::{
    media::Track,
    protocol::{self, State},
};
use platform::connect;
pub use platform::{Address, Media};

/// What differs per system: `connect` to the paired speaker's control channel, and `set_volume` (0 to 1),
/// and `Media`, which reads and controls whatever is playing.
#[cfg_attr(target_os = "linux", path = "platform/linux.rs")]
#[cfg_attr(windows, path = "platform/windows.rs")]
#[cfg_attr(target_os = "macos", path = "platform/macos.rs")]
mod platform;

/// Soundcore's control service; the last four digits are the model.
const SELECT_4_GO: u128 = 0x0cf12d31_fac3_4553_bd80_d6832e7b31b1;
const SILENT: &str =
    "The speaker isn't answering. Close the Soundcore app on your phone, then try again.";

pub enum Request {
    Connect,
    Send(Vec<u8>),
}

pub enum Event {
    Connecting,
    Connected(Address),
    State(State),
    Failed(String),
    Playing(Option<Track>),
}

/// Runs until the UI goes away.
pub async fn run(
    mut requests: UnboundedReceiver<Request>,
    events: Sender<Event>,
    repaint: impl Fn(),
) {
    let emit = |e| {
        let _ = events.send(e);
        repaint();
    };
    while let Some(request) = requests.recv().await {
        if !matches!(request, Request::Connect) {
            continue; // a control was used just as the link dropped
        }
        emit(Event::Connecting);
        match serve(&mut requests, &emit).await {
            Ok(()) => return,
            Err(message) => emit(Event::Failed(message)),
        }
    }
}

async fn serve(
    requests: &mut UnboundedReceiver<Request>,
    emit: &impl Fn(Event),
) -> Result<(), String> {
    let (address, mut stream, _profile) = timeout(Duration::from_secs(20), connect())
        .await
        .map_err(|_| "Connecting timed out. Is the speaker on and nearby?")??;
    emit(Event::Connected(address));

    let mut poll = interval(Duration::from_secs(2));
    let mut unanswered = 0;
    let mut chunk = [0; 512];
    let mut buf = Vec::new();
    loop {
        tokio::select! {
            request = requests.recv() => match request {
                None => return Ok(()),
                Some(Request::Connect) => {}
                Some(Request::Send(frame)) => {
                    stream.write_all(&frame).await.map_err(lost)?;
                    poll.reset_immediately(); // read back what the speaker actually applied
                }
            },
            read = stream.read(&mut chunk) => match read.map_err(lost)? {
                0 => return Err("The speaker disconnected.".into()),
                n => {
                    buf.extend(&chunk[..n]);
                    if let Some(state) = protocol::take_state(&mut buf) {
                        unanswered = 0;
                        emit(Event::State(state));
                    }
                }
            },
            _ = poll.tick() => {
                if unanswered >= 3 {
                    return Err(SILENT.into());
                }
                unanswered += 1;
                stream.write_all(&protocol::request_state()).await.map_err(lost)?;
            }
        }
    }
}

fn lost(e: std::io::Error) -> String {
    format!("Lost the connection to the speaker: {e}")
}

/// Sets the speaker's volume through the system's own Bluetooth audio, since the speaker rejects it
/// on the control channel.
pub fn set_volume(address: &Address, volume: u8) -> Result<(), String> {
    platform::set_volume(address, f32::from(volume) / f32::from(protocol::MAX_VOLUME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncRead, AsyncWrite};

    /// Needs the real speaker: `cargo test -- --ignored`. Leaves its settings as it found them.
    #[tokio::test]
    #[ignore]
    async fn real_speaker_round_trip() {
        let (address, mut stream, _profile) = connect().await.unwrap();
        async fn sync(
            stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
            frames: &[Vec<u8>],
        ) -> State {
            for f in frames {
                stream.write_all(f).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
            stream.write_all(&protocol::request_state()).await.unwrap();
            // Read until it goes quiet: an update sent before our change may still be queued.
            let (mut buf, mut chunk, mut state) = (Vec::new(), [0; 512], None);
            while let Ok(n) = timeout(Duration::from_millis(400), stream.read(&mut chunk)).await {
                let n = n.unwrap();
                assert!(n > 0, "the speaker disconnected");
                buf.extend(&chunk[..n]);
                state = protocol::take_state(&mut buf).or(state);
            }
            state.expect(SILENT)
        }
        let before = sync(&mut stream, &[]).await;
        let mut wanted = before.clone();
        wanted.prompts = !before.prompts;
        wanted.auto_off = if before.auto_off == Some(1) {
            Some(0)
        } else {
            Some(1)
        };
        wanted.mode = if before.mode == protocol::CUSTOM {
            1
        } else {
            protocol::CUSTOM
        };
        wanted.gains[4] = if before.gains[4] == 1.5 { -1.5 } else { 1.5 };
        let apply = |s: &State| {
            [
                s.set_gains(),
                protocol::set_mode(s.mode),
                protocol::set_prompts(s.prompts),
                protocol::set_auto_off(s.auto_off),
            ]
        };
        let changed = sync(&mut stream, &apply(&wanted)).await;
        let restored = sync(&mut stream, &apply(&before)).await;
        assert_eq!(restored, before);
        assert_eq!(changed, wanted);

        let step = if before.volume > 0 {
            before.volume - 1
        } else {
            1
        };
        set_volume(&address, step).unwrap();
        let moved = sync(&mut stream, &[]).await.volume;
        set_volume(&address, before.volume).unwrap();
        assert_eq!(sync(&mut stream, &[]).await.volume, before.volume);
        assert_eq!(moved, step);
    }
}
