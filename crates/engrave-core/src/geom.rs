use serde::{Deserialize, Serialize};

pub type Pt = (f64, f64);

/// Closed rings repeat their first point last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub closed: Vec<Vec<Pt>>,
    pub open: Vec<Vec<Pt>>,
}

/// Scale about the origin, rotate (CCW, +Y up), then translate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rot_deg: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Transform { x: 0.0, y: 0.0, scale: 1.0, rot_deg: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Shape {
    pub fn bbox(&self) -> Option<BBox> {
        let mut it = self.closed.iter().chain(self.open.iter()).flatten();
        let first = it.next()?;
        let mut b = BBox { x0: first.0, y0: first.1, x1: first.0, y1: first.1 };
        for p in it {
            b.x0 = b.x0.min(p.0);
            b.y0 = b.y0.min(p.1);
            b.x1 = b.x1.max(p.0);
            b.y1 = b.y1.max(p.1);
        }
        Some(b)
    }

    pub fn transformed(&self, t: &Transform) -> Shape {
        let (s, c) = t.rot_deg.to_radians().sin_cos();
        let f = |p: &Pt| {
            let (x, y) = (p.0 * t.scale, p.1 * t.scale);
            (x * c - y * s + t.x, x * s + y * c + t.y)
        };
        Shape {
            closed: self.closed.iter().map(|r| r.iter().map(f).collect()).collect(),
            open: self.open.iter().map(|r| r.iter().map(f).collect()).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.closed.iter().chain(self.open.iter()).all(|r| r.is_empty())
    }
}

fn dist_to_chord(p: Pt, a: Pt, b: Pt) -> f64 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let n = abx.hypot(aby);
    if n == 0.0 {
        (p.0 - a.0).hypot(p.1 - a.1)
    } else {
        (abx * (p.1 - a.1) - aby * (p.0 - a.0)).abs() / n
    }
}

fn rdp(p: &[Pt], tol: f64) -> Vec<Pt> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let (a, b) = (p[0], p[p.len() - 1]);
    let mut best = (0usize, -1.0f64);
    for (i, &q) in p.iter().enumerate() {
        let d = dist_to_chord(q, a, b);
        if d > best.1 {
            best = (i, d);
        }
    }
    if best.1 > tol {
        let mut left = rdp(&p[..=best.0], tol);
        left.pop();
        left.extend(rdp(&p[best.0..], tol));
        left
    } else {
        vec![a, b]
    }
}

/// Ramer-Douglas-Peucker on a closed ring; the result stays closed.
pub fn rdp_closed(ring: &[Pt], tol: f64) -> Vec<Pt> {
    let mut out = rdp(ring, tol);
    if let (Some(&f), Some(&l)) = (out.first(), out.last()) {
        if (f.0 - l.0).abs() > 1e-8 || (f.1 - l.1).abs() > 1e-8 {
            out.push(f);
        }
    }
    out
}

/// Insert points so that no leg is longer than `max_leg_mm`.
pub fn split_long(run: &[Pt], max_leg_mm: f64) -> Vec<Pt> {
    let mut out = Vec::with_capacity(run.len());
    if let Some(&f) = run.first() {
        out.push(f);
    }
    for w in run.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let n = if max_leg_mm > 0.0 && len.is_finite() {
            ((len / max_leg_mm) - 1e-12).ceil().max(1.0) as usize
        } else {
            1
        };
        for k in 1..n {
            let t = k as f64 / n as f64;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
        out.push(b);
    }
    out
}
