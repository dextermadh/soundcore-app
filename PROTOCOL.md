# Select 4 Go control protocol

Worked out on one speaker (firmware 3.4.0) by writing values and reading the state back.
The frame format is shared with other Soundcore devices; [OpenSCQ30](https://github.com/Oppzippy/OpenSCQ30)
documented it first.

Transport: Bluetooth Classic RFCOMM, service `0cf12d31-fac3-4553-bd80-d6832e7b31b1` (the last four digits are the model).

    08 EE 00 00 00 | command (2) | total length (u16 LE) | payload | checksum (sum of all previous bytes)

Replies start `09 FF 00 00`, then a status byte: 1 = accepted, 0 = rejected.

| Command | Payload | Effect |
|---|---|---|
| `01 01` | none | Read the state (below) |
| `01 86` | enabled, index | Auto power off: 5, 10, 20, 60 minutes |
| `01 90` | 0/1 | Voice prompts |
| `02 8B` | mode | Sound mode: 0 Signature, 1 Balanced, 2 Treble Boost, 3 Bass Boost, `FE` Custom |
| `02 88` | `FE`, band mask (u16 BE), 3 bytes per set bit | Custom EQ bands: gain (120 + dB x 10), then two unknown bytes. Doesn't switch the mode; custom bands are kept while another mode is active |
| `02 84` | 0/1 | Unknown switch, state byte 28. No measurable effect in Bass Boost |

Volume (`01 81` on other speakers) is rejected; use AVRCP, e.g. BlueZ `MediaTransport1.Volume`.
`01 85` with no payload, which powers off the Motion+, is rejected and changes nothing. The phone app can power the speaker off, but its command isn't known yet.

The speaker sends `01 09` (volume) on its own when the volume changes.

State payload: 0 volume (0-31), 1 battery (0-5), 2 charging (assumed), 4 voice prompts,
5 auto-off enabled, 6 auto-off index, 7-11 firmware, 12-27 serial, 28 unknown switch, 33 sound mode,
34-60 nine EQ bands of 3 bytes.

Modes 1, 3 and Custom were confirmed by selecting them in Soundcore's phone app and reading the state back;
0 and 2 follow from the app's list and microphone measurements. The band frequencies match the phone app.
