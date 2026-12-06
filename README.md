# OpenGalvo

Free desktop software for galvo laser markers, with no vendor software.

**Status: in development.** The desktop app is being built (Tauri: Rust core +
Svelte UI). The Rust driver and smoke-test CLI are done; also available is the Python prototype in [`prototype/`](prototype/),
which was used to bring the hardware up and is the reference for everything the
app does.

## Supported hardware

| Controller | Laser | State |
|---|---|---|
| BSL / SeaThinking **DBK2JP family** (DBK21B-J1-V2), USB `04B4:1004` | 5 W end-pumped DPSS (GYEP-1064-005-M) on a TBK GY-016-A1 carrier, as in the **TBK 958M** | verified on one machine |
| same | standard fiber source (type 0x11, P0..P7 power) | included, untested |

Other controllers and laser profiles are welcome. The driver and laser-profile
layers are separate from the UI so new hardware can be added on its own.

## Planned features

- Load PNG/JPG (traced to outlines), SVG (true vectors), and typed text.
- Place, scale and rotate artwork on a to-scale view of the laser field.
- Power, speed, passes, hatch pitch/angle, outline pass; saved material presets.
- Live red-pointer framing: slide the part under the trace, then fire.
- Dry run, explicit fire confirmation, Stop, and a watchdog that shuts the laser
  down if the app dies.
- Built-in power x speed test grid for dialling in new materials.

Design: [`docs/superpowers/specs/2026-12-06-opengalvo-design.md`](docs/superpowers/specs/2026-12-06-opengalvo-design.md)

## Windows USB driver

The board must be bound to **WinUSB** with [Zadig](https://zadig.akeo.ie/):
Options > List All Devices, pick the `SEA-LASER` (`04B4:1004`) device, select
WinUSB, Replace Driver. (This replaces the vendor driver; vendor software that
needs it will stop seeing the board until you switch back.)

## Hardware smoke test

Before any UI work, the Rust driver is proven on the real machine with a small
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
