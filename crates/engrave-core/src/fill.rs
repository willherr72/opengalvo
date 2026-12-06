use crate::geom::Pt;

/// Edges of all rings rotated by -angle so hatch lines are horizontal: (x0, y0, x1, y1).
pub(crate) fn rotated_edges(rings: &[Vec<Pt>], angle_deg: f64) -> Vec<(f64, f64, f64, f64)> {
    let (s, c) = angle_deg.to_radians().sin_cos();
    let fwd = |p: &Pt| (p.0 * c + p.1 * s, -p.0 * s + p.1 * c);
    let mut edges = Vec::new();
    for r in rings {
        let rp: Vec<Pt> = r.iter().map(fwd).collect();
        for w in rp.windows(2) {
            edges.push((w[0].0, w[0].1, w[1].0, w[1].1));
        }
    }
    edges
}

/// Even-odd scanline fill, serpentine. Port of `artwork.hatch`.
/// Line i sits at `ymin + pitch * (i + 0.5)` in the rotated frame.
pub fn hatch(rings: &[Vec<Pt>], pitch_mm: f64, angle_deg: f64) -> Vec<(Pt, Pt)> {
    if !(pitch_mm > 0.0) || !pitch_mm.is_finite() {
        return Vec::new();
    }
    let (s, c) = angle_deg.to_radians().sin_cos();
    let back = |p: Pt| (p.0 * c - p.1 * s, p.0 * s + p.1 * c);
    let edges = rotated_edges(rings, angle_deg);
    if edges.is_empty() {
        return Vec::new();
    }
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    for e in &edges {
        ymin = ymin.min(e.1).min(e.3);
        ymax = ymax.max(e.1).max(e.3);
    }

    // Active-edge sweep: edges sorted by min y; horizontal edges never cross a line.
    let mut order: Vec<usize> = (0..edges.len()).filter(|&k| edges[k].1 != edges[k].3).collect();
    order.sort_by(|&a, &b| edges[a].1.min(edges[a].3).total_cmp(&edges[b].1.min(edges[b].3)));
    let mut next = 0usize;
    let mut active: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    let mut flip = false;
    let mut i = 0usize;
    loop {
        let y = ymin + pitch_mm * (i as f64 + 0.5);
        i += 1;
        if y >= ymax {
            break;
        }
        while next < order.len() && edges[order[next]].1.min(edges[order[next]].3) <= y {
            active.push(order[next]);
            next += 1;
        }
        active.retain(|&k| edges[k].1.max(edges[k].3) > y);
        let mut xs: Vec<f64> = active
            .iter()
            .map(|&k| {
                let e = &edges[k];
                e.0 + (y - e.1) / (e.3 - e.1) * (e.2 - e.0)
            })
            .collect();
        if xs.is_empty() {
            continue;
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut row: Vec<(Pt, Pt)> = xs
            .chunks_exact(2)
            .filter(|p| p[1] - p[0] > 1e-4)
            .map(|p| ((p[0], y), (p[1], y)))
            .collect();
        if flip {
            row = row.into_iter().rev().map(|(a, b)| (b, a)).collect();
        }
        flip = !flip;
        out.extend(row);
    }
    out.into_iter().map(|(a, b)| (back(a), back(b))).collect()
}

fn d2(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

/// Greedy nearest-neighbour ordering from `start`; a run may be reversed
/// when its end is nearer than its start.
pub fn order_runs(runs: Vec<Vec<Pt>>, start: Pt) -> Vec<Vec<Pt>> {
    let mut rest: Vec<Vec<Pt>> = runs.into_iter().filter(|r| !r.is_empty()).collect();
    let mut out = Vec::with_capacity(rest.len());
    let mut cur = start;
    while !rest.is_empty() {
        let mut best = (0usize, false, f64::INFINITY);
        for (i, r) in rest.iter().enumerate() {
            let ds = d2(cur, r[0]);
            let de = d2(cur, r[r.len() - 1]);
            if ds < best.2 {
                best = (i, false, ds);
            }
            if de < best.2 {
                best = (i, true, de);
            }
        }
        let mut r = rest.remove(best.0);
        if best.1 {
            r.reverse();
        }
        cur = r[r.len() - 1];
        out.push(r);
    }
    out
}
