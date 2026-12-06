# OpenGalvo

Free desktop software for galvo laser markers, with no vendor software.

**Status: the app is usable and verified in simulation; hardware
verification is pending.** It is a Tauri desktop app (Rust core + Svelte UI).
The Python prototype in [`prototype/`](prototype/) was used to bring the
hardware up and is the reference for the protocol.

## Supported hardware

| Controller | Laser | State |
|---|---|---|
| BSL / SeaThinking **DBK2JP family** (DBK21B-J1-V2), USB `04B4:1004` | 5 W end-pumped DPSS (GYEP-1064-005-M) on a TBK GY-016-A1 carrier, as in the **TBK 958M** | verified on one machine |
| same | standard fiber source (type 0x11, P0..P7 power) | included, untested |

Other controllers and laser profiles are welcome. The driver and laser-profile
layers are separate from the UI so new hardware can be added on its own.

## Features

- Load PNG/JPG (traced to outlines), SVG (true vectors), and typed text.
- Place, scale and rotate artwork on a to-scale view of the laser field.
- Power, speed, passes, hatch pitch/angle, outline pass; saved material presets.
- Live red-pointer framing: slide the part under the trace, then fire.
- Dry run, explicit fire confirmation, Stop, and a watchdog that shuts the laser
  down if the app dies.
- Built-in power x speed test grid for dialling in new materials.
- Machine settings and a calibration wizard.

Design: [`docs/superpowers/specs/2026-12-06-opengalvo-design.md`](docs/superpowers/specs/2026-12-06-opengalvo-design.md)

## Windows USB driver

The board must be bound to **WinUSB** with [Zadig](https://zadig.akeo.ie/):
Options > List All Devices, pick the `SEA-LASER` (`04B4:1004`) device, select
WinUSB, Replace Driver. (This replaces the vendor driver; vendor software that
needs it will stop seeing the board until you switch back.)

## Install

Download the installer from the releases page, or build it yourself (below).
`npm run tauri build` produces, under `target/release/bundle/`:

- `nsis/OpenGalvo_0.1.0_x64-setup.exe`
- `msi/OpenGalvo_0.1.0_x64_en-US.msi`

The installer places `opengalvo-watchdog.exe` next to `OpenGalvo`; the app
starts it automatically. Then do the Zadig step above.

## First run

1. Close any vendor software, plug in the board, start OpenGalvo and **Connect**.
2. Run the **calibration** wizard so the field size and offsets match your lens.
3. Put black-marker cardboard on the bed and mark a **test grid** (power x
   speed) to find good settings for your material; save them as a **preset**.

## Everyday workflow

Load artwork, place it on the field, **Frame** (the red pointer traces the
outline), slide the part under the red trace, then **Fire** and confirm. Use
**Dry run** to check the path first. **Stop** halts the job at any time.

## Building from source

Prerequisites: Rust (stable, MSVC toolchain on Windows), Node 24 and npm.
Put `%USERPROFILE%\.cargo\bin` on your `PATH` (rustup does this by default;
open a new terminal after installing) so `cargo` and `rustc` are found.

The app crate bundles the watchdog, so build it once before any plain `cargo`
command (`npm run tauri dev`/`build` do this automatically). Without it,
`cargo build`/`cargo test` stop with "Missing
src-tauri/binaries/opengalvo-watchdog-<triple>.exe".

```
npm install
npm run build:watchdog # once, before cargo build/test
npm run tauri dev      # run the app (builds the watchdog first)
npm run tauri build    # installers under target/release/bundle/
npm test               # UI tests
cargo test --workspace # Rust tests
```

`npm run build:watchdog` builds the watchdog and copies it to
`src-tauri/binaries/opengalvo-watchdog-<target-triple>` for the bundler.

## Project layout

- `crates/dbk2jp`: USB driver and smoke-test CLI
- `crates/engrave-core`: artwork to laser vectors, jobs, presets
- `crates/watchdog`: separate process that shuts the laser down if the app dies
- `src-tauri`: the Tauri app (commands, supervision)
- `src`: Svelte UI
- `prototype`: Python bring-up prototype

## Hardware smoke test

The Rust driver can be proven on the real machine with a small
CLI. The step-by-step checklist (goggles, order of tests, what to record) is in
[`docs/hardware-smoke-test.md`](docs/hardware-smoke-test.md).

```
cargo build -p dbk2jp --release --bin opengalvo-smoke
cargo run -p dbk2jp --release --bin opengalvo-smoke -- status
```

## Safety

These are Class 4 lasers. The DPSS source above emits invisible 1064 nm light
and its 808 nm pump is also hazardous: keep the enclosure closed and wear
goggles rated for **both** wavelengths. Never run a job without a fire
confirmation, and never leave the machine unattended while marking.

**TBK 958M owners:** check the cooling fans. Gummed or dead fans let the pump
diode overheat, which can kill it. Fix them before long jobs.

## Credits

The USB protocol and driver are based on
[CtrlBSL](https://github.com/gamerpaddy/CtrlBSL) (WTFPL), with changes for this
machine: an "echo" unlock for boards whose ATSHA204 key differs, WinUSB on
Windows, duration-based stream pacing, the red pointer on OUT0, and the DPSS
pump arm/mark/disarm sequence.

## License

MIT, see [LICENSE](LICENSE). The vendored CtrlBSL code keeps its own WTFPL
licence.
