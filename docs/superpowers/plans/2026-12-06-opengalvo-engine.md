# OpenGalvo Engine (Plan 2 of 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A pure-Rust engine crate that turns images, SVG and text into laser jobs (outlines + hatch fill, in mm), plus the two driver additions the app needs (multi-run marking with progress, and the vector-length limit).

**Architecture:** New crate `crates/engrave-core`, no USB: import (raster trace ported from `prototype/tbk/artwork.py`, SVG/text via `usvg`), geometry (transforms, RDP, hatch, long-leg split, ordering), job compile (items + settings -> passes of lit runs, field check, time estimate) and the test-grid generator. `crates/dbk2jp` gains `Machine::mark_runs` (several lit polylines in one armed job) and a progress callback. Plan 3 (Tauri app) consumes both.

**Tech Stack:** Rust 2021, `image` 0.25, `imageproc` 0.25, `usvg` (latest 0.4x, with its `fontdb` system fonts), `serde`.

**Spec:** `docs/superpowers/specs/2026-12-06-opengalvo-design.md` (Architecture: `crates/engrave-core`; Goals: import, settings, test grid). Plan 1 (driver) is merged.

## Global Constraints

- Units: millimetres, +X right, +Y away from the operator ("up" on screen). Field centre = (0, 0).
- Raster trace defaults match the prototype: corner-colour background, ink = max-channel distance from it, upscale **8x** bicubic, Gaussian blur sigma **0.6 x 8 / 2**, contour level **0.1**, min contour area **4 px x 8 x 8**, RDP tolerance **0.005 mm**, result scaled so the ink's width = requested width, centred on (0, 0), +Y up.
- Hatch: even-odd scanline, serpentine, first line at `ymin + pitch/2`, segments shorter than 1e-4 mm dropped (prototype `hatch`).
- One board vector may last at most **65 535 us**; the engine splits any lit leg longer than `speed_mm_s * 0.060` mm into equal pieces (keeps a 8 % margin).
- Estimates: lit time = length / speed; each jump costs **300 us** + its travel at **600 mm/s**; each lit run ends with a **100 us** dwell; each pass of an arming profile adds **2.2 s** (arm + disarm); plus **0.3 s** drain per pass.
- SVG: user units at **96 DPI** (1 px = 25.4/96 mm) unless the document gives absolute units; curves flattened to within **0.01 mm**.
- All geometry outside the field (|x| or |y| > field_mm / 2) is refused by `compile`, never clamped. Non-finite numbers are refused.
- No new runtime dependency on Python. Tests generate their own fixtures (no third-party artwork in the repo).
- `cargo` is in `$HOME/.cargo/bin`; workspace root `Cargo.toml` already has `members = ["crates/*"]`.

## Review Focus

1. A PNG with transparency (alpha) on a transparent background: corners are transparent, ink must still be found. Test in Task 3 (composite onto white before tracing).
2. An image with no ink (blank) or ink touching the border: blank -> clear `Err("no artwork found …")`; border ink still yields closed contours (padding). Test in Task 3.
3. An SVG with only strokes (no fill): must produce open outline runs, not an empty item. Test in Task 4.
4. Huge or tiny settings: pitch <= 0, speed <= 0, passes = 0, or a hatch of more than 2 000 000 segments must be refused with a message, not hang. Test in Task 5.
5. Rotated item partly outside the field after rotation (bbox inside before rotation): refused. Test in Task 5.

---

### Task 1: Driver: `mark_runs` and progress

**Files:**
- Modify: `crates/dbk2jp/src/machine.rs`, `crates/dbk2jp/src/lib.rs`
- Test: `crates/dbk2jp/tests/machine.rs`

**Interfaces:**
- Produces (crate `dbk2jp`):

```rust
pub const MAX_VECTOR_US: u32 = 65_535;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkProgress { pub sent_s: f64, pub total_s: f64 }   // vector time queued so far / whole job
impl Machine {
    /// Several lit polylines in ONE armed job: jump between runs, each run lit end to end.
    pub fn mark_runs(&mut self, runs_mm: &[Vec<(f64, f64)>], p: &MarkParams, stop: &AtomicBool) -> Result<MarkReport, String>;
    pub fn set_progress(&mut self, cb: Option<Box<dyn FnMut(MarkProgress) + Send>>);
}
```

`mark_segments` and `mark_path` keep their signatures and become thin wrappers over the same `Work` streaming (`Work::Runs`). Validation is shared: every run has >= 2 points, all finite, inside the field, every leg within `check_legs`; the Ruling-F checks; then arm -> header -> paced streaming (chunks never split a run's internal joins: use `PathOpts::chained` for continuation chunks, a jump only at run starts) -> drain -> laser_off -> disarm, with the existing stop handling. Progress is called after each chunk is queued.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn mark_runs_jumps_only_between_runs() {
    // runs: 3 polylines of 4 points; expect exactly 2 x 0x0241 between the first and last 0x0243,
    // 9 lit 0x0243, and the run-end delay (p4 = 100) on exactly 3 vectors (last of each run)
}
#[test] fn mark_runs_refuses_bad_runs_before_any_write() { /* a run with 1 point; a NaN; a point at (150, 0): Err, log unchanged */ }
#[test] fn progress_reaches_total() { /* set_progress collecting events; last event sent_s == total_s (within 1e-6), monotonic */ }
#[test] fn segments_and_path_still_match() { /* existing mark_segments / mark_path tests keep passing unchanged */ }
```

- [ ] **Step 2:** `cargo test -p dbk2jp --test machine` fails.
- [ ] **Step 3:** Implement; keep one shared streaming routine.
- [ ] **Step 4:** `cargo test -p dbk2jp` passes, warning-free.
- [ ] **Step 5:** Commit `feat(dbk2jp): mark_runs (multi-polyline job) and progress callback`.

### Task 2: `engrave-core` geometry and hatch

**Files:**
- Create: `crates/engrave-core/Cargo.toml` (`name = "engrave-core"`, MIT), `src/lib.rs`, `src/geom.rs`, `src/fill.rs`
- Test: `crates/engrave-core/tests/geom.rs`

**Interfaces:**
- Produces:

```rust
// geom.rs
pub type Pt = (f64, f64);
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape { pub closed: Vec<Vec<Pt>>, pub open: Vec<Vec<Pt>> }   // closed rings repeat first point last
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform { pub x: f64, pub y: f64, pub scale: f64, pub rot_deg: f64 }   // scale about origin, rotate (CCW, +Y up), then translate
impl Default for Transform  // 0, 0, 1, 0
pub struct BBox { pub x0: f64, pub y0: f64, pub x1: f64, pub y1: f64 }
impl Shape { pub fn bbox(&self) -> Option<BBox>; pub fn transformed(&self, t: &Transform) -> Shape; pub fn is_empty(&self) -> bool; }
pub fn rdp_closed(ring: &[Pt], tol: f64) -> Vec<Pt>;          // port of artwork.simplify
pub fn split_long(run: &[Pt], max_leg_mm: f64) -> Vec<Pt>;    // inserts points so no leg exceeds max_leg_mm
// fill.rs
pub fn hatch(rings: &[Vec<Pt>], pitch_mm: f64, angle_deg: f64) -> Vec<(Pt, Pt)>;   // port of artwork.hatch, serpentine
pub fn order_runs(runs: Vec<Vec<Pt>>, start: Pt) -> Vec<Vec<Pt>>;                    // greedy nearest-neighbour, may reverse a run
```

- [ ] **Step 1: Write the failing tests** (`tests/geom.rs`)

```rust
fn square(s: f64) -> Vec<Pt> { vec![(0.,0.),(s,0.),(s,s),(0.,s),(0.,0.)] }
#[test] fn hatch_square_line_count_and_serpentine() {
    let h = hatch(&[square(2.0)], 0.1, 0.0);
    assert_eq!(h.len(), 20);
    assert!(h[0].0 .0 < h[0].1 .0 && h[1].0 .0 > h[1].1 .0);        // alternating direction
    assert!((h[0].0 .1 - 0.05).abs() < 1e-9);                      // first line at ymin + pitch/2
}
#[test] fn hatch_even_odd_leaves_holes() {                         // 4 mm square with 2 mm square hole centred
    let outer = square(4.0); let inner: Vec<Pt> = square(2.0).iter().map(|p| (p.0 + 1.0, p.1 + 1.0)).collect();
    let h = hatch(&[outer, inner], 0.1, 0.0);
    let through_hole = h.iter().filter(|s| (s.0 .1 - 2.05).abs() < 1e-9).count();
    assert_eq!(through_hole, 2);
}
#[test] fn hatch_angle_90_is_vertical() { let h = hatch(&[square(2.0)], 0.1, 90.0); assert!(h.iter().all(|s| (s.0 .0 - s.1 .0).abs() < 1e-9)); }
#[test] fn split_long_caps_legs() { let r = split_long(&[(0.,0.),(10.,0.)], 3.0); assert_eq!(r.len(), 5); assert!(r.windows(2).all(|w| (w[1].0 - w[0].0) <= 3.0 + 1e-9)); }
#[test] fn transform_rotates_ccw_then_translates() { let t = Transform { x: 1.0, y: 0.0, scale: 2.0, rot_deg: 90.0 }; let s = Shape { closed: vec![], open: vec![vec![(1.0, 0.0), (0.0, 0.0)]] }.transformed(&t); let p = s.open[0][0]; assert!((p.0 - 1.0).abs() < 1e-9 && (p.1 - 2.0).abs() < 1e-9); }
#[test] fn rdp_keeps_ring_closed() { let r = rdp_closed(&square(1.0), 0.005); assert_eq!(r.first(), r.last()); assert_eq!(r.len(), 5); }
#[test] fn order_runs_starts_nearest() { let o = order_runs(vec![vec![(10.,0.),(11.,0.)], vec![(0.,0.),(1.,0.)]], (0.,0.)); assert_eq!(o[0][0], (0.,0.)); }
```

- [ ] **Step 2:** `cargo test -p engrave-core` fails.
- [ ] **Step 3:** Implement. `hatch` rotates all rings by `-angle`, scans, then rotates segments back (as the prototype).
- [ ] **Step 4:** Tests pass, warning-free.
- [ ] **Step 5:** Commit `feat(engrave-core): geometry, RDP, hatch fill, long-leg split, ordering`.

### Task 3: Raster import (image tracing)

**Files:**
- Create: `crates/engrave-core/src/raster.rs`
- Test: `crates/engrave-core/tests/raster.rs`

**Interfaces:**
- Produces: `pub struct TraceOpts { pub width_mm: f64, pub level: f64 }` (Default: 20.0, 0.1); `pub fn trace_image(bytes: &[u8], o: &TraceOpts) -> Result<Shape, String>` — closed rings only, centred on (0, 0), +Y up, ink width = `width_mm`.

- [ ] **Step 1: Write the failing tests** (fixtures generated in-test with `image`: draw into an `RgbaImage`, encode PNG to `Vec<u8>`)

```rust
#[test] fn black_disc_on_white() { /* 200x120 white, black disc r=40 at (100,60) -> 1 ring, bbox width 20 +/- 0.2 mm, centre within 0.1 of (0,0) */ }
#[test] fn white_disc_on_black() { /* inverted colours -> same result (background from corners) */ }
#[test] fn ring_gives_two_contours() { /* annulus r 40/25 -> 2 rings; hatch of them leaves the hole (no segment crosses the centre) */ }
#[test] fn transparent_background() { /* fully transparent canvas, opaque black disc -> 1 ring */ }
#[test] fn ink_touching_border_still_closed() { /* black rectangle covering x 0..100 of a 200x120 image -> rings closed (first == last) */ }
#[test] fn blank_image_errors() { assert!(trace_image(&white_png(50, 50), &TraceOpts::default()).unwrap_err().contains("no artwork")); }
#[test] fn y_is_up() { /* disc drawn in the TOP half of the image -> traced bbox centre y > 0 relative to a second disc in the bottom half */ }
```

- [ ] **Step 2:** `cargo test -p engrave-core --test raster` fails.
- [ ] **Step 3:** Implement as a port of `prototype/tbk/artwork.py::load_mask_field` + `trace` with the Global Constraints values. Composite RGBA onto white first. Contours: sub-pixel marching squares on the float field at `level` (implement in `raster.rs`; the field is padded by 2 px so all contours close). Drop rings with < 4 points or area < `4 * 8 * 8` px². Scale/centre from the ink bounding box (pixels where field > level). Then `rdp_closed(.., 0.005)`.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** Commit `feat(engrave-core): raster tracing ported from the prototype`.

### Task 4: SVG and text import

**Files:**
- Create: `crates/engrave-core/src/vector.rs`
- Test: `crates/engrave-core/tests/vector.rs`

**Interfaces:**
- Produces: `pub fn import_svg(data: &[u8], fonts: &Fonts) -> Result<Shape, String>` (mm, centred on (0, 0), +Y up, filled paths -> `closed`, stroke-only paths -> `open`); `pub struct Fonts` wrapping `usvg::fontdb::Database` with `Fonts::system() -> Fonts` (loads system fonts once) and `Fonts::families(&self) -> Vec<String>` (sorted, deduped); `pub fn text_shape(text: &str, family: &str, size_mm: f64, fonts: &Fonts) -> Result<Shape, String>` (builds an SVG `<text>` in mm units and imports it; multi-line on `\n`).

- [ ] **Step 1: Write the failing tests**

```rust
const RECT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="5mm" viewBox="0 0 100 50"><rect width="100" height="50"/></svg>"#;
#[test] fn rect_in_mm() { let s = import_svg(RECT.as_bytes(), &Fonts::system()).unwrap(); let b = s.bbox().unwrap(); assert!((b.x1 - b.x0 - 10.0).abs() < 1e-6 && (b.y1 - b.y0 - 5.0).abs() < 1e-6); assert_eq!(s.closed.len(), 1); }
#[test] fn px_units_are_96_dpi() { /* width="96" height="96" no units, rect full size -> 25.4 mm square */ }
#[test] fn circle_is_flattened_finely() { /* r=10mm circle -> one ring, every vertex within 0.01 mm of radius 10 */ }
#[test] fn stroke_only_path_is_open() { /* <path d="M0 0 L10 0" stroke="black" fill="none"/> -> open.len() == 1, closed empty */ }
#[test] fn transforms_applied() { /* <g transform="translate(..) rotate(90)"> rect -> bbox swapped dims */ }
#[test] fn text_makes_geometry() { let f = Fonts::system(); let fam = f.families().into_iter().next().expect("a system font"); let s = text_shape("Hi", &fam, 5.0, &f).unwrap(); assert!(!s.is_empty()); let b = s.bbox().unwrap(); assert!(b.y1 - b.y0 > 2.0 && b.y1 - b.y0 < 6.0); }
#[test] fn bad_svg_errors() { assert!(import_svg(b"<svg", &Fonts::system()).is_err()); }
```

- [ ] **Step 2:** fails. **Step 3:** implement with `usvg` (parse with `Options` carrying the fontdb; walk the tree; flatten each path's segments with absolute transform to 0.01 mm; SVG y-down -> negate y; centre on bbox). **Step 4:** pass. **Step 5:** commit `feat(engrave-core): SVG and text import via usvg`.

### Task 5: Job compile and estimates

**Files:**
- Create: `crates/engrave-core/src/job.rs`
- Test: `crates/engrave-core/tests/job.rs`

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarkSettings { pub power_pct: f64, pub speed_mm_s: f64, pub freq_khz: f64, pub passes: u32,
                          pub fill: bool, pub pitch_mm: f64, pub angle_deg: f64, pub outline: bool }
impl Default for MarkSettings   // 40, 500, 30, 1, true, 0.05, 0, false
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item { pub id: String, pub name: String, pub shape: Shape, pub transform: Transform, pub settings: MarkSettings }
pub struct Pass { pub settings: MarkSettings, pub runs: Vec<Vec<Pt>> }   // one armed job each
pub struct CompiledJob { pub passes: Vec<Pass>, pub estimate_s: f64, pub lit_mm: f64, pub bbox: Option<BBox> }
pub struct Limits { pub field_mm: f64, pub arm_overhead_s: f64 }          // arm_overhead_s 2.2 for tbk-dpss, 0 for fiber
pub fn compile(items: &[Item], lim: &Limits) -> Result<CompiledJob, String>;
pub enum FrameMode { BBox, Outline }
pub fn frame_loops(items: &[Item], mode: FrameMode) -> Vec<Vec<Pt>>;     // closed loops for the red trace (bbox rectangle per job, or every ring/open run)
```

`compile`: per item -> transformed shape; runs = hatch segments as 2-point runs (if `fill`, closed rings only) + rings/open polylines (if `outline`, or always for `open` paths when `fill` has nothing to fill); split every run with `split_long(.., speed * 0.060)`; `order_runs` from the previous run's end; items with identical settings merge into one pass (in item order); each pass repeated `passes` times as separate `Pass` entries. Refusals (`Err` with a readable message): empty item list or nothing to mark, any coordinate outside ±field/2, non-finite, pitch <= 0, speed <= 0, passes == 0, power outside 0..=100, more than 2 000 000 runs.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn square_fill_compiles_to_one_pass() { /* 2 mm square, pitch 0.1 -> 1 pass, 20 runs */ }
#[test] fn outline_adds_ring_runs() { /* fill+outline -> 21 runs */ }
#[test] fn same_settings_merge_different_split() { /* 3 items, two share settings -> 2 passes; passes=2 on one -> it appears twice */ }
#[test] fn outside_field_refused_after_rotation() { /* 100 x 10 mm rect at x=90 rotated 0 ok in field 208? x1=140 -> Err; and a 150 mm long rect rotated 45° at origin -> Err though unrotated bbox fits */ }
#[test] fn bad_settings_refused() { /* pitch 0, speed 0, passes 0, power 120, NaN transform -> each Err */ }
#[test] fn huge_hatch_refused_quickly() { /* 200 x 200 mm square, pitch 0.0001 -> Err containing "too many" in < 1 s */ }
#[test] fn long_legs_split() { /* 40 mm hatch line at 100 mm/s -> every leg <= 6 mm */ }
#[test] fn estimate_matches_formula() { /* 1 run of 10 mm at 100 mm/s, no jumps: 0.1 + 0.0001 + 0.3 + 2.2 = 2.6001 s +/- 1e-6 with arm_overhead 2.2 */ }
#[test] fn frame_bbox_is_one_rectangle() { /* two items -> 1 closed loop of 5 points around both */ }
```

- [ ] **Step 2:** fails. **Step 3:** implement (estimate per Global Constraints; count runs before building segments so the cap trips early). **Step 4:** pass. **Step 5:** commit `feat(engrave-core): job compile, merging, refusals, estimates`.

### Task 6: Test-grid generator

**Files:**
- Create: `crates/engrave-core/src/grid.rs`
- Test: `crates/engrave-core/tests/grid.rs`

**Interfaces:**
- Produces: `pub struct GridSpec { pub powers: Vec<f64>, pub speeds: Vec<f64>, pub cell_mm: f64, pub pitch_mm: f64, pub freq_khz: f64, pub centre: Pt }` (Default: [20,40,60,80], [300,600,1000,2000], 3.0, 0.05, 30.0, (0,0)); `pub struct GridCell { pub power_pct: f64, pub speed_mm_s: f64, pub centre: Pt }`; `pub fn test_grid(spec: &GridSpec) -> Result<(Vec<Item>, Vec<GridCell>), String>` — one filled square item per cell (rows = powers top to bottom, columns = speeds left to right, gap = cell/2, grid centred on `spec.centre`) plus one orientation-mark item (a line under the bottom-left cell, `open` run, max power, min speed). Layout identical to `prototype/tbk/tbk.py::cmd_grid`.

- [ ] **Step 1: Write the failing tests**: 4x4 default -> 17 items, 16 cells; first cell (top-left) has the first power and first speed and the largest y; cell centres spaced 4.5 mm; empty powers -> Err; the whole grid compiles with `compile` into 16 + 1 passes (all settings differ) inside a 208 mm field.
- [ ] **Step 2:** fails. **Step 3:** implement. **Step 4:** pass; also run `cargo test --workspace` once. **Step 5:** commit `feat(engrave-core): power x speed test grid`.
