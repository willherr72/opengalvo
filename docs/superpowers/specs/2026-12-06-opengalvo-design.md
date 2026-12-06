# OpenGalvo: galvo laser desktop app, design

Date: 2026-12-06. Status: for approval.

## Intent

A desktop program for marking with a galvo laser driven by a BSL/SeaThinking
DBK2JP-family controller (the board in the TBK 958M), with no vendor software.
It replaces the command-line prototype (`tbk/tbk.py` + probe scripts) that was
used to bring the machine up.

Why: the owner wants to engrave their own artwork (first a logo on
white PET NFC cards, then markings on 3D-printed parts and other objects) with
free software they control, with adjustable power and speed. It is for the
owner first, but it lives in a public-quality GitHub repo and should be usable
by other people who own the same kind of machine.

## The workflow it is built around

1. Load artwork (any image, SVG, or typed text).
2. Place, size and rotate it on screen inside the machine's field.
3. Pick a material preset, or set power / speed / etc. by hand.
4. Turn on **Frame**: the red pointer traces the artwork on the bed, and keeps
   tracing while settings or placement change.
5. The user slides the part (card, 3D print, ...) under the trace until it sits
   where they want. The part moves to the artwork; there is no camera.
6. **Fire**, with an explicit confirmation. **Stop** is always available.

For a new material: run the built-in **test grid** (power x speed squares),
look at the result, save the winning settings as a preset.

## Goals

- Load PNG / JPG / BMP (traced to outlines, as the prototype does), SVG
  (kept as true vectors), and typed text in system fonts (converted to paths).
- Canvas showing the machine field to scale, with move / scale / rotate handles,
  numeric position and size, and snap-to-centre. Multiple items per job.
- Per-item marking settings: power %, speed mm/s, pulse frequency kHz, passes,
  fill on/off, hatch pitch, hatch angle, outline pass on/off.
  Frequency is governed by the laser profile (builder's call): in the TBK DPSS
  profile the marking PWM is the pump-driver enable and only 30 kHz / 50 % has
  been tested, so the profile fixes it at 30 kHz and the UI shows it read-only.
  Profiles declare an allowed range; the standard fiber profile allows 20-80 kHz.
  Opening up the DPSS range is a later, hardware-tested change.
- Material presets: named sets of those settings, saved and reusable.
- Live red-pointer framing (artwork bounding box, or full outline), which
  follows edits while it runs.
- Fire with confirmation, dry run (red pointer walks the real path), Stop.
  Time estimate before firing, progress while firing.
- Test-grid generator (powers x speeds, cell size, placement). The legend of
  which square is which is shown on screen and saved with the result (builder's
  call); only an orientation mark is engraved. Engraved labels are a later idea.
- Machine setup: connect / status, field calibration wizard (the orient square
  + arm-direction method from the prototype), red-pointer port, laser profile.
- Project files (artwork + placement + settings) that can be saved and reopened.
- Installable on Windows as a normal installer; buildable on Linux/macOS
  (driver supports libusb there).

## Non-goals (for the first version)

- Photo / greyscale engraving (dithering, raster scanning).
- Camera alignment, rotary axis, on-the-fly (conveyor) marking.
- The Z axis / autofocus motor (the machine has one; jog may come later).
- Controllers other than the DBK2JP family.
- Cutting, nesting, CAM features.

## Anti-goals (failure even if it "works")

- The laser can fire without an explicit, deliberate user action.
- A job, crash or quit leaves the laser pump armed (non-zero setpoint latched)
  or the marking PWM running.
- The machine-specific quirks are hidden in magic numbers nobody can find;
  they must live in a named, documented laser profile.
- Installing it requires a Python install, a build toolchain, or editing files
  by hand.

## Hardware facts the app must encode

All proven on the owner's machine (see `tbk/` prototype and its notes):

- Board: DBK21B-J1-V2 (DBK2JP family), USB 04B4:1004, bound to **WinUSB via
  Zadig** on Windows. The upstream Rust driver only talks to the vendor CYUSB3
  driver on Windows, so a libusb (rusb) transport must be enabled on Windows too.
- Unlock: the replayed digest fails on this board (different ATSHA204 key). The
  **echo unlock** works: request the MAC for token `0C5C8888`, read 32 bytes
  from replies 0x0108..0x010B, send `0C5D0000`+MAC, then MAC request and token
  again. Encrypt state 2 = unlocked. Try echo first, replay as fallback.
- `free_cache()` reads a constant 189 on this firmware: pace streams by the
  vectors' own durations, never by the free-cache count.
- Red guide beam is **output port OUT0**, not the 0x0211 red-light flag.
- Field: 208 mm, X/Y swapped (board +X = back, +Y = right). Stored per machine.
- Source is a **5 W end-pumped DPSS** (GYEP-1064-005-M) on TBK's GY-016-A1
  carrier, not a fiber laser. Firing recipe ("TBK DPSS" laser profile):
  - **Arm**: a short job under a non-PWM type code (0x11) with MO (P1 0x0100)
    that actually runs vectors (0.2 s parked), with power byte 0x00 and then
    the wanted byte. The carrier latches P0..P7 as the pump-current setpoint
    (0x00 off, 0xCC = 5.6 A supply, 0xFF = 6.6 A, idle 2.6 A). A header with no
    vectors does not latch.
  - **Mark**: the job under type code 0x33 (UV), P1 0x0100, P2 8000, plus
    `0212 0 0 FFFF FFFF 0` and `0213 0 0 00FF 0 0`, marking PWM 30 kHz 50 %.
    The PWM is the pump-driver enable. The pump stays on through jumps within
    the job. One arm per mark job.
  - **Disarm**: arm with byte 0 after every job and on any abort / exit.
  - Verified: black-marker cardboard, 40 % at 200-500 mm/s ablates cleanly;
    2000 mm/s streaks at 30 kHz.
- A second laser profile, **Standard fiber** (type 0x11 + MO, power byte on
  P0..P7, as upstream CtrlBSL drives fiber sources), is included for other
  owners but marked unverified on this machine.

## Approaches considered

- **A. Tauri (Rust core + web-technology UI). Chosen.** Polished UI from web
  tech in a native window; engine in Rust on top of the existing Rust port of
  the CtrlBSL driver; single small installer. Cost: the prototype's tracing and
  hatching are rewritten in Rust.
- **B. C# / .NET (Avalonia or WPF).** Good native UI, but the driver would be
  written from scratch and the vector/SVG ecosystem is thinner.
- **C. Electron + TypeScript with the Python engine as a sidecar.** Fastest to a
  first mark, but ships a browser plus a Python runtime (~200 MB) and two
  processes talking over IPC; fragile to hand to others.
- Python UI (Qt) was rejected by the owner: Python doesn't make the best UIs.

The owner picked A; it is also their preferred stack.

## Architecture

Cargo workspace + Tauri app in one repo:

- `crates/dbk2jp`: the driver, vendored from CtrlBSL's `rust/` crate (WTFPL,
  credited), with this machine's changes: rusb transport on Windows (WinUSB),
  echo unlock, duration-based pacing, OUT0 red pointer, laser profiles
  (TBK DPSS arm/mark/disarm, standard fiber). Hardware-free tests use a fake
  transport that records bytes.
- `crates/engrave-core`: everything that does not touch USB.
  - Import: SVG via `usvg` (text to paths via fontdb), raster via `image` +
    a threshold / contour trace (port of the prototype: background colour
    detection, upscale + blur, marching squares, RDP simplify).
  - Geometry: items with transforms, hatch fill (even-odd scanline, serpentine,
    angle, pitch), outline paths, path ordering to cut jump distance.
  - Job compile: geometry + settings -> a list of mark/jump vectors in mm,
    with time estimate; then mm -> galvo counts via the machine's field
    (size, swap, negate, offset).
- `src-tauri`: the app shell. Owns a single **device thread** that holds the
  USB connection and runs one activity at a time (idle / framing / dry run /
  firing / grid), with cancel. The UI talks to it through Tauri commands and
  gets status and progress events. Framing restarts with new geometry when the
  design changes.
- `crates/watchdog`: the sidecar helper (see Safety design). Tiny, depends only
  on `dbk2jp`'s shutdown path.
- `ui/` (Vite project at the repo root, `src/`): **Svelte 5** + TypeScript (Vite, npm), matching the owner's other Tauri apps (changed from React on 2026-12-06). Canvas editor for the field (SVG-based
  render), side panels for items, settings and presets, a top bar with device
  status, Frame, Dry run, Fire, Stop.

Data:
- Machine config (field size, orientation, offsets, red-pointer port, laser
  profile, frequency defaults) in the OS app-data folder; first run offers to
  import the prototype's `machine.json`.
- Presets in app data as JSON; projects as a `.json` project file with embedded
  or referenced artwork.

## Safety design

- Fire requires an explicit confirm step every time (no "don't ask again" by
  default); the app shows power, speed, estimated time first.
- Stop button and Esc abort: gate off, clear queue, reset, then disarm.
- Disarm (pump setpoint 0) after every job, on Stop, on app quit, and on panic
  where possible; on start-up the app disarms once before doing anything else.
- Framing and dry runs never arm the pump and keep MO off.
- Field limits enforced: geometry outside the field is refused, not clamped
  silently.
- Crash / killed process: a **watchdog helper** (owner's decision). The app
  starts a small separate helper executable (bundled as a Tauri sidecar) and
  holds a heartbeat connection to it. If the app dies for any reason (crash,
  killed, frozen and force-closed), the helper opens the board and runs the
  full shutdown: gate off, marking PWM and tickle zeroed, clear + reset, then
  disarm (pump setpoint 0). If the helper is not running, the app refuses to
  fire. Reason: the driver notes say the marking PWM generator can keep running
  until explicitly zeroed, and on this machine that PWM is the pump enable, so
  "the queue drains and it stops" is not something to rely on.
  The queue is still kept short (~1-2 s ahead) so a dead host stops quickly.
- Per-profile limits (builder's call): each laser profile carries a max power %
  and an optional max job length, both defaulting to "no limit" for the TBK
  DPSS profile; the confirm step warns on long jobs. The README tells owners of
  this machine to fix the cooling fans before long runs.

## Testing

- `engrave-core`: unit tests for import, hatch, transforms, ordering, compile
  and estimates, with fixture artwork (generated test logos; no third-party artwork in the repo).
- `dbk2jp`: byte-level tests with the fake transport. Golden tests compare the
  Rust driver's output for reference jobs (arm / mark / disarm, red trace)
  against bytes captured from the proven Python prototype.
- Hardware smoke checklist (manual, documented in the repo): connect + unlock,
  red frame, dry run, test grid on black-marker cardboard, Stop mid-job,
  quit mid-job leaves supply current at idle, and the **kill test**: force-kill
  the app process mid-job and confirm supply current returns to idle within
  ~2 s (watchdog took over). Also record once, with the watchdog disabled,
  what the board does on its own when the host vanishes.

## Repo

**`willherr72/opengalvo`**, public, **MIT** licence (owner's decisions). The name
is aspirational: the README states plainly that today it supports the
BSL/SeaThinking DBK2JP controller family, verified on one TBK 958M (DPSS), with a
standard-fiber profile untested, and that other controllers / profiles are
welcome. The driver and laser-profile layers are kept separate so another
board could be added later without touching the UI.

Contents: README (supported hardware, the Zadig/WinUSB step, safety notes, fan
warning for this machine), LICENSE (MIT; the vendored driver keeps its WTFPL
notice and CtrlBSL is credited), this design doc under `docs/superpowers/specs/`,
the Python prototype under `prototype/` as the hardware reference.

## Build order (builder's call)

The driver port comes first, with a short hardware smoke test the owner runs
(connect, unlock, red frame, one arm/mark/disarm square on black-marker
cardboard) before any UI work depends on it. Golden byte tests against the
Python prototype back it up between hardware sessions.

## Left to the builder

Exact UI layout and styling, component library, state management, file-format
details, path-ordering algorithm, icon and branding, CI setup, and how the
calibration wizard is presented, within the goals and safety rules above.
