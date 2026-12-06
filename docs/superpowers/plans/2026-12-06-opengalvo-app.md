# OpenGalvo App (Plan 3 of 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The OpenGalvo desktop app: load artwork, place it on a to-scale field, set power/speed/etc. (with presets), frame it live with the red pointer, dry-run, fire with confirmation, stop, run a test grid, calibrate the machine, with a watchdog that shuts the laser down if the app dies.

**Architecture:** Tauri 2 app at the repo root (`src/` Svelte 5 + TypeScript + Vite, npm; `src-tauri/` crate `opengalvo-app`). The backend owns one **device thread** that holds the `dbk2jp::Machine` and runs one activity at a time; geometry goes through `engrave-core`. A separate `opengalvo-watchdog` executable (crate `crates/watchdog`) is started by the app with a piped stdin; if the pipe closes without a clean "bye", it opens the board and runs the full shutdown.

**Tech Stack:** Tauri 2.11 (`tauri`, `tauri-build`, `tauri-plugin-dialog`), Svelte 5, TypeScript, Vite, npm, `@tauri-apps/api` 2, `serde`, `serde_json`. Mirrors the owner's `OxidePlot` app layout (`C:/Users/WilliamHerr/Desktop/Code/OxidePlot`): root `package.json`, `index.html`, `vite.config.ts`, `svelte.config.js`, `tsconfig*.json`, `src/`, `src-tauri/`.

**Spec:** `docs/superpowers/specs/2026-12-06-opengalvo-design.md`. Plans 1 (driver) and 2 (engine) are done; new since Plan 2's review: `Machine::check_runs`, `Machine::red_trace_counts`, `LaserProfile::arm_overhead_s()`, `Limits { field_mm, offset_mm, arm_overhead_s }`, `Pass { settings, runs, repeat }`. Both crates export a type named `Limits`: never glob-import both. Frame only items that `compile` accepts (red_trace clamps silently). This plan uses `dbk2jp::{Machine, MachineConfig, MarkParams, MarkReport, MarkProgress, profile::*}` and `engrave_core::{Shape, Transform, Item, MarkSettings, compile, Limits, CompiledJob, frame_loops, FrameMode, trace_image, TraceOpts, import_svg, text_shape, Fonts, test_grid, GridSpec, GridCell}`.

## Global Constraints

- App identifier `com.herrlabs.opengalvo`, product name `OpenGalvo`, MIT.
- Fire requires an explicit confirm step every time, showing power, speed, passes and estimated time; no "don't ask again".
- Stop (button and Esc) aborts any activity; the device thread then runs `shutdown()`.
- The app refuses to fire or dry-run unless the watchdog child is alive; framing is allowed without it (red pointer only).
- On start-up, after connecting, the device thread disarms once (`Machine::open` already does this). On quit: stop activity, `shutdown()`, send `bye` to the watchdog, then exit.
- Framing and dry runs never arm the pump (`red_trace`; dry run = `red_trace` of the job's actual runs, never `mark_*`).
- Live framing restarts with new loops within 300 ms of any geometry change (debounced).
- Laser profile `tbk-dpss` fixes frequency at 30 kHz: the frequency field is read-only for that profile; the profile's `freq_khz` range is enforced by the backend.
- Config, presets and recent files live in the OS app-data dir (`app.path().app_data_dir()`), as `machine.json`, `presets.json`. Missing file -> `MachineConfig::default()` (208 mm, swap_xy, tbk-dpss).
- Coordinates on screen: field centre at the middle, +Y up, 1 grid line per 10 mm; items can never be placed so they leave the field (UI clamps the drag; backend `compile` refuses anyway).
- `cargo` is in `$HOME/.cargo/bin`; `npm` and `cargo tauri` (2.11) are installed.

## Review Focus

1. Board unplugged mid-session (or never connected): every device command returns a readable error and the status bar shows "disconnected"; nothing hangs. Test in Task 3 (fake board that starts failing).
2. Fire pressed while framing: framing stops first, then the confirm dialog; the red beam is off before any arming. Test in Task 3.
3. Watchdog child exits unexpectedly while the app is open: status shows it, Fire is refused until it is restarted (auto-restart once). Test in Task 3.
4. Very large artwork import (e.g. 4000x4000 PNG or 5 MB SVG): import runs off the UI thread and the UI stays responsive; errors show as a toast. Test in Task 4 (timing assertion on a large generated PNG < 10 s, async command).
5. Window closed mid-job: the close is intercepted, the job is stopped and the laser shut down before the window goes away. Test in Task 3 (shutdown-on-quit path).

---

### Task 1: App scaffold (Tauri 2 + Svelte 5)

**Files:**
- Create: `package.json`, `index.html`, `vite.config.ts`, `svelte.config.js`, `tsconfig.json`, `tsconfig.app.json`, `tsconfig.node.json`, `src/main.ts`, `src/App.svelte`, `src/app.css`, `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/icons/*` (generated with `cargo tauri icon` from a simple generated 1024 px PNG), `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`
- Modify: root `Cargo.toml` (`members = ["crates/*", "src-tauri"]`), `.gitignore` (`node_modules/`, `dist/`, `src-tauri/gen/`)

**Interfaces:**
- Produces: `npm run dev` / `npm run build` / `npm run check`, `npm run tauri dev`; Tauri command `app_version() -> String`; window "OpenGalvo" 1280x800, min 960x640.

- [ ] **Step 1:** Scaffold by copying the structure of OxidePlot (no wasm scripts), Svelte 5 runes mode, `tauri-plugin-dialog`. `App.svelte` shows the title and `app_version()`.
- [ ] **Step 2:** Verify: `npm install`, `npm run check` (0 errors), `npm run build`, `cargo build -p opengalvo-app` all succeed.
- [ ] **Step 3:** Commit `build: Tauri 2 + Svelte 5 app scaffold`.

### Task 2: Watchdog executable

**Files:**
- Create: `crates/watchdog/Cargo.toml` (bin `opengalvo-watchdog`, deps `dbk2jp`), `crates/watchdog/src/main.rs`, `crates/watchdog/src/lib.rs`
- Test: `crates/watchdog/tests/watch.rs`

**Interfaces:**
- Produces: `pub enum Outcome { CleanExit, AppDied }`; `pub fn watch(input: impl std::io::BufRead) -> Outcome` (lines `ping` ignored, `bye` -> `CleanExit`, EOF or read error -> `AppDied`); `main`: reads `--config <path>` (machine.json), runs `watch(stdin)`, on `AppDied` retries `Board::open(0)` every 250 ms for up to 5 s (the dead app's handle must be released first), then `Machine::open(board, cfg)` + `shutdown()`, logging to `<config dir>/watchdog.log`; exit code 0 always.

- [ ] **Step 1: Write the failing tests**: `bye` -> CleanExit; `ping\nping\n` then EOF -> AppDied; empty input -> AppDied; an `Err` reader -> AppDied.
- [ ] **Step 2:** fails. **Step 3:** implement. **Step 4:** pass. **Step 5:** commit `feat(watchdog): shut the laser down when the app dies`.

### Task 3: Device thread, config store and watchdog supervision

**Files:**
- Create: `src-tauri/src/device.rs`, `src-tauri/src/store.rs`, `src-tauri/src/watchdog.rs`
- Modify: `src-tauri/src/lib.rs`, `crates/dbk2jp/src/machine.rs` (only if a test seam is needed: `pub fn Machine::open_with(board, cfg)` already exists as `open`; add nothing else)
- Test: `src-tauri/src/device.rs` unit tests

**Interfaces:**
- Produces (Rust, `src-tauri`):

```rust
// store.rs
pub struct Store { dir: PathBuf }
impl Store { pub fn new(dir: PathBuf) -> Self; pub fn machine(&self) -> MachineConfig; pub fn save_machine(&self, c: &MachineConfig) -> Result<(), String>;
             pub fn presets(&self) -> Vec<Preset>; pub fn save_presets(&self, p: &[Preset]) -> Result<(), String>; }
#[derive(Serialize, Deserialize, Clone)] pub struct Preset { pub name: String, pub settings: MarkSettings }
// device.rs
#[derive(Serialize, Clone)] #[serde(tag = "kind")]
pub enum Activity { Idle, Framing, DryRun, Firing { pass: usize, passes: usize }, Grid }
#[derive(Serialize, Clone)] pub struct DeviceStatus { pub connected: bool, pub activity: Activity, pub watchdog: bool, pub message: Option<String>, pub profile: String }
pub enum Cmd { Connect, Disconnect, Frame(Vec<Vec<Pt>>), StopFrame, DryRun(Vec<Vec<Pt>>), Fire(CompiledJob), OrientTrace, Stop, Quit }
pub struct Device { /* tx, status: Arc<Mutex<DeviceStatus>> */ }
impl Device { pub fn spawn(store: Store, events: impl Fn(DeviceEvent) + Send + 'static, opener: Box<dyn Fn(&MachineConfig) -> Result<Machine, String> + Send>) -> Device;
              pub fn send(&self, c: Cmd) -> Result<(), String>; pub fn status(&self) -> DeviceStatus; }
pub enum DeviceEvent { Status(DeviceStatus), Progress { sent_s: f64, total_s: f64 }, Done { stopped: bool, warnings: Vec<String> }, Error(String) }
// watchdog.rs
pub struct Watchdog { /* Child + stdin */ }
impl Watchdog { pub fn start(exe: &Path, config: &Path) -> Result<Watchdog, String>; pub fn alive(&mut self) -> bool; pub fn bye(self); }
```

Rules the thread enforces: `Fire`/`DryRun` -> refused with `Error` if not connected or watchdog not alive; any new activity first stops framing; `Fire` first calls `machine.check_runs(&pass.runs, &params)` on EVERY pass (refuse the whole job if any fails, before anything fires), then for each `Pass` runs `machine.mark_runs` **`pass.repeat` times** (each repeat is its own armed job; `Firing { pass, passes }` counts repeats: `passes` = sum of `repeat`), with a shared `AtomicBool` stop that `Stop` sets (the Tauri `stop` command sets the flag directly, not via the channel); `Frame(loops)` replaces the current loops (restart `red_trace`); every activity ends with `Done` and `take_warnings()`; a USB error marks `connected = false`. `Quit` -> stop, `shutdown()`, then the thread exits. Tauri commands in `lib.rs`: `connect`, `disconnect`, `device_status`, `frame(loops)`, `stop_frame`, `dry_run(items)`, `fire(items)` (the backend compiles `items` itself with `job_limits()`; the UI never sends a CompiledJob), `orient_trace`, `stop`, `get_machine`, `save_machine`, `get_presets`, `save_presets`; events `device://status`, `device://progress`, `device://done`, `device://error`. The window close is intercepted (`on_window_event` CloseRequested -> `Quit`, wait for the thread, `Watchdog::bye`, then close). The watchdog exe is resolved next to the app exe (`opengalvo-watchdog[.exe]`), started at app start, restarted once if `alive()` turns false.

- [ ] **Step 1: Write the failing tests** (in `device.rs`, with an `opener` returning a `Machine` on a `dbk2jp` test transport that reports unlocked; expose a tiny fake via `#[cfg(test)]` helper that builds `Board::with_transport`)
  - fire without connect -> `Error`; fire with watchdog flag false -> `Error`
  - frame then fire -> framing stops (status Framing -> Idle) before Firing
  - stop during fire -> `Done { stopped: true }`
  - transport starts failing -> status `connected: false`, `Error` event, no panic
  - quit while firing -> shutdown runs (fake log ends with an `arm(0x00)` batch) and the thread exits
- [ ] **Step 2:** fails. **Step 3:** implement. **Step 4:** `cargo test -p opengalvo-app` passes. **Step 5:** commit `feat(app): device thread, config store, watchdog supervision`.

### Task 4: Geometry commands and project files

**Files:**
- Create: `src-tauri/src/geometry.rs`
- Modify: `src-tauri/src/lib.rs`
- Test: `src-tauri/src/geometry.rs` unit tests

**Interfaces:**
- Produces Tauri commands (all `async`, run on a blocking thread):
  - `import_file(path: String, width_mm: f64) -> ItemDto` (PNG/JPG/BMP -> `trace_image`, SVG -> `import_svg`; `width_mm` applies to rasters; SVG keeps its own size)
  - `add_text(text: String, family: String, size_mm: f64) -> ItemDto`; `font_families() -> Vec<String>`
  - `job_limits()` (backend helper, not a command): `Limits { field_mm, offset_mm, arm_overhead_s: profile.arm_overhead_s() }` from the stored `MachineConfig` and its profile.
  - `preview(items: Vec<Item>) -> PreviewDto { runs: Vec<Vec<Pt>>, estimate_s: f64, error: Option<String> }` (compiled with `job_limits()`; hatch/outline runs for drawing; at most 200 000 runs returned, else `error`)
  - `frame_loops(items: Vec<Item>, outline: bool) -> Vec<Vec<Pt>>`
  - `job_summary(items: Vec<Item>) -> JobSummaryDto { passes: Vec<{ power_pct, speed_mm_s, freq_khz, repeat, runs }>, estimate_s, error: Option<String> }` (for the Fire dialog; compiled with `job_limits()`)
  - `grid_items(spec: GridSpec) -> GridDto { items: Vec<Item>, cells: Vec<GridCell> }`
  - `save_project(path: String, project: Project)`, `open_project(path: String) -> Project` where `Project { version: u32 (=1), items: Vec<Item> }` (geometry embedded)
  - `ItemDto` = `Item` with a fresh `id` (uuid-like string from time + counter) and `name` = file stem / text.
- [ ] **Step 1: Write the failing tests**: import a generated PNG and a small SVG string written to a temp dir; preview of a 2 mm square returns 20 runs; project round-trips; unknown extension -> Err naming the supported types; a generated 4000x4000 PNG with a disc imports in < 10 s.
- [ ] **Step 2:** fails. **Step 3:** implement. **Step 4:** pass. **Step 5:** commit `feat(app): import, text, preview, frame loops, projects`.

### Task 5: Canvas editor (Svelte)

**Files:**
- Create: `src/lib/types.ts` (TS mirrors of `Item`, `Shape`, `Transform`, `MarkSettings`, `DeviceStatus`, `Activity`, `Preset`, `MachineConfig`, `GridSpec`), `src/lib/state.svelte.ts` (runes store: `items`, `selectedId`, `machine`, `status`, `presets`), `src/lib/geometry.ts` (pure: `applyTransform`, `itemBBox`, `fieldToScreen`, `screenToField`, `clampIntoField`), `src/lib/Canvas.svelte`, `src/lib/ItemList.svelte`
- Test: `src/lib/geometry.test.ts` (vitest; add `vitest` dev dependency and `npm test`)

**Interfaces:**
- `Canvas.svelte`: SVG view of the field (square, `machine.field_mm`, grid every 10 mm, centre cross, +Y up), every item's outline and (toggle) hatch preview from `preview`; click selects; drag moves; corner handle scales uniformly; rotate handle rotates (snap 15° with Shift); arrow keys nudge 0.1 mm (1 mm with Shift); "Centre" button snaps the selection's bbox centre to (0, 0). Drags are clamped with `clampIntoField`.
- `ItemList.svelte`: list with name, visibility toggle (hidden items are not compiled/framed), delete, duplicate.
- Toolbar actions in `App.svelte`: Open artwork (dialog: png/jpg/jpeg/bmp/svg), Add text (family dropdown from `font_families`, size mm), Open/Save project.
- [ ] **Step 1: Write the failing tests** (`geometry.test.ts`): `applyTransform` matches the Rust convention (scale, rotate CCW, translate; same numbers as engrave-core's `transform_rotates_ccw_then_translates`); `fieldToScreen`/`screenToField` invert each other; `clampIntoField` keeps a bbox inside ±field/2.
- [ ] **Step 2:** fails. **Step 3:** implement components. **Step 4:** `npm test`, `npm run check` pass. **Step 5:** commit `feat(ui): canvas editor, item list, import and text`.

### Task 6: Settings, presets, top bar, fire flow

**Files:**
- Create: `src/lib/SettingsPanel.svelte`, `src/lib/TopBar.svelte`, `src/lib/FireDialog.svelte`, `src/lib/device.ts` (wraps commands + event listeners)
- Modify: `src/App.svelte`

**Interfaces:**
- `SettingsPanel`: for the selected item: power %, speed mm/s, frequency kHz (read-only when the profile range is a single value), passes, fill toggle, pitch mm, angle °, outline toggle; preset dropdown (apply), "Save as preset", "Delete preset". Defaults from `MarkSettings` default.
- `TopBar`: Connect/Disconnect with status dot; watchdog indicator; **Frame** toggle (bbox / outline mode) that calls `frame(loops)` on toggle and re-sends loops 300 ms after any geometry change while active; **Dry run**; **Fire**; **Stop** (always enabled while an activity runs; Esc also stops); progress bar from `device://progress`; estimate from `preview`.
- `FireDialog`: lists each pass (power, speed, passes) and the estimate, warnings from the profile (e.g. "TBK 958M: check the cooling fans before long jobs" when estimate > 60 s), a "Fire" button and Cancel; Fire shows `job_summary(items)` then calls `fire(items)`. Errors and `Done.warnings` show as toasts.
- [ ] **Step 1:** Implement. **Step 2:** `npm run check` and `npm test` pass; `cargo build -p opengalvo-app`. **Step 3:** Manual check with `npm run tauri dev` and no board attached: connect shows a readable error, Fire disabled while disconnected, UI does not hang. Record in the report. **Step 4:** Commit `feat(ui): settings, presets, frame/dry-run/fire/stop flow`.

### Task 7: Machine settings, calibration wizard, test grid dialog

**Files:**
- Create: `src/lib/MachineDialog.svelte`, `src/lib/CalibrateWizard.svelte`, `src/lib/GridDialog.svelte`, `src/lib/calibrate.ts` (+ `src/lib/calibrate.test.ts`)
- Modify: `src-tauri/src/device.rs` (Cmd `OrientTrace` -> red trace of the orient square in raw counts), `src-tauri/src/lib.rs`

**Interfaces:**
- `MachineDialog`: field mm, swap XY, negate X/Y, offset X/Y mm, red port, profile (`tbk-dpss` / `fiber`, showing "unverified" for fiber); Save -> `save_machine`, device reconnects with the new config.
- `calibrate.ts`: `calibrate(measuredMm: number, xArm: Dir, yArm: Dir): { field_mm, swap_xy, negate_x, negate_y }` — exact port of `prototype/tbk/tbk.py::cmd_calibrate` (orient half = `0x2000` counts, `field_mm = round(measured * 65536 / 0x4000, 3)`; `Dir = 'right'|'left'|'back'|'front'`; x_arm right/left -> no swap, negate_x = x_arm == 'left', negate_y = y_arm == 'front'; else swap_xy, negate_x = y_arm == 'left', negate_y = x_arm == 'front').
- `CalibrateWizard`: step 1 "Trace" (device `OrientTrace` for 20 s via `machine.red_trace_counts(loops, 200, stop)`: square of ±0x2000 counts around 0x8000 + long arm toward board +X, short arm toward +Y, ignoring field settings), step 2 enter measured side + where each arm points, step 3 shows the result and saves it.
- `GridDialog`: powers, speeds (comma lists), cell mm, pitch, centre; shows the legend table; "Frame grid", "Fire grid" (same confirm dialog; the grid items are fired as a job, not added to the canvas).
- [ ] **Step 1: Write the failing tests** (`calibrate.test.ts`): the owner's real result `calibrate(52, 'back', 'right')` == `{ field_mm: 208, swap_xy: true, negate_x: false, negate_y: false }`; `('right','back')` -> no swap, no negation; `('left','front')` -> negate both.
- [ ] **Step 2:** fails. **Step 3:** implement. **Step 4:** `npm test`, `npm run check`, `cargo test -p opengalvo-app` pass. **Step 5:** commit `feat(ui): machine settings, calibration wizard, test grid`.

### Task 8: Packaging, docs, app checklist

**Files:**
- Modify: `src-tauri/tauri.conf.json` (`bundle.externalBin: ["binaries/opengalvo-watchdog"]`), `package.json` (script `build:watchdog` that runs `cargo build -p watchdog --release` and copies the exe to `src-tauri/binaries/opengalvo-watchdog-<target-triple>.exe`; `beforeBuildCommand` = `npm run build:watchdog && npm run build`; `beforeDevCommand` = `npm run build:watchdog && npm run dev`), `README.md` (install, Zadig, first run, calibration, the app workflow), `docs/hardware-smoke-test.md` (add an "App" section: connect, frame + slide part, dry run, grid on black card, Stop, **kill test with watchdog**: kill OpenGalvo in Task Manager mid-job, supply current back to idle within ~2 s, `watchdog.log` shows the shutdown)
- [ ] **Step 1:** Implement; `.gitignore` `src-tauri/binaries/`.
- [ ] **Step 2:** `npm run tauri build` produces an NSIS/MSI installer under `target/release/bundle/` and the installed app finds the watchdog next to its exe. Record paths in the report.
- [ ] **Step 3:** Commit `build: bundle the watchdog, installer, docs`.
