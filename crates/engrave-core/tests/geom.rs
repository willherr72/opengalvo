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
