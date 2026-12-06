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
safe to run.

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

4. **`square 40 500`, press Ctrl-C mid-square**: marking stops within 1 s and
   the supply current returns to idle.
   - Result: ______ (time to stop: ____ s, current after: ____ A)

5. **Kill test (no watchdog yet)**: run `line 20`, type `FIRE`, then after about
   3 s kill the process from Task Manager (End task on `opengalvo-smoke.exe`).
   Record how long the supply current stays up and whether the mark continues
   on the cardboard. Then run `off`. This measurement decides how urgent the
   watchdog in Plan 3 is. It is expected and safe to do once, briefly.
   - Result: current stayed up ____ s; mark continued: yes / no
   - After `off`: current back to idle: yes / no

## Sign-off

All five steps pass: ______ (date, initials). Plan 2 starts only after that.
