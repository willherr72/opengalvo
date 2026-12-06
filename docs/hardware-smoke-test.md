# Hardware smoke test

Proves the Rust driver (`crates/dbk2jp`) on the real TBK 958M before any UI
work. Run it once at the machine and fill in the Result lines.

## Before you start

- Goggles rated for **808 nm and 1064 nm**, on.
- Lid closed. Black-marker cardboard on the bed (it ablates cleanly and shows
  the mark).
- A meter on the laser supply current. Idle is about 2.6 A.
- Board bound to WinUSB with Zadig (see the README).
- Close any vendor software that holds the board.

Build once, then run each step from the repo root:

```
cargo build -p dbk2jp --release --bin opengalvo-smoke
target\release\opengalvo-smoke.exe <command>
```

(or `cargo run -p dbk2jp --release --bin opengalvo-smoke -- <command>`).
`--config <path>` selects the machine file (default `prototype/tbk/machine.json`).
Every command that fires prints power, speed and estimated time, then waits for
you to type `FIRE`. Anything else cancels with nothing fired. `off` is always
safe to run. Any `WARNING:` line on stderr (or a non-zero exit) means a
shutdown step failed: check the supply current and power-cycle the laser.

## Steps (in order)

1. **`status`**: expect `unlocked: true` and `laser OK (SGIN): true`.
   Pass = prints `unlocked: true`. Never fires.
   - Result: ______

2. **`frame 10`**: the red guide beam draws a square, about 20 mm on a side,
   centred on the field, for 10 s. The laser does not fire.
   - Result: ______ (measured size: ____ mm)

3. **`square 40 500`**: a clean ablated 5 mm square about 30 mm to the +X side
   of centre. Supply current rises about +3 A while marking and returns to idle
   (about 2.6 A) afterwards.
   - Result: ______ (current while marking: ____ A, after: ____ A)

4. **Stop test: `square 40 100 --at 30,-20`** (a fresh patch, so a partial
   square is visible; about 5 s of marking in several chunks). Type `FIRE`,
   wait until marking visibly starts (current up), then press Ctrl-C about 2 s
   later. Pass = a partial square on the cardboard, supply current back to idle
   within about 2 s of Ctrl-C (in-flight vector plus up to one chunk of queued
   vectors must drain), and the printed report shows `vectors` greater than 0
   with `STOPPED early`. A Ctrl-C during arming reports 0 vectors and does not
   count as a pass: repeat it.
   - Result: ______ (time to stop: ____ s, current after: ____ A)

5. **Kill test (no watchdog yet)**: run `line 20` (50 ms legs at 200 mm/s, about 20 s), type `FIRE`, then after about
   3 s kill the process from Task Manager (End task on `opengalvo-smoke.exe`).
   Record how long the supply current stays up and whether the mark continues
   on the cardboard. If the supply current is still up 10 s after the kill,
   run `off` immediately. Closing the console window also bypasses the stop
   flag, the same as a kill. Then run `off`. Compare with step 11, which repeats it with the watchdog. It is expected and safe to do once, briefly.
   - Result: current stayed up ____ s; mark continued: yes / no
   - After `off`: current back to idle: yes / no

## App

Run after the driver steps pass, with the installed (or `tauri dev`) app.
Goggles on, lid closed, black-marker cardboard on the bed.

6. **Connect**: start OpenGalvo, click Connect. Expect connected and unlocked.
   - Result: ______
7. **Frame + slide part**: load a small SVG, Frame it, slide the cardboard so
   the red trace sits where you want the mark. Laser must not fire.
   - Result: ______
8. **Dry run**: run Dry run on the same job. Red trace only, no supply current rise.
   - Result: ______
9. **Test grid on black card**: mark a small power x speed grid on a fresh patch.
   Cells are distinct and in the expected order.
   - Result: ______
10. **Stop mid-job**: Fire a job of several seconds, press Stop after 2 s.
    Supply current returns to idle within about 2 s.
    - Result: ______ (time to stop: ____ s)
11. **Kill test with watchdog**: first confirm `opengalvo-watchdog.exe` is
    running (Task Manager → Details tab) and the app shows Watchdog green.
    Fire a long job (about 20 s), then after about 3 s kill ONLY the app
    process, not the watchdog:
    - Task Manager → **Details** tab → right-click `opengalvo-app.exe` →
      **End task** (NOT "End process tree"); or
    - in a terminal: `taskkill /F /IM opengalvo-app.exe` (no `/T`).

    Do not use End task on the "OpenGalvo" group in the Processes tab: Windows
    groups the watchdog (and WebView2) under it and kills them together, which
    makes this test meaningless.
    Pass = supply current back to idle within about 5 s (the watchdog reopens
    the board, unlocks, silences and disarms): record the time. `watchdog.log`
    in `%APPDATA%\com.herrlabs.opengalvo` shows the shutdown. If the supply
    current is still up 10 s after the kill, run `opengalvo-smoke off`
    immediately (see step 5).
    - Result: current back to idle after ____ s; watchdog.log shows shutdown: yes / no
12. **Unplug while idle**: connected and idle, pull the laser's USB cable.
    Within about a second the app shows Disconnected with a "connection to
    the laser was lost" message. Plug it back in and click Connect: it
    connects again.
    - Result: ______

## Sign-off

All twelve steps pass: ______ (date, initials). 
