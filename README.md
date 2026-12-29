# Soundcore Desktop

Control your soundcore Select 4 Go speaker from your computer, without the phone app.

![Soundcore Desktop with the custom equalizer open](assets/screenshot.png)

This is an unofficial project. It isn't made or supported by Anker or soundcore.

## What you can do

- Switch between Signature, Bass Boost, Treble Boost and Balanced
- Shape your own sound with a 9-band equalizer, up to 6 dB either way per band
- Change the volume
- Play, pause and skip whatever is playing on this computer
- Check the battery level
- Set auto power off to 5, 10, 20 or 60 minutes, or never
- Turn voice prompts on or off
- See the firmware version and serial number

The app doesn't use the internet or need an account. Your sound settings are kept on the speaker itself.

### What works where

| System | Status |
|---|---|
| Linux | Tested with a real speaker (firmware 3.4.0) |
| Windows 10 and 11 | Not yet tested with a real speaker |
| macOS 11 or later | Not yet tested with a real speaker |

The Select 4 Go is the only supported speaker for now. Soundcore also sells a newer hardware version of it, which hasn't been tested.

## Install

Download the file for your system from the [latest release](../../releases/latest):

| System | File |
|---|---|
| Fedora, openSUSE | `.rpm` |
| Ubuntu, Debian | `.deb` |
| Windows | `-setup.exe` |
| macOS (Intel and Apple silicon) | `.dmg` |

The Linux and Windows files are for 64-bit Intel and AMD computers.

### Fedora and openSUSE

```sh
sudo dnf install ./soundcore-desktop-*.rpm      # Fedora
sudo zypper install ./soundcore-desktop-*.rpm   # openSUSE
```

The package isn't signed, so openSUSE asks you to confirm.

### Ubuntu 22.04 or later, Debian 12 or later

```sh
sudo apt install ./soundcore-desktop_*.deb
```

### Windows

1. Run `soundcore-desktop-<version>-setup.exe`. It installs for your user only and doesn't need administrator rights.
2. The installer isn't signed, so Windows may show a warning. Choose **More info**, then **Run anyway**.

### macOS

1. Open the `.dmg` and drag **Soundcore Desktop** to **Applications**.
2. Open the app. It isn't notarized by Apple, so macOS blocks it the first time.
3. Go to **System Settings > Privacy & Security**, scroll down and choose **Open Anyway**.
4. Allow Bluetooth when macOS asks.

## Connect your speaker

1. Turn on the speaker.
2. Pair it in your computer's Bluetooth settings, if you haven't already. It's called **soundcore Select 4 Go**.
3. Close the Soundcore app on your phone. The speaker only answers one app at a time.
4. Open **Soundcore Desktop**. It connects by itself. If it can't, it says why and shows a **Connect** button.

To change the volume, the speaker also has to be connected as a sound output on your computer. The other controls work without that.

## Use the app

### Sound modes

Click a tile to switch modes. The change happens straight away. The curves drawn for the four built-in modes only illustrate how they sound; they aren't exact measurements.

### Custom equalizer

1. Click **Custom**.
2. Drag a handle on the grille up to boost that range, or down to reduce it. The change applies when you let go.
3. Click **Reset to flat** to set every band back to 0.

| Bands | What you hear there |
|---|---|
| 80, 150 Hz | Bass |
| 300, 600 Hz | Warmth and body |
| 1.2k, 2.5k Hz | Voices |
| 5k, 9k, 13k Hz | Detail and sparkle |

Your custom sound is kept while you use another mode, so you can switch back to it at any time.

### Playback

**Playing** shows the current song, with buttons for previous, play or pause, and next. They control the media player on this computer, such as Spotify or a browser. Music playing from a phone isn't shown.

If several players are open, the app follows the one that is playing. On Windows, it follows the player Windows shows in its own media controls. On a Mac, it works with Spotify and Music only, and macOS asks for permission the first time.

### Keyboard

Press Tab to move between controls. Use the arrow keys to change a slider, and Space or Enter to press a button.

### Auto power off and voice prompts

**Auto power off** turns the speaker off after that long without sound or a connection. **Voice prompts** are the speaker's own spoken messages.

## If something goes wrong

| What you see | What to do |
|---|---|
| "No Select 4 Go is paired" | Pair the speaker in your computer's Bluetooth settings, then click **Connect** |
| "Couldn't reach the speaker" or "Connecting timed out" | Turn the speaker on and move it closer |
| "The speaker isn't answering" | Close the Soundcore app on your phone, or turn off the phone's Bluetooth |
| "Bluetooth is turned off" | Turn on Bluetooth. On a Mac, also check **Privacy & Security > Bluetooth** |
| "To change the volume, connect the speaker as an audio output first" | Connect the speaker in your Bluetooth or sound settings |
| "Still reading the speaker's details" (macOS) | Wait a few seconds, then click **Connect** |
| "Nothing is playing on this computer" | Start a song in your media player first. On a Mac, also check **Privacy & Security > Automation** |
| A setting jumps back | The app shows what the speaker reports every 2 seconds. Try the change again |

For anything else, open an issue. Include your system, the message you see and the firmware version from the bottom of the window. Leave out the serial number.

## Not included

- Firmware updates. Use the phone app, because a failed update could break the speaker.
- Turning the speaker off, and pairing two speakers for stereo. Use the buttons on the speaker.
- Choosing between two Select 4 Go speakers. The app uses the first one it finds.

## Uninstall

- **Fedora:** `sudo dnf remove soundcore-desktop`
- **openSUSE:** `sudo zypper remove soundcore-desktop`
- **Ubuntu and Debian:** `sudo apt remove soundcore-desktop`
- **Windows:** **Settings > Apps > Installed apps > Soundcore Desktop > Uninstall**
- **macOS:** drag **Soundcore Desktop** from **Applications** to the Trash

## Build from source

Install [Rust](https://rustup.rs). On Linux you also need a C compiler, `pkg-config` and the D-Bus headers:

```sh
sudo dnf install gcc pkgconf-pkg-config dbus-devel       # Fedora
sudo apt install gcc pkg-config libdbus-1-dev            # Ubuntu, Debian
```

Then, in the project folder:

```sh
cargo run --release
```

### Test

```sh
cargo test                # no speaker needed
cargo test -- --ignored   # Linux, with your speaker on and connected; restores its settings afterwards
```

### Build the packages

| Command | Builds | Needs |
|---|---|---|
| `packaging/build.sh` | `.rpm`, `.deb` and the Windows installer | podman or docker |
| `packaging/macos.sh` | `.dmg` | a Mac with Rust |

The files end up in `dist/`. GitHub also builds all of them on every push.

### Publish a release

1. Change `version` in `Cargo.toml`, run `cargo build` so that `Cargo.lock` follows, then commit and push both.
2. Push a tag with the same version, for example `git tag v0.3.0 && git push origin v0.3.0`.

GitHub then builds the packages and publishes them on the releases page.

## How it works

The app talks to the speaker over Bluetooth, using the same kind of messages as the phone app. [PROTOCOL.md](PROTOCOL.md) describes them.

| File | What it does |
|---|---|
| `src/protocol.rs` | Builds and reads the speaker's messages |
| `src/speaker.rs` | Keeps the connection open and checks the speaker's state |
| `src/media.rs` | Follows and controls the media player |
| `src/platform/` | Bluetooth, volume and media players for Linux, Windows and macOS |
| `src/main.rs`, `src/widgets.rs` | The window and its controls |

## Credits

- [OpenSCQ30](https://github.com/Oppzippy/OpenSCQ30) first documented the message format that soundcore devices share.
- The typeface is [Barlow](https://github.com/jpt/barlow), under the [SIL Open Font License](assets/Barlow-OFL.txt).
- The interface is built with [egui](https://github.com/emilk/egui).
