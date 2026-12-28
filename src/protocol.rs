//! Select 4 Go wire format, worked out against a real speaker (firmware 3.4.0). See PROTOCOL.md.

pub const BANDS: [&str; 9] = ["80", "150", "300", "600", "1.2k", "2.5k", "5k", "9k", "13k"];
/// Sound modes in the phone app's order, each with the id the speaker uses for it.
pub const MODES: [(u8, &str); 5] = [
    (0, "Signature"),
    (3, "Bass Boost"),
    (2, "Treble Boost"),
    (1, "Balanced"),
    (CUSTOM, "Custom"),
];
pub const CUSTOM: u8 = 0xfe;
pub const MAX_GAIN: f32 = 6.0;
pub const AUTO_OFF_MINUTES: [u8; 4] = [5, 10, 20, 60];
pub const MAX_VOLUME: u8 = 31;
pub const MAX_BATTERY: u8 = 5;

const FLAT: u8 = 120; // gains travel as 120 + dB * 10
const BANDS_AT: usize = 34;

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub volume: u8,
    pub battery: u8,
    pub charging: bool,
    pub prompts: bool,
    /// Index into `AUTO_OFF_MINUTES`, or `None` when auto power off is disabled.
    pub auto_off: Option<u8>,
    pub firmware: String,
    pub serial: String,
    pub mode: u8,
    /// Custom gain in dB per band. The speaker keeps these while another mode is active.
    pub gains: [f32; 9],
    /// The two bytes after each gain. Their meaning is unknown, so they are sent back untouched.
    band_tails: [[u8; 2]; 9],
}

impl State {
    fn parse(b: &[u8]) -> Option<Self> {
        let bands = b.get(BANDS_AT..BANDS_AT + 27)?;
        Some(Self {
            volume: b[0],
            battery: b[1],
            charging: b[2] == 1,
            prompts: b[4] == 1,
            auto_off: (b[5] == 1).then_some(b[6]),
            firmware: String::from_utf8_lossy(&b[7..12]).into(),
            serial: String::from_utf8_lossy(&b[12..28]).into(),
            mode: b[33],
            gains: std::array::from_fn(|i| (f32::from(bands[i * 3]) - f32::from(FLAT)) / 10.0),
            band_tails: std::array::from_fn(|i| [bands[i * 3 + 1], bands[i * 3 + 2]]),
        })
    }

    pub fn set_gains(&self) -> Vec<u8> {
        let mut p = vec![CUSTOM, 0x01, 0xff]; // big-endian bitmask of the bands that follow
        for (gain, tail) in self.gains.iter().zip(self.band_tails) {
            p.push((f32::from(FLAT) + gain.clamp(-MAX_GAIN, MAX_GAIN) * 10.0).round() as u8);
            p.extend(tail);
        }
        frame([0x02, 0x88], &p)
    }
}

pub fn request_state() -> Vec<u8> {
    frame([0x01, 0x01], &[])
}

pub fn set_mode(mode: u8) -> Vec<u8> {
    frame([0x02, 0x8b], &[mode])
}

pub fn set_prompts(on: bool) -> Vec<u8> {
    frame([0x01, 0x90], &[on.into()])
}

pub fn set_auto_off(index: Option<u8>) -> Vec<u8> {
    frame([0x01, 0x86], &[index.is_some().into(), index.unwrap_or(0)])
}

fn frame(command: [u8; 2], payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0x08, 0xee, 0, 0, 0, command[0], command[1]];
    f.extend((payload.len() as u16 + 10).to_le_bytes());
    f.extend(payload);
    f.push(checksum(&f));
    f
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, b| sum.wrapping_add(*b))
}

/// Takes every complete frame out of `buf` and returns the newest state among them.
pub fn take_state(buf: &mut Vec<u8>) -> Option<State> {
    let mut state = None;
    loop {
        // Drop bytes until a frame header, so a corrupt frame can't stall the stream.
        let start = buf.windows(2).position(|w| w == [0x09, 0xff]);
        buf.drain(..start.unwrap_or(buf.len().saturating_sub(1)));
        if buf.len() < 9 {
            return state;
        }
        let len = usize::from(u16::from_le_bytes([buf[7], buf[8]]));
        if !(10..=1024).contains(&len) {
            buf.drain(..2);
            continue;
        }
        if buf.len() < len {
            return state;
        }
        if checksum(&buf[..len - 1]) != buf[len - 1] {
            buf.drain(..2);
            continue;
        }
        let f: Vec<u8> = buf.drain(..len).collect();
        if f[4] == 1 && f[5..7] == [0x01, 0x01] {
            state = State::parse(&f[9..len - 1]).or(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from a real speaker, with the serial number replaced.
    fn reply() -> Vec<u8> {
        let mut f = vec![0x09, 0xff, 0, 0, 1, 1, 1, 0x4a, 0, 0x15, 5, 0, 1, 1, 1, 2];
        f.extend(b"3.4.0ABCDEFGH12345678");
        f.extend([1, 0x33, 0, 0, 0, 3]);
        f.extend([0x78, 7, 0x14].repeat(7));
        f.extend([0x78, 6, 0x14, 0x78, 1, 0x14, 0xff, 0xff, 0xff]);
        f.push(checksum(&f));
        f
    }

    #[test]
    fn parses_state() {
        let s = take_state(&mut reply()).unwrap();
        assert_eq!(
            (s.volume, s.battery, s.charging, s.prompts),
            (21, 5, false, true)
        );
        assert_eq!((s.auto_off, s.mode, s.gains), (Some(2), 3, [0.0; 9]));
        assert_eq!(
            (s.firmware.as_str(), s.serial.as_str()),
            ("3.4.0", "ABCDEFGH12345678")
        );
    }

    #[test]
    fn survives_split_noisy_and_corrupt_input() {
        let mut bad = reply();
        bad[20] ^= 1;
        let stream = [&[0x09, 0x00][..], &bad, &reply()].concat();
        let mut buf = Vec::new();
        let found = stream.iter().filter_map(|b| {
            buf.push(*b);
            take_state(&mut buf)
        });
        assert_eq!(found.count(), 1);
    }

    #[test]
    fn rejects_short_state() {
        assert_eq!(State::parse(&[0; 40]), None);
    }

    #[test]
    fn builds_frames() {
        assert_eq!(request_state(), [8, 0xee, 0, 0, 0, 1, 1, 0x0a, 0, 2]);
        assert_eq!(set_auto_off(None)[9..11], [0, 0]);
        let mut s = take_state(&mut reply()).unwrap();
        s.gains[0] = 1.0;
        s.gains[8] = -9.0; // clamped to -6 dB
        let f = s.set_gains();
        assert_eq!(f[9..15], [0xfe, 1, 0xff, 0x82, 7, 0x14]);
        assert_eq!(f[36..39], [60, 1, 0x14]);
    }
}
