# OpenGalvo Driver (Plan 1 of 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust driver crate that opens, unlocks and fires the TBK 958M exactly as the Python prototype does, plus a smoke-test CLI the owner runs at the machine before any UI work.

**Architecture:** Vendor CtrlBSL's Rust crate as `crates/dbk2jp` in a Cargo workspace, then add this machine's findings on top: a libusb (WinUSB) transport on Windows, the echo unlock, laser profiles (TBK DPSS arm/mark/disarm, standard fiber), and a `Machine` type that owns the safe sequences (disarm on open, red trace via OUT0, mark with arm before and disarm after, shutdown). Byte-exact golden tests captured from the Python prototype pin the wire format.

**Tech Stack:** Rust 2021, `rusb` 0.9 (feature `vendored`), `serde` + `serde_json`, Python 3 (prototype, only to capture golden files).

**Spec:** `docs/superpowers/specs/2026-12-06-opengalvo-design.md`. This plan covers the spec's `crates/dbk2jp` and the first item of "Build order". Plan 2 (`engrave-core`: import, hatch, compile) and Plan 3 (Tauri app, UI, watchdog sidecar) follow.

## Global Constraints

- Our code is MIT; vendored CtrlBSL code keeps its WTFPL `LICENSE` file and a credit line in the crate README.
- No Python at runtime. Python is only used once, to capture golden byte files.
- Windows is the primary target and the board is bound to **WinUSB via Zadig**; Linux/macOS use the same libusb path.
- Unlocked = encrypt state **2** (0x0102 reply byte 7).
- Never pace a stream by `free_cache()` (it reads a constant 189 on this firmware); pace by the vectors' own durations.
- Red guide beam = output port **OUT0** (`0x0111`, port in the high byte of P0, level in P1).
- TBK DPSS profile constants: arm type code `0x1100`, MO flag `0x0100`, arm power word `set_power_raw(30.0, byte, 0, 50.0)`, arm park dwell **10 x `0x0243` of 20 000 us**, arm order byte `0x00` then the wanted byte; mark type code `0x3300`, P1 `0x0100`, P2 `8000`, extras `0212 0 0 FFFF FFFF 0` and `0213 0 0 00FF 0 0`, marking PWM `set_power_raw(30.0, 0xCC, 0, 50.0)`, frequency fixed at **30 kHz**; disarm = arm with byte `0x00` only.
- Power % to byte: `round(pct * 255 / 100)`, clamped to 0..=255 and to the profile's max power.
- Machine defaults (from `prototype/tbk/machine.json`): field **208.0 mm**, `swap_xy = true`, `negate = (false, false)`, offset `(0, 0)`.
- Geometry outside the field is refused, never silently clamped (except the red trace, which clamps like the prototype).
- `cargo` lives in `%USERPROFILE%\.cargo\bin`; put it on PATH before running the commands below.

## Review Focus

1. Board missing or still on the vendor driver: open must fail with a message that names Zadig/WinUSB, not a raw libusb error. Test in Task 2.
2. Unlock never reaches state 2: `Machine::open` must return an error and send no laser commands. Test in Task 6.
3. A USB write fails mid-job (stalled pipe, cable pulled): the job returns an error and `shutdown` still attempts laser-off and disarm. Test in Task 6.
4. Power 0 %: the arm sequence must only ever latch `0x00`, and no mark job may be armed above zero. Test in Task 5.
5. Artwork partly outside the field: refused before any arm or vector is sent. Test in Task 6.

---

### Task 1: Workspace with the vendored driver

**Files:**
- Create: `Cargo.toml` (workspace root)
- Create: `crates/dbk2jp/` (copy of `vendor/CtrlBSL/rust/` from the scratch project: `Cargo.toml`, `README.md`, `src/`, `tests/`, plus CtrlBSL's `LICENSE`)
- Modify: `crates/dbk2jp/Cargo.toml`, `crates/dbk2jp/src/lib.rs`
- Delete: `crates/dbk2jp/src/python.rs`, `crates/dbk2jp/pyproject.toml`

**Interfaces:**
- Produces: crate `dbk2jp` (lib name `dbk2jp`, was `dbk2jp_rs`) re-exporting `Board`, `BoardError`, `Transport`, `Job`, `PathOpts`, `Speed`, `Emitted`, `Field`, `protocol::{cmd, set_power_raw, set_power_0210}`, `unlock`.

- [ ] **Step 1:** Copy the crate from `C:\Users\WilliamHerr\.t3\scratch\2026-12-04-i-have-a-tbk-958m-65d3edbe\vendor\CtrlBSL\rust` to `crates/dbk2jp`, plus `vendor\CtrlBSL\LICENSE`. Root `Cargo.toml`: `[workspace] members = ["crates/*"]`, `resolver = "2"`.
- [ ] **Step 2:** In `crates/dbk2jp/Cargo.toml`: `name = "dbk2jp"`, `[lib] name = "dbk2jp"`, `crate-type = ["rlib"]`, remove the `python` feature and `pyo3`; keep `repository` pointing at CtrlBSL and add a `description` crediting it. In `lib.rs` remove `mod python`. Replace `dbk2jp_rs` with `dbk2jp` in `tests/` and `src/bin/`.
- [ ] **Step 3:** Run `cargo test -p dbk2jp`. Expected: the vendored `tests/streaming.rs` passes, 0 failures.
- [ ] **Step 4:** Commit: `git commit -m "build: vendor CtrlBSL Rust driver as crates/dbk2jp"`.

### Task 2: WinUSB transport on Windows

**Files:**
- Modify: `crates/dbk2jp/Cargo.toml`, `crates/dbk2jp/src/lib.rs` (the `backend` module), `crates/dbk2jp/src/backend_libusb.rs`
- Test: `crates/dbk2jp/src/lib.rs` (unit tests)

**Interfaces:**
- Produces: `pub fn backend_order() -> &'static [&'static str]` in `lib.rs`; `BoardError::NotFound` message from a failed open lists every backend tried and contains `"Zadig"` on Windows.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn windows_tries_libusb_first() {
    #[cfg(windows)]
    assert_eq!(backend_order(), &["libusb", "cyusb3"]);
    #[cfg(unix)]
    assert_eq!(backend_order(), &["libusb"]);
}

#[test]
fn open_failure_names_zadig_on_windows() {
    let msg = open_failure_message(&["libusb: not found", "cyusb3: not found"]);
    #[cfg(windows)]
    assert!(msg.contains("Zadig") && msg.contains("WinUSB"));
    assert!(msg.contains("libusb: not found"));
}
```

- [ ] **Step 2:** `cargo test -p dbk2jp backend` fails (functions not defined).
- [ ] **Step 3:** Make `libusb` a default feature on every platform; `rusb = { version = "0.9", features = ["vendored"], optional = true }` under plain `[dependencies]`; compile `backend_libusb` for `feature = "libusb"` on any OS. `backend::open` walks `backend_order()`, returning the first success, else `BoardError::NotFound(open_failure_message(&errors))`. Add `fn open_failure_message(errors: &[&str]) -> String` (crate-private); on Windows it appends: "Bind the board (USB 04B4:1004, SEA-LASER) to WinUSB with Zadig, or keep the vendor driver for the CYUSB3 path." `find_devices` concatenates both backends' results on Windows.
- [ ] **Step 4:** `cargo test -p dbk2jp` passes; `cargo build -p dbk2jp --release` succeeds on Windows (builds libusb from source).
- [ ] **Step 5:** Commit: `feat(dbk2jp): libusb/WinUSB transport on Windows, tried before CYUSB3`.

### Task 3: Echo unlock and a scripted fake transport

**Files:**
- Modify: `crates/dbk2jp/src/unlock.rs`
- Create: `crates/dbk2jp/tests/common/mod.rs`, `crates/dbk2jp/tests/unlock_echo.rs`

**Interfaces:**
- Produces: `pub fn unlock_echo(b: &mut Board) -> bool` in `unlock.rs`; `unlock(b, None, ep2)` now returns early if `encrypt_state == Some(2)`, else tries `unlock_echo`, else the replay.
- Produces (test helper, used by Tasks 5-6): `tests/common/mod.rs` with

```rust
pub struct Wire { pub ep: u8, pub bytes: Vec<u8> }          // every write, both endpoints
pub struct Scripted { pub log: Arc<Mutex<Vec<Wire>>>, pub reply: Box<dyn FnMut(&[u8]) -> Vec<u8> + Send>, pub fail_data_write_after: Option<usize> }
pub fn scripted_board(reply: impl FnMut(&[u8]) -> Vec<u8> + Send + 'static) -> (Board, Arc<Mutex<Vec<Wire>>>)
pub fn status_reply(last_cmd: &[u8], encrypt_state: u8) -> Vec<u8> // echoes opcode in [0..2], byte 7 = state, 0x0101 gets armed/189
```

`Scripted::xfer` records writes, answers reads with `reply(last EP 0x06 write)`, and returns `Err(BoardError::Transfer)` for the Nth EP 0x02 write when `fail_data_write_after = Some(n)`.

- [ ] **Step 1: Write the failing test** (`tests/unlock_echo.rs`)

```rust
#[test]
fn echo_feeds_the_chips_own_mac_back() {
    // replies to 0x0108..0x010B carry bytes 0x00..0x27 in positions 2..12
    let (mut b, log) = scripted_board(|last| mac_or_state_reply(last));
    assert!(dbk2jp::unlock::unlock_echo(&mut b));
    let sent: Vec<String> = log.lock().unwrap().iter().filter(|w| w.ep == 0x06).map(|w| hex(&w.bytes)).collect();
    let expect_mac: String = (0u8..32).map(|i| format!("{:02X}", i)).collect();
    assert!(sent.contains(&format!("0C5D0000{}", expect_mac)));
    let i = sent.iter().position(|s| s.starts_with("0C5D0000")).unwrap();
    assert!(sent[i + 1].starts_with("0C5C7727") && sent[i + 2] == "0C5C8888");
}
```

`mac_or_state_reply` returns, for opcode `010k` (k = 8..B), a 12-byte reply whose bytes 2..12 are `10*(k-8) .. 10*(k-8)+10`; for `0102` a reply with byte 7 = 2; else an opcode echo.

- [ ] **Step 2:** `cargo test -p dbk2jp --test unlock_echo` fails (no `unlock_echo`).
- [ ] **Step 3:** Implement `unlock_echo` as a port of `prototype/vendor/CtrlBSL-py/dbk2jp/unlock.py::unlock_echo`: send `FRAMES[11]` (MAC command) then `FRAMES[12]` (`0C5C8888`), each followed by a sleep (0.08 s) and one `read_status(EP_CTRL_IN, 800)`; read `0108`..`010B` (each `opcode + 10 zero bytes`, 0.02 s) and concatenate reply bytes `[2..12]`; take the first 32 bytes as the MAC; send `"0C5D0000" + MAC`, sleep 0.10 s, read; send `FRAMES[11]`, then `FRAMES[12]` (0.10 s); return `encrypt_state(b) == Some(2)`. Writes go through `b.xfer(EP_CTRL_OUT, ..)` (frames are not all 12 bytes).
- [ ] **Step 4:** All `dbk2jp` tests pass.
- [ ] **Step 5:** Commit: `feat(dbk2jp): echo unlock for boards with a different ATSHA204 key`.

### Task 4: Golden byte files from the Python prototype

**Files:**
- Create: `prototype/tools/capture_golden.py`
- Create: `crates/dbk2jp/tests/golden/{arm_cc,arm_00,pump_header,red_on,red_off,laser_off}.golden`

**Interfaces:**
- Produces: golden format, one write per line: `ep2 <HEX>` or `ep6 <HEX>`, uppercase hex, EP 0x02 batches kept whole (one line per batch), in send order. Field from `prototype/tbk/machine.json`; all park/start points at `(0.0, 0.0)` mm.

- [ ] **Step 1:** Write `capture_golden.py`: build `Job(FIBER, board=Fake, unlock_now=False, field=tbk.field_from(cfg))` where `Fake.write_data` records `ep2` lines and `j._cmd` is replaced to record `ep6` lines; patch `time.sleep` to a no-op. Scenarios: `tbk.arm_pump(j, 0xCC, (0.0, 0.0))` -> `arm_cc`; `tbk.arm_pump(j, 0, (0.0, 0.0))` -> `arm_00`; `tbk.pump_header(j, 30, (0.0, 0.0))` -> `pump_header`; `tbk.red_light(j, True)` / `False` -> `red_on` / `red_off` (record the `j.out` call as its `0x0111` ep6 frame); `j.laser_off()` -> `laser_off`. Output dir is an argument.
- [ ] **Step 2:** Run (from `prototype/`): `python tools/capture_golden.py ../crates/dbk2jp/tests/golden`. Expected: 6 files; `arm_cc.golden` contains two `ep2` batches beginning `021111000100` and the second has power byte `CC` in the `0210` command's P3 low byte.
- [ ] **Step 3:** Commit: `test: golden wire captures from the proven Python prototype`.

### Task 5: Laser profiles and their byte builders

**Files:**
- Create: `crates/dbk2jp/src/profile.rs`
- Modify: `crates/dbk2jp/src/lib.rs` (`pub mod profile;`)
- Test: `crates/dbk2jp/tests/profile_golden.rs`

**Interfaces:**
- Produces:

```rust
pub struct LaserProfile {
    pub id: &'static str,            // "tbk-dpss" | "fiber"
    pub name: &'static str,          // "TBK 958M (5 W DPSS)" | "Standard fiber (unverified)"
    pub verified: bool,
    pub freq_khz: (f64, f64),        // allowed range; tbk-dpss = (30.0, 30.0), fiber = (20.0, 80.0)
    pub max_power_pct: f64,          // 100.0 for both by default
    pub needs_arm: bool,             // tbk-dpss true, fiber false
}
pub fn tbk_dpss() -> LaserProfile;
pub fn standard_fiber() -> LaserProfile;
pub fn by_id(id: &str) -> Option<LaserProfile>;
pub fn power_byte(pct: f64, profile: &LaserProfile) -> u8;
impl LaserProfile {
    /// EP 0x02 batches for one arm pass at `byte` (header + jump to park + 10 dwell vectors).
    pub fn arm_batch(&self, byte: u8, park: (u16, u16)) -> Vec<u8>;
    /// Bytes to latch for a job at `byte`: [0x00, byte], or [0x00] when byte == 0.
    pub fn arm_sequence(&self, byte: u8) -> Vec<u8>;
    /// EP 0x02 header for the marking job (no vectors), ending with a jump to `start`.
    pub fn mark_header(&self, byte: u8, freq_khz: f64, start: (u16, u16)) -> Vec<u8>;
}
```

For `fiber`, `mark_header` = `0211 (0x1100, 0x0100, 0,0,0)` + `set_power_raw(freq, byte, 0, 50.0)` + `0217 0` + `0208 0` + jump; `arm_sequence` returns `[]`.

- [ ] **Step 1: Write the failing tests** (`tests/profile_golden.rs`)

```rust
#[test] fn arm_cc_matches_python() {   // ep2 lines of arm_cc.golden, in order
    let p = tbk_dpss(); let park = field_208_swap().to_counts(0.0, 0.0, true).unwrap();
    let got: Vec<String> = p.arm_sequence(0xCC).iter().map(|b| hex(&p.arm_batch(*b, park))).collect();
    assert_eq!(got, golden_ep2("arm_cc"));
}
#[test] fn arm_zero_is_a_single_zero_pass() { assert_eq!(tbk_dpss().arm_sequence(0), vec![0x00]); }
#[test] fn pump_header_matches_python() { /* mark_header(0xCC, 30.0, origin) == golden_ep2("pump_header")[0] */ }
#[test] fn power_byte_rounds_and_clamps() {
    let p = tbk_dpss();
    assert_eq!(power_byte(40.0, &p), 102); assert_eq!(power_byte(100.0, &p), 255);
    assert_eq!(power_byte(0.0, &p), 0);    assert_eq!(power_byte(150.0, &p), 255);
    assert_eq!(power_byte(-5.0, &p), 0);
}
#[test] fn profiles_by_id() { assert!(by_id("tbk-dpss").unwrap().needs_arm); assert!(!by_id("fiber").unwrap().needs_arm); assert!(by_id("nope").is_none()); }
```

`field_208_swap()` = `Field { size_mm: 208.0, swap_xy: true, ..Field::new(208.0) }`; `golden_ep2(name)` reads `tests/golden/<name>.golden` and keeps the `ep2` payloads. For the arm files it keeps only the arm batches: `ep2` payloads whose first command is `0211` with P1 = `0x0100` (the prototype's `arm_pump` also calls `laser_off`, whose `0211` batch has P1 = 0; those belong to Task 6).

- [ ] **Step 2:** `cargo test -p dbk2jp --test profile_golden` fails.
- [ ] **Step 3:** Implement `profile.rs` with the constants from Global Constraints. Note the prototype's `pump_header` writes the mark power word with byte `0xCC` regardless of the job's power (the pump current comes from the arm latch); `mark_header`'s `byte` argument is used only by the fiber profile.
- [ ] **Step 4:** All tests pass.
- [ ] **Step 5:** Commit: `feat(dbk2jp): laser profiles with TBK DPSS arm/mark builders, golden-tested`.

### Task 6: `Machine`: open, red trace, mark, shutdown

**Files:**
- Create: `crates/dbk2jp/src/machine.rs`, `crates/dbk2jp/src/config.rs`
- Modify: `crates/dbk2jp/src/lib.rs`, `crates/dbk2jp/Cargo.toml` (`serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`)
- Test: `crates/dbk2jp/tests/machine.rs`

**Interfaces:**
- Consumes: `LaserProfile`, `power_byte` (Task 5); `unlock::unlock` (Task 3); `Job` (vendored).
- Produces:

```rust
// config.rs
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MachineConfig {
    pub field_mm: f64, pub swap_xy: bool, pub negate_x: bool, pub negate_y: bool,
    pub offset_mm: (f64, f64), pub red_port: u8, pub profile: String, pub calibrated: bool,
}
impl Default for MachineConfig   // 208.0, true, false, false, (0,0), 0, "tbk-dpss", false
impl MachineConfig {
    pub fn from_prototype_json(s: &str) -> Result<Self, String>; // reads tbk machine.json keys, offset_mm as [x, y]
    pub fn field(&self) -> Field;
}
// machine.rs
pub struct MarkParams { pub power_pct: f64, pub speed_mm_s: f64, pub freq_khz: f64 }
pub struct MarkReport { pub vectors: usize, pub seconds: f64, pub stopped: bool }
pub struct Machine { /* job: Job, cfg: MachineConfig, profile: LaserProfile */ }
impl Machine {
    pub fn open(board: Board, cfg: MachineConfig) -> Result<Machine, String>; // unlock (Err if not state 2), then disarm once
    pub fn disarm(&mut self) -> Result<(), String>;                           // arm pass with 0x00 (no-op for fiber)
    pub fn red(&mut self, on: bool) -> Result<(), String>;                    // OUT0 + zero-power header, MO off
    pub fn red_trace(&mut self, loops_mm: &[Vec<(f64, f64)>], speed_mm_s: f64, stop: &AtomicBool) -> Result<(), String>;
    pub fn mark_segments(&mut self, segs_mm: &[((f64, f64), (f64, f64))], p: &MarkParams, stop: &AtomicBool) -> Result<MarkReport, String>;
    pub fn shutdown(&mut self);                                               // laser_off, red off, disarm; never panics
}
```

- [ ] **Step 1: Write the failing tests** (`tests/machine.rs`, using `tests/common`)

```rust
#[test] fn open_refuses_a_locked_board() {           // encrypt state stays 0
    let (b, log) = scripted_board(|c| status_reply(c, 0));
    assert!(Machine::open(b, MachineConfig::default()).is_err());
    assert!(!log.lock().unwrap().iter().any(|w| w.ep == 0x02 && is_mo_on(&w.bytes)));
}
#[test] fn open_disarms_first() { /* state 2: first EP2 batch after open == arm_batch(0x00, park) */ }
#[test] fn mark_arms_marks_then_disarms() {
    // sequence of EP2 batches: arm(0x00), arm(byte for 40 % = 102), mark_header, >=1 vector batch, laser_off, arm(0x00)
}
#[test] fn zero_power_never_latches_above_zero() { /* power 0: every 0211-0x1100 batch carries power byte 0x00 */ }
#[test] fn outside_field_is_refused_before_any_write() { /* segment to (150, 0): Err, no EP2 writes after open */ }
#[test] fn write_failure_still_shuts_down() {         // fail_data_write_after = Some(4) (inside the vector stream)
    // mark_segments returns Err; then shutdown(): log contains a laser_off batch and a final arm(0x00) attempt
}
#[test] fn red_trace_never_enables_mo() { /* every 0211 batch during red_trace has P1 == 0 and power byte 0; OUT0 frames on, then off */ }
#[test] fn stop_flag_ends_mark_early_and_disarms() { /* stop set before the 2nd vector chunk: report.stopped, ends laser_off + arm(0x00) */ }
#[test] fn red_and_laser_off_match_python() { /* wire of red(true), red(false), job.laser_off() == red_on / red_off / laser_off goldens, both endpoints */ }
#[test] fn prototype_json_round_trips() {
    let c = MachineConfig::from_prototype_json(include_str!("../../../prototype/tbk/machine.json")).unwrap();
    assert_eq!((c.field_mm, c.swap_xy, c.negate_x, c.negate_y), (208.0, true, false, false));
}
```

- [ ] **Step 2:** `cargo test -p dbk2jp --test machine` fails.
- [ ] **Step 3:** Implement. `Machine::open`: `Job::new(board, "fiber", Some(cfg.field()))`, `unlock::unlock(&mut job.board, None, true)` then require `encrypt_state == Some(2)`, then `disarm()`. `mark_segments`: convert every endpoint with `clamp = false` first (any error -> `Err` before writing); for profiles with `needs_arm`, run each `arm_sequence` pass (reset `0106 0105 0104` on EP6, write `arm_batch`, sleep 0.5 s, `job.laser_off()`, sleep 0.3 s), then reset + `mark_header`, then stream with `job.segments` in chunks of at most 1 s of vector time, checking `stop` between chunks (`PathOpts { delay: 100, jump_speed: 600, jump_delay: 300, ..Default::default() }`, `Speed::MmPerSec`), then sleep out the remaining queue time, then `job.laser_off()` and `disarm()`. Any error after the first arm: call `shutdown()` before returning it. `red_trace`: port of `prototype/tbk/tbk.py::trace_red` (one batch of `0x0241` per loop, `us = max(200, len/speed)`, sleep 0.9 x loop time, until `stop`), wrapped in `red(true)` / `red(false)`. `shutdown`: each step in its own `let _ =`, order laser_off, `red(false)`, `disarm()`.
- [ ] **Step 4:** All tests pass.
- [ ] **Step 5:** Commit: `feat(dbk2jp): Machine with safe open/mark/shutdown sequences`.

### Task 7: Smoke-test CLI and the hardware checklist

**Files:**
- Create: `crates/dbk2jp/src/bin/opengalvo-smoke.rs`
- Create: `docs/hardware-smoke-test.md`
- Modify: `README.md` (link the checklist)

**Interfaces:**
- Consumes: `Machine`, `MachineConfig::from_prototype_json` (Task 6).
- Produces: binary `opengalvo-smoke` with subcommands `status`, `frame [secs]` (red 20 mm square at centre), `square <power%> <speed>` (hatched 5 mm square, 0.05 mm pitch, at x +30 mm), `line <secs>` (unbroken mark run for the kill test), `off` (shutdown only). Reads machine config from `--config <path>` (default `prototype/tbk/machine.json`). Every firing subcommand prints power, speed, estimated seconds and requires typing `FIRE`. Ctrl-C sets the stop flag (`ctrlc` crate) and runs `shutdown`.

- [ ] **Step 1:** Implement the binary; `square` builds its hatch with a local serpentine scanline over the square (Plan 2 owns real hatching).
- [ ] **Step 2:** `cargo build -p dbk2jp --release --bin opengalvo-smoke` succeeds; `opengalvo-smoke --help` lists the five subcommands.
- [ ] **Step 3:** Write `docs/hardware-smoke-test.md`: goggles (808 + 1064 nm), lid closed, black-marker cardboard, a meter on the supply current; then in order:
  1. `status`: unlocked, laser OK. Pass = prints `unlocked: true`.
  2. `frame 10`: red square visible, about 20 mm.
  3. `square 40 500`: clean ablated square, supply current rises about +3 A while marking, back to idle (~2.6 A) after.
  4. `square 40 100 --at 30,-20` (fresh patch, ~5 s), Ctrl-C ~2 s after marking visibly starts: partial square, current back to idle within ~2 s, report shows vectors > 0.
  5. Kill test, no watchdog yet: `line 20`, then kill the process from Task Manager after ~3 s. Record how long the supply current stays up and whether the mark continues. If supply current is still up 10 s after the kill, run `off` immediately; closing the console window also bypasses the stop flag (same as a kill). Then `off`. (This measurement decides how urgent Plan 3's watchdog is; it is expected and safe to run once, briefly.)
- [ ] **Step 4:** Commit: `feat: opengalvo-smoke CLI and hardware smoke checklist`.
- [ ] **Step 5 (owner, at the machine):** Run the checklist; record results in the checklist file and commit. Plan 2 starts only after steps 1-4 pass.
