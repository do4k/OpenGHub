# Open G Hub

A native GUI for controlling Logitech devices — the Logitech G HUB
equivalent, built for Linux first. Implemented in Rust, with a native
GPU-rendered UI built on [Rune](https://github.com/anomalyco/rune).

On Linux, Open G Hub talks to hardware directly over the `hidraw` interface,
the ALSA control API (headset volume and mic gain), and V4L2 for webcams —
no `libhidapi`, no `libasound`, no `libv4l`, no cgo — so installation needs
nothing beyond the published binary (plus a Vulkan driver to render).

## Status

- **Litra Glow / Litra Beam** key lights — power, brightness, color
  temperature, and one-tap presets. State is write-only over USB, so it is
  remembered in `~/.config/openghub/state.json` and re-seeded on launch.
- **G Pro Wireless, PRO X Superlight, and PRO X Superlight 2** mice
  (direct or via a Lightspeed receiver) — DPI stages and report (polling)
  rate, logo color (Static/Cycle/Breathing effects on units that expose
  them), and battery. Newer mice report DPI and report rate through
  different HID++ features than the G Pro Wireless does (up to 8000 Hz);
  Open G Hub uses whichever the connected mouse implements.
  **Caveat:** Superlight support is decoded from third-party protocol
  references and the G Pro Wireless's own hardware, not yet verified
  against physical Superlight units; the Cycle/Breathing effect writes are
  likewise unverified against powered hardware.
- **PRO X Wireless Gaming Headset** — output volume and microphone gain
  (controlled through the headset's USB Audio hardware mixer, hidden on units
  that don't expose those controls), battery, sidetone, a full per-band
  equalizer (band count/frequencies/dB range read from the device), and a
  hardware mic noise-reduction toggle on units whose firmware supports it.
- **Firmware readout** — mouse and headset firmware entities (layer, name,
  version, build) are read over HID++ `0x0003` and shown under Device Info /
  Device Settings. Read-only: Open G Hub never flashes firmware.
  `openghub-cli firmware` prints the same data from a shell.
- **C920 / C920 HD Pro / C922 Pro Stream / C930e** webcams — zoom, pan/tilt,
  autofocus and manual focus, auto and manual exposure, image tuning, and a
  **live preview** streamed straight off the capture node at ~15 fps.

The UI is styled after Logitech's own G HUB: the **Dashboard** shows every
connected device as a card (SVG render, name, battery); clicking one opens
that device's page with a left icon rail grouping settings into sections
(Sensitivity, Assignments, Lightsync, Acoustics, EQ, Camera/Image, …). Only
the sections a device supports appear. Button remapping (`REPROG_CONTROLS`)
stays a stub on the receiver-connected G Pro Wireless — that firmware
exposes no `0x1b04` feature, and the uinput emission layer isn't wired up.

## Current UI

The mouse Sensitivity screen as it currently ships — G HUB-style DPI
track, report-rate radios, and restore defaults:

![Open G Hub mouse Sensitivity screen](img/Screenshot.png)

## Capability matrix

What G HUB does vs what Open G Hub does today. 🔜 = tracked in a GitHub
issue; ⚠️ = hardware-blocked on the current device; ❌ = not started or
intentionally out of scope.

| Feature | G HUB | Open G Hub | Notes |
| --- | --- | --- | --- |
| DPI stages + report rate | ✅ | ✅ | Track, radios, restore; up to 8000 Hz on newer units |
| Angle snapping / surface tuning | ✅ | ❌ | Not exposed by the G Pro Wireless (probed live) |
| Shift DPI / DPI cycle | ✅ | 🔜 | Needs button remap — see below (#10) |
| Battery + system tray | ✅ | ✅ | Live tooltip, Show/Quit (#23) |
| **Assignments** | | | |
| Button remapping | ✅ | 🚧 | Interactive Assignments UI (categories, mouse canvas, G-Shift, macro editor) with stored bindings; hardware write blocked on this unit (no `0x1b04`), engine 🔜 #15 |
| Key / command remapping | ✅ | ❌ | Same hardware block |
| G-Shift layering | ✅ | ❌ | Needs remap first |
| App actions (Discord/OBS SDK) | ✅ | ❌ | Not started; needs a daemon WebSocket and licensing surface |
| Macros (record/repeat/sequence) | ✅ | 🔜 | #15 |
| Per-app auto profiles | ✅ | 🔜 | #14 (design note #31) |
| On-board profile writes | ✅ | 🔜 | #16 |
| **Lighting** | | | |
| Static / Cycle / Breathe + live preview | ✅ | ✅ | Animated glide on the mouse art |
| Per-zone / per-key RGB | ✅ | 🔜 | #13 (zones); keyboards #30 |
| Screen sampler / audio visualizer | ✅ | 🔜 | #29 |
| Multi-device sync | ✅ | 🔜 | #28 |
| **Headset** | | | |
| Sidetone, EQ, EQ presets | ✅ | ✅ | 10-band, derived Custom state (#9) |
| Mic noise reduction | ✅ | ✅ | Hides on firmware without `0x8310` NR |
| Volume / mic gain | ✅ | ✅ | USB Audio hardware mixer controls; hidden when the unit doesn't expose them |
| DTS surround / Blue VO!CE | ✅ | ❌ | Licensed DSP — out of scope |
| **Camera / lights** | | | |
| Webcam preview + V4L2 controls | n/a | ✅ | ~15 fps MJPEG/YUYV; resolution/framerate selector 🔜 #12 |
| Litra power/brightness/temp + presets | ✅ | ✅ | One-tap presets; tray toggle on camera page |
| **Platform** | | | |
| Keyboard / wheel drivers | ✅ | 🔜 | #30 |
| CLI for scripting | n/a | 🔜 | #24 (Poc probes exist today) |
| Firmware version readout | ✅ | ✅ | Read-only HID++ `0x0003`; no update flow (#18) |
| Agent/system tray daemon | ✅ | 🔜 | #31 (design doc first) |
| Accounts, cloud, forced updates | ✅ | ❌ | Local-first by design |

## Quick start

```bash
git clone <this-repo>
cd OpenGHub
./install.sh
```

`install.sh` builds the release binary, installs it to
`~/.local/bin/openghub` with a desktop launcher entry, and drops a udev rule
granting access to supported `hidraw` nodes. Then **unplug and replug your
device** so the rule applies.

### Building from source

Prerequisites: Rust **1.99.1** (pinned in `rust-toolchain.toml`), a Vulkan
driver (any ICD, including software `lavapipe`), and `libxkbcommon`
(Rune links `-lxkbcommon`):

```sh
sudo apt install libxkbcommon-dev libvulkan-dev           # Debian/Ubuntu
sudo dnf install libxkbcommon-devel vulkan-loader-devel   # Fedora/Nobara/RHEL
cargo build                          # build the workspace
cargo run -p openghub-app            # launch the UI
cargo run -p openghub-poc -- --help  # console hardware probe
```

If you can't install the `-dev` packages, point the linker at the runtime
libraries instead (the paths differ on Fedora: `/usr/lib64`):

```sh
mkdir -p ~/.local/lib
ln -s /usr/lib64/libxkbcommon.so.0 ~/.local/lib/libxkbcommon.so          # Fedora
ln -s /usr/lib64/libvulkan.so.1 ~/.local/lib/libvulkan.so                # Fedora
# Debian/Ubuntu use /usr/lib/x86_64-linux-gnu/ instead.
export LIBRARY_PATH="$HOME/.local/lib"
```

`make publish` does this symlink setup for both layouts automatically.

### Prebuilt packages

Every push builds packages for all three platforms in CI (see
`.github/workflows/build.yml`), and tagging `vX.Y.Z` attaches them to a
GitHub Release: a Debian `.deb`, a Fedora/RHEL `.rpm`, a Linux tarball, a
zipped Windows `.exe`, and a zipped unsigned macOS `.app`.

Build the Linux packages yourself with [nfpm](https://nfpm.goreleaser.com/install/):

```sh
make rpm                 # dist/openghub-<version>-1.x86_64.rpm
sudo dnf install ./dist/openghub-*.rpm
make deb                 # dist/openghub_<version>_amd64.deb
```

Both targets run `make publish` first, so the package contains the release
binary. Pass `VERSION=1.2.3` to override the default `0.1.0`.

> **Platform support caveat.** Open G Hub is built and hardware-tested for
> Linux, where device support is complete. It also builds on Windows and
> macOS, but those builds ship a HID backend that finds no devices yet
> (`hidraw` is Linux-only); webcam control stays Linux-only regardless.

## Architecture

```
crates/openghub-core/         Hardware library: hidraw I/O, HID++ transport,
                               device drivers, V4L2 controls + capture
crates/openghub-core/src/hid/  Linux hidraw backend (sysfs discovery + /dev/hidrawN)
crates/openghub-core/src/hidpp/ HID++ 2.0 transport: feature calls, notifications,
                               battery/name helpers
crates/openghub-core/src/devices/ Drivers: Litra / GProMouse / Prox / V4l2Camera
                               + WebcamPreview streaming loop
crates/openghub-core/src/v4l2/ Raw V4L2 ioctls (controls + format/buffer/stream)
crates/openghub-core/src/config/ JSON-backed last-known-state store
crates/openghub-app/          Rune GUI: dashboard, device pages, section rail,
                               live webcam preview, hardware bridge
crates/openghub-poc/          Console probe for hardware iteration
packaging/                    nfpm .deb/.rpm config, shared postinstall, macOS plist
install/                      udev rules and .desktop launcher entry
.github/workflows/            CI: build + per-OS publishes (.deb, .exe, .app)
```

**Structure.** `openghub-core` is raw `libc`/`nix` syscalls only: each
supported product is a driver opening its own `hidraw` node (or a
`/dev/videoN` node, discovered via `/sys/class/video4linux`). The HID++
transport lives once in `hidpp/` (a `poll`-gated reader thread matching
request/response by software id, plus a notifications channel), and both the
mouse and headset drivers call into it. The Rune app bridges async HID++
calls to Rune's synchronous view loop through a background tokio runtime and
`AppHandle::update`.

## Credit

All product artwork is original, drawn for this project. "Logitech",
"G HUB", and product names are Logitech trademarks, used only to identify the
hardware being controlled.

The Litra USB protocol was reverse-engineered by
[kharyam/go-litra-driver](https://github.com/kharyam/go-litra-driver). HID++
2.0 byte layouts were verified against
[pwr-Solaar/Solaar](https://github.com/pwr-Solaar/Solaar) and
[AprilNEA/OpenLogi](https://github.com/AprilNEA/OpenLogi).

Open G Hub was previously implemented in Go, then in .NET/Avalonia; this Rust
codebase replaces both, and its V4L2/HID++ constants and quirks still follow
that verified lineage where noted in the code.

## License

MIT — see [LICENSE](LICENSE).
