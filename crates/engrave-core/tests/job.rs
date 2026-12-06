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
    Limits { field_mm: 208.0, arm_overhead_s: 2.2 }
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
    assert_eq!(j.passes.len(), 3);
    assert_eq!(j.passes[1].settings, j.passes[2].settings);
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
    let j = compile(&[item("a", shape, Transform::default(), s)], &lim()).unwrap();
    assert!((j.estimate_s - 2.6001).abs() < 1e-6, "{}", j.estimate_s);
    assert!((j.lit_mm - 10.0).abs() < 1e-9);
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
    assert!(compile(&[it()], &Limits { field_mm: 0.0, arm_overhead_s: 0.0 }).is_err());
    assert!(compile(&[it()], &Limits { field_mm: 208.0, arm_overhead_s: -1.0 }).is_err());
    let mut i = it();
    i.transform.scale = 0.0;
    assert!(compile(&[i], &lim()).is_err());
    let mut i = it();
    i.settings.passes = 1001;
    assert!(compile(&[i], &lim()).is_err());
}
