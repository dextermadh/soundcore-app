//! What this computer is playing, and the previous, play and next buttons for it.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    time::Duration,
};

use crate::speaker::{Event, Media};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Previous,
    PlayPause,
    Next,
}

/// Follows the current player until the UI goes away.
pub fn run(actions: Receiver<Action>, events: Sender<Event>, repaint: impl Fn()) {
    let mut media = Media::default();
    let mut shown = None;
    loop {
        let track = media.now_playing();
        if track != shown {
            shown.clone_from(&track);
            if events.send(Event::Playing(track)).is_err() {
                return;
            }
            repaint();
        }
        match actions.recv_timeout(Duration::from_secs(1)) {
            Ok(action) => {
                media.control(action);
                // Players take a moment to report the change.
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
