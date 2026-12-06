//! SVG and text import (via usvg) into millimetre `Shape`s.
use crate::geom::{Pt, Shape};
use std::sync::{Arc, OnceLock};
use usvg::tiny_skia_path::PathSegment;

const MM_PER_PX: f64 = 25.4 / 96.0;
const TOL_MM: f64 = 0.01;

/// Font database used to resolve text.
pub struct Fonts {
    db: Arc<usvg::fontdb::Database>,
}

impl Fonts {
    /// System fonts, loaded once per process.
    pub fn system() -> Fonts {
        static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
        let db = DB.get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(db)
        });
        Fonts { db: db.clone() }
    }

    /// Sorted, deduplicated family names.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .db
            .faces()
            .flat_map(|f| f.families.iter().map(|(n, _)| n.clone()))
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

/// Import SVG bytes: mm, centred on (0, 0), +Y up.
pub fn import_svg(data: &[u8], fonts: &Fonts) -> Result<Shape, String> {
    let opt = usvg::Options { fontdb: fonts.db.clone(), ..Default::default() };
    let tree = usvg::Tree::from_data(data, &opt).map_err(|e| format!("invalid SVG: {e}"))?;
    let mut shape = Shape { closed: vec![], open: vec![] };
    walk(tree.root(), &mut shape);
    if let Some(b) = shape.bbox() {
        let (cx, cy) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
        for run in shape.closed.iter_mut().chain(shape.open.iter_mut()) {
            for p in run.iter_mut() {
                *p = (p.0 - cx, p.1 - cy);
            }
        }
    }
    Ok(shape)
}

fn walk(group: &usvg::Group, out: &mut Shape) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => walk(g, out),
            usvg::Node::Path(p) => add_path(p, out),
            usvg::Node::Text(t) => walk(t.flattened(), out),
            _ => {}
        }
    }
}

fn add_path(path: &usvg::Path, out: &mut Shape) {
    if !path.is_visible() {
        return;
    }
    let filled = path.fill().is_some();
    if !filled && path.stroke().is_none() {
        return;
    }
    let ts = path.abs_transform();
    let map = |x: f32, y: f32| -> Pt {
        let mut p = usvg::tiny_skia_path::Point::from_xy(x, y);
        ts.map_point(&mut p);
        (p.x as f64 * MM_PER_PX, -(p.y as f64) * MM_PER_PX)
    };
    let mut cur: Vec<Pt> = vec![];
    let mut last: Pt = (0.0, 0.0);
    let flush = |cur: &mut Vec<Pt>, close: bool, out: &mut Shape| {
        let run = std::mem::take(cur);
        if run.len() < 2 {
            return;
        }
        if filled {
            let mut r = run;
            if r.first() != r.last() {
                r.push(r[0]);
            }
            if r.len() >= 4 {
                out.closed.push(r);
            }
        } else if close {
            let mut r = run;
            r.push(r[0]);
            out.open.push(r);
        } else {
            out.open.push(run);
        }
    };
    for seg in path.data().segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                flush(&mut cur, false, out);
                last = map(p.x, p.y);
                cur.push(last);
            }
            PathSegment::LineTo(p) => {
                last = map(p.x, p.y);
                cur.push(last);
            }
            PathSegment::QuadTo(c, p) => {
                let (c, e) = (map(c.x, c.y), map(p.x, p.y));
                let c1 = (last.0 + 2.0 / 3.0 * (c.0 - last.0), last.1 + 2.0 / 3.0 * (c.1 - last.1));
                let c2 = (e.0 + 2.0 / 3.0 * (c.0 - e.0), e.1 + 2.0 / 3.0 * (c.1 - e.1));
                cubic(last, c1, c2, e, &mut cur);
                last = e;
            }
            PathSegment::CubicTo(a, b, p) => {
                let (a, b, e) = (map(a.x, a.y), map(b.x, b.y), map(p.x, p.y));
                cubic(last, a, b, e, &mut cur);
                last = e;
            }
            PathSegment::Close => {
                let start = cur.first().copied();
                flush(&mut cur, true, out);
                if let Some(s) = start {
                    last = s;
                    cur.push(s);
                }
            }
        }
    }
    flush(&mut cur, false, out);
}

/// Adaptive flattening of a cubic (mm), appending points after `p0`.
fn cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt, out: &mut Vec<Pt>) {
    // Subdivide into n uniform pieces: the chord error of a cubic is bounded by
    // sqrt(3)/... use the standard bound n = ceil(sqrt(sqrt(dd) * 0.75 / tol)) with
    // dd the max second-difference magnitude (error <= (3/4)*dd/ n^2 ... conservative).
    let d1 = (p0.0 - 2.0 * p1.0 + p2.0, p0.1 - 2.0 * p1.1 + p2.1);
    let d2 = (p1.0 - 2.0 * p2.0 + p3.0, p1.1 - 2.0 * p2.1 + p3.1);
    let dd = d1.0.hypot(d1.1).max(d2.0.hypot(d2.1));
    // error <= 6/8 * dd / n^2 ; use a 2x safety margin.
    let n = ((0.75 * dd / (TOL_MM * 0.5)).sqrt().ceil() as usize).clamp(1, 10_000);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((
            a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
        ));
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Text as outlines: size_mm font size, multi-line on `\n`.
pub fn text_shape(text: &str, family: &str, size_mm: f64, fonts: &Fonts) -> Result<Shape, String> {
    if !(size_mm.is_finite() && size_mm > 0.0) {
        return Err("font size must be positive".into());
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let w = (lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f64 * size_mm * 1.5).max(size_mm);
    let h = size_mm * 1.4 * lines.len() as f64 + size_mm;
    let mut tspans = String::new();
    for (i, l) in lines.iter().enumerate() {
        let dy = if i == 0 { 0.0 } else { size_mm * 1.2 };
        tspans.push_str(&format!(
            "<tspan x=\"0\" dy=\"{dy}\" xml:space=\"preserve\">{}</tspan>",
            xml_escape(l)
        ));
    }
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\
         <text x=\"0\" y=\"{size_mm}\" font-family=\"'{}'\" font-size=\"{size_mm}\">{tspans}</text></svg>",
        xml_escape(family).replace('\'', "")
    );
    import_svg(svg.as_bytes(), fonts)
}
