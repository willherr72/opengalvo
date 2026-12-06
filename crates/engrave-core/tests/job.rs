use engrave_core::*;
use std::time::Instant;

fn sq(w: f64) -> Shape {
    let h = w / 2.0;
    Shape { closed: vec![vec![(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)]], open: vec![] }
}
fn item(id: &str, shape: Shape, t: Transform, s: MarkSettings) -> Item {
    Item { id: id.into(), name: id.into(), shape, transform: t, settings: s }
}
fn lim() -> Limits {
    Limits { field_mm: 208.0, arm_overhead_s: 2.2, offset_mm: (0.0, 0.0) }
}
fn st(pitch: f64) -> MarkSettings {
    MarkSettings { pitch_mm: pitch, ..Default::default() }
}

#[test]
fn square_fill_compiles_to_one_pass() {
    let j = compile(&[item("a", sq(2.0), Transform::default(), st(0.1))], &lim()).unwrap();
    assert_eq!(j.passes.len(), 1);
    assert_eq!(j.passes[0].runs.len(), 20);
}

#[test]
fn outline_adds_ring_runs() {
    let s = MarkSettings { outline: true, ..st(0.1) };
    let j = compile(&[item("a", sq(2.0), Transform::default(), s)], &lim()).unwrap();
    assert_eq!(j.passes[0].runs.len(), 21);
}

#[test]
fn same_settings_merge_different_split() {
    let a = st(0.1);
    let b = MarkSettings { power_pct: 80.0, ..st(0.1) };
    let items = [
        item("1", sq(2.0), Transform::default(), a.clone()),
        item("2", sq(2.0), Transform { x: 10.0, ..Default::default() }, b.clone()),
        item("3", sq(2.0), Transform { x: -10.0, ..Default::default() }, a.clone()),
    ];
    let j = compile(&items, &lim()).unwrap();
    assert_eq!(j.passes.len(), 2);
    assert_eq!(j.passes[0].runs.len(), 40);
    let b2 = MarkSettings { passes: 2, ..b };
    let items = [items[0].clone(), item("2", sq(2.0), Transform { x: 10.0, ..Default::default() }, b2)];
    let j = compile(&items, &lim()).unwrap();
    // One Pass per settings group; passes: 2 is a repeat, not a copy of the runs.
    assert_eq!(j.passes.len(), 2);
    assert_eq!((j.passes[0].repeat, j.passes[1].repeat), (1, 2));
    assert_eq!(j.passes[1].settings.passes, 2);
    assert_eq!(j.passes[1].runs.len(), 20);
    assert!((j.lit_mm - (20.0 * 2.0 + 20.0 * 2.0 * 2.0)).abs() < 1e-6, "{}", j.lit_mm);
}

#[test]
fn outside_field_refused_after_rotation() {
    let rect = |w: f64, h: f64| Shape {
        closed: vec![vec![(-w / 2.0, -h / 2.0), (w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0), (-w / 2.0, -h / 2.0)]],
        open: vec![],
    };
    let ok = item("r", rect(100.0, 10.0), Transform { x: 50.0, ..Default::default() }, st(1.0));
    assert!(compile(&[ok], &lim()).is_ok());
    let bad = item("r", rect(100.0, 10.0), Transform { x: 90.0, ..Default::default() }, st(1.0));
    assert!(compile(&[bad], &lim()).is_err());
    let rot = item("r", rect(200.0, 200.0), Transform { rot_deg: 45.0, ..Default::default() }, st(1.0));
    assert!(compile(&[rot], &lim()).is_err());
    let unrot = item("r", rect(200.0, 200.0), Transform::default(), st(1.0));
    assert!(compile(&[unrot], &lim()).is_ok());
}

#[test]
fn bad_settings_refused() {
    let base = || item("a", sq(2.0), Transform::default(), st(0.1));
    let mut v = vec![];
    let mut i = base();
    i.settings.pitch_mm = 0.0;
    v.push(i);
    let mut i = base();
    i.settings.speed_mm_s = 0.0;
    v.push(i);
    let mut i = base();
    i.settings.passes = 0;
    v.push(i);
    let mut i = base();
    i.settings.power_pct = 120.0;
    v.push(i);
    let mut i = base();
    i.settings.freq_khz = 0.0;
    v.push(i);
    let mut i = base();
    i.transform.x = f64::NAN;
    v.push(i);
    for i in v {
        assert!(compile(&[i], &lim()).is_err());
    }
    assert!(compile(&[], &lim()).is_err());
    let mut ok = base();
    ok.settings.power_pct = 100.0;
    assert!(compile(&[ok], &lim()).is_ok());
    let none = MarkSettings { fill: false, outline: false, ..st(0.1) };
    let e = compile(&[item("a", sq(2.0), Transform::default(), none)], &lim()).unwrap_err();
    assert!(e.contains("nothing to mark"));
}

#[test]
fn huge_hatch_refused_quickly() {
    let t = Instant::now();
    let e = compile(&[item("a", sq(200.0), Transform::default(), st(0.0001))], &lim()).unwrap_err();
    assert!(e.contains("too many"), "{e}");
    assert!(t.elapsed().as_secs_f64() < 1.0);
}

#[test]
fn long_legs_split() {
    let s = MarkSettings { speed_mm_s: 100.0, ..st(1.0) };
    let j = compile(&[item("a", sq(40.0), Transform::default(), s)], &lim()).unwrap();
    for r in &j.passes[0].runs {
        for w in r.windows(2) {
            assert!((w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) <= 6.0 + 1e-9);
        }
    }
}

#[test]
fn estimate_matches_formula() {
    let shape = Shape { closed: vec![], open: vec![vec![(0.0, 0.0), (10.0, 0.0)]] };
    let s = MarkSettings { speed_mm_s: 100.0, fill: false, outline: true, ..Default::default() };
    let j = compile(&[item("a", shape.clone(), Transform::default(), s.clone())], &lim()).unwrap();
    // Per pass: 10 mm / 100 mm/s = 0.1 s lit
    //   + 1 run x (600 us jump vector + 300 us jump delay) = 0.0009 s
    //   + 1 run end x 100 us dwell = 0.0001 s
    //   + arm overhead 2.2 s + 0.3 s drain  => 2.601 s
    assert!((j.estimate_s - 2.601).abs() < 1e-9, "{}", j.estimate_s);
    assert!((j.lit_mm - 10.0).abs() < 1e-9);
    // Three passes: one Pass with repeat 3, estimate and lit length times 3.
    let s3 = MarkSettings { passes: 3, ..s };
    let j = compile(&[item("a", shape, Transform::default(), s3)], &lim()).unwrap();
    assert_eq!(j.passes.len(), 1);
    assert_eq!(j.passes[0].repeat, 3);
    assert!((j.estimate_s - 3.0 * 2.601).abs() < 1e-9, "{}", j.estimate_s);
    assert!((j.lit_mm - 30.0).abs() < 1e-9);
}

#[test]
fn frame_bbox_is_one_rectangle() {
    let items = [
        item("1", sq(2.0), Transform { x: -5.0, ..Default::default() }, st(0.1)),
        item("2", sq(2.0), Transform { x: 5.0, y: 3.0, ..Default::default() }, st(0.1)),
    ];
    let l = frame_loops(&items, FrameMode::BBox);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].len(), 5);
    assert_eq!(l[0][0], l[0][4]);
    assert_eq!(l[0][0], (-6.0, -1.0));
    assert_eq!(l[0][2], (6.0, 4.0));
    assert_eq!(frame_loops(&items, FrameMode::Outline).len(), 2);
}

#[test]
fn open_lines_kept_with_filled_shape() {
    let mut shape = sq(2.0);
    shape.open.push(vec![(5.0, 0.0), (8.0, 0.0)]);
    let j = compile(&[item("a", shape, Transform::default(), st(0.1))], &lim()).unwrap();
    assert!(j.passes[0].runs.iter().any(|r| r.first() == Some(&(5.0, 0.0)) || r.last() == Some(&(5.0, 0.0))));
    assert_eq!(j.passes[0].runs.len(), 21);
}

#[test]
fn large_hatch_is_fast_and_cap_trips_early() {
    let t = Instant::now();
    let j = compile(&[item("a", sq(150.0), Transform::default(), st(0.001))], &lim()).unwrap();
    assert!(j.passes[0].runs.len() > 100_000);
    assert!(t.elapsed().as_secs_f64() < 5.0);
    let t = Instant::now();
    // many runs per line (comb of thin teeth) over the cap
    let mut ring = vec![(-100.0, -100.0)];
    for k in 0..2000 {
        let x = -100.0 + k as f64 * 0.1;
        ring.extend([(x, 100.0), (x + 0.05, 100.0), (x + 0.05, -99.0), (x + 0.1, -99.0)]);
    }
    ring.extend([(100.0, -100.0), (-100.0, -100.0)]);
    let shape = Shape { closed: vec![ring], open: vec![] };
    let e = compile(&[item("a", shape, Transform::default(), st(0.01))], &lim()).unwrap_err();
    assert!(e.contains("too many"), "{e}");
    assert!(t.elapsed().as_secs_f64() < 1.0);
}

#[test]
fn limits_scale_passes_validated() {
    let it = || item("a", sq(2.0), Transform::default(), st(0.1));
    assert!(compile(&[it()], &Limits { field_mm: 0.0, ..lim() }).is_err());
    assert!(compile(&[it()], &Limits { arm_overhead_s: -1.0, ..lim() }).is_err());
    assert!(compile(&[it()], &Limits { offset_mm: (f64::NAN, 0.0), ..lim() }).is_err());
    let mut i = it();
    i.transform.scale = 0.0;
    assert!(compile(&[i], &lim()).is_err());
    let mut i = it();
    i.settings.passes = 1001;
    assert!(compile(&[i], &lim()).is_err());
}

#[test]
fn field_window_follows_the_offset() {
    let at = |x: f64| item("a", sq(2.0), Transform { x, ..Default::default() }, st(0.1));
    let off = Limits { offset_mm: (100.0, 0.0), ..lim() };
    // Default offset: the window is -104..104 around (0, 0).
    assert!(compile(&[at(150.0)], &lim()).is_err());
    assert!(compile(&[at(-90.0)], &lim()).is_ok());
    // Offset (100, 0): the window is -4..204 in x, as the driver checks it.
    assert!(compile(&[at(150.0)], &off).is_ok());
    let e = compile(&[at(-90.0)], &off).unwrap_err();
    assert!(e.contains("outside"), "{e}");
    assert!(compile(&[at(203.0)], &off).is_ok());
    assert!(compile(&[at(203.5)], &off).is_err());
}

#[test]
fn plan3_types_round_trip_through_serde() {
    let j = compile(&[item("a", sq(2.0), Transform::default(), st(0.5))], &lim()).unwrap();
    let back: CompiledJob = serde_json::from_str(&serde_json::to_string(&j).unwrap()).unwrap();
    assert_eq!(back.passes.len(), 1);
    assert_eq!(back.passes[0].runs, j.passes[0].runs);
    assert_eq!(back.passes[0].repeat, 1);
    assert_eq!(back.bbox, j.bbox);
    let l: Limits = serde_json::from_str(r#"{"field_mm": 110.0, "arm_overhead_s": 0.0}"#).unwrap();
    assert_eq!(l.offset_mm, (0.0, 0.0), "offset defaults to the field centre");
    let g: GridSpec = serde_json::from_str(r#"{"cell_mm": 5.0}"#).unwrap();
    assert_eq!(g, GridSpec { cell_mm: 5.0, ..GridSpec::default() });
    let (_, cells) = test_grid(&g).unwrap();
    let back: Vec<GridCell> = serde_json::from_str(&serde_json::to_string(&cells).unwrap()).unwrap();
    assert_eq!(back, cells);
    // Saved items missing fields (older or newer files) still load.
    let it: Item = serde_json::from_str(r#"{"id": "x", "settings": {"power_pct": 70.0}}"#).unwrap();
    assert_eq!(it.id, "x");
    assert!(it.name.is_empty() && it.shape.is_empty());
    assert_eq!(it.transform, Transform::default());
    assert_eq!(it.settings, MarkSettings { power_pct: 70.0, ..Default::default() });
}
