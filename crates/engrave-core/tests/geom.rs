use engrave_core::{hatch, order_runs, rdp_closed, split_long, Pt, Shape, Transform};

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

fn hatch_reference(rings: &[Vec<Pt>], pitch: f64, angle: f64) -> Vec<(Pt, Pt)> {
    let (s, c) = angle.to_radians().sin_cos();
    let fwd = |p: &Pt| (p.0 * c + p.1 * s, -p.0 * s + p.1 * c);
    let back = |p: Pt| (p.0 * c - p.1 * s, p.0 * s + p.1 * c);
    let mut edges = vec![];
    for r in rings {
        let rp: Vec<Pt> = r.iter().map(fwd).collect();
        for w in rp.windows(2) {
            edges.push((w[0].0, w[0].1, w[1].0, w[1].1));
        }
    }
    let ymin = edges.iter().fold(f64::INFINITY, |a, e| a.min(e.1).min(e.3));
    let ymax = edges.iter().fold(f64::NEG_INFINITY, |a, e| a.max(e.1).max(e.3));
    let mut out = vec![];
    let mut flip = false;
    let mut i = 0usize;
    loop {
        let y = ymin + pitch * (i as f64 + 0.5);
        i += 1;
        if y >= ymax { break; }
        let mut xs: Vec<f64> = edges.iter().filter(|e| e.1.min(e.3) <= y && e.1.max(e.3) > y)
            .map(|e| e.0 + (y - e.1) / (e.3 - e.1) * (e.2 - e.0)).collect();
        if xs.is_empty() { continue; }
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut row: Vec<(Pt, Pt)> = xs.chunks_exact(2).filter(|p| p[1] - p[0] > 1e-4).map(|p| ((p[0], y), (p[1], y))).collect();
        if flip { row = row.into_iter().rev().map(|(a, b)| (b, a)).collect(); }
        flip = !flip;
        out.extend(row);
    }
    out.into_iter().map(|(a, b)| (back(a), back(b))).collect()
}

fn circle(r: f64, n: usize) -> Vec<Pt> {
    let mut v: Vec<Pt> = (0..n).map(|k| { let a = std::f64::consts::TAU * k as f64 / n as f64; (r * a.cos(), r * a.sin()) }).collect();
    v.push(v[0]);
    v
}

#[test] fn hatch_matches_reference_on_200_edges() {
    let mut ring = circle(10.0, 200);
    let hole = circle(4.0, 100);
    for (pitch, ang) in [(0.1, 0.0), (0.07, 33.0), (0.5, 90.0)] {
        let r = vec![ring.clone(), hole.clone()];
        assert_eq!(hatch(&r, pitch, ang), hatch_reference(&r, pitch, ang));
    }
    ring.clear();
}

#[test] fn hatch_50k_edge_ring_is_fast() {
    let t = std::time::Instant::now();
    let h = hatch(&[circle(50.0, 50_000)], 0.01, 0.0);
    assert!(h.len() > 9_000);
    assert!(t.elapsed().as_secs_f64() < 5.0);
}
