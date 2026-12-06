//! Raster logo -> closed outline rings in mm. Port of `prototype/tbk/artwork.py`
//! (`load_mask_field` + `trace`), with marching squares implemented here.
use crate::geom::{rdp_closed, Pt, Shape};
use image::imageops::{self, FilterType};
use image::{GrayImage, RgbaImage};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct TraceOpts {
    /// Width of the ink bounding box in the result.
    pub width_mm: f64,
    /// Contour level on the 0..1 ink field.
    pub level: f64,
}

impl Default for TraceOpts {
    fn default() -> Self {
        TraceOpts { width_mm: 20.0, level: 0.1 }
    }
}

const MAX_UPSCALE: u32 = 8;
/// Upper bound on the upscaled field. Small logos keep 8x; larger inputs get a
/// smaller factor (down to 1) so the field never exceeds about 16 megapixels.
const MAX_FIELD_PIXELS: u64 = 16_000_000;
const PAD: usize = 2;
const RDP_TOL_MM: f64 = 0.005;

fn upscale_for(w: u32, h: u32) -> u32 {
    let px = (w as u64 * h as u64).max(1);
    let mut up = MAX_UPSCALE;
    while up > 1 && px * (up as u64) * (up as u64) > MAX_FIELD_PIXELS {
        up -= 1;
    }
    up
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// Returns (field 0..1 row-major, width, height, upscale).
fn load_field(bytes: &[u8]) -> Result<(Vec<f32>, usize, usize, u32), String> {
    let dynimg = image::load_from_memory(bytes).map_err(|e| format!("cannot decode image: {e}"))?;
    let rgba: RgbaImage = dynimg.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return Err("empty image".into());
    }
    // Composite onto white.
    let rgb: Vec<[f64; 3]> = rgba
        .pixels()
        .map(|p| {
            let a = p.0[3] as f64 / 255.0;
            let c = |i: usize| p.0[i] as f64 * a + 255.0 * (1.0 - a);
            [c(0), c(1), c(2)]
        })
        .collect();
    let at = |x: u32, y: u32| rgb[(y * w + x) as usize];
    // Corner blocks of up to 3x3 pixels, per-channel median (as the prototype).
    let (bw, bh) = (w.min(3), h.min(3));
    let mut samples: Vec<[f64; 3]> = Vec::new();
    for &(x0, y0) in &[(0, 0), (w - bw, 0), (0, h - bh), (w - bw, h - bh)] {
        for y in y0..y0 + bh {
            for x in x0..x0 + bw {
                samples.push(at(x, y));
            }
        }
    }
    let mut bg = [0.0; 3];
    for (ch, b) in bg.iter_mut().enumerate() {
        let mut v: Vec<f64> = samples.iter().map(|s| s[ch]).collect();
        *b = median(&mut v);
    }
    let diff: Vec<f64> = rgb
        .iter()
        .map(|p| (0..3).map(|c| (p[c] - bg[c]).abs()).fold(0.0, f64::max))
        .collect();
    let dmax = diff.iter().cloned().fold(0.0, f64::max).max(1.0);
    let gray: Vec<u8> = diff.iter().map(|d| ((d / dmax) * 255.0) as u8).collect();
    let small = GrayImage::from_raw(w, h, gray).ok_or("internal size error")?;
    let up = upscale_for(w, h);
    let big = imageops::resize(&small, w * up, h * up, FilterType::CatmullRom);
    let big = imageops::blur(&big, 0.6 * up as f32 / 2.0);
    let (bw, bh) = (big.width() as usize, big.height() as usize);
    let f = big.into_raw().into_iter().map(|v| v as f32 / 255.0).collect();
    Ok((f, bw, bh, up))
}

/// Sub-pixel marching squares at `level` on a row-major `w x h` field.
/// Returns closed rings of (col, row) points, first point repeated last.
/// The caller pads the field so every contour closes.
fn contours(f: &[f32], w: usize, h: usize, level: f32) -> Vec<Vec<(f64, f64)>> {
    // Edge ids: horizontal edge (r,c)-(r,c+1) -> 2*(r*w+c); vertical (r,c)-(r+1,c) -> 2*(r*w+c)+1.
    let mut adj: HashMap<usize, [usize; 2]> = HashMap::new();
    let mut link = |a: usize, b: usize| {
        for (x, y) in [(a, b), (b, a)] {
            let e = adj.entry(x).or_insert([usize::MAX; 2]);
            if e[0] == usize::MAX { e[0] = y } else { e[1] = y }
        }
    };
    for r in 0..h - 1 {
        for c in 0..w - 1 {
            let (tl, tr, bl, br) = (f[r * w + c], f[r * w + c + 1], f[(r + 1) * w + c], f[(r + 1) * w + c + 1]);
            let (itl, itr, ibl, ibr) = (tl > level, tr > level, bl > level, br > level);
            let n = itl as u8 + itr as u8 + ibl as u8 + ibr as u8;
            if n == 0 || n == 4 {
                continue;
            }
            let t = 2 * (r * w + c);
            let b = 2 * ((r + 1) * w + c);
            let l = 2 * (r * w + c) + 1;
            let rt = 2 * (r * w + c + 1) + 1;
            if itl == ibr && itr == ibl {
                // saddle: the centre value decides which corners connect
                let centre = (tl + tr + bl + br) / 4.0 > level;
                if itl == centre {
                    link(t, rt);
                    link(l, b);
                } else {
                    link(t, l);
                    link(b, rt);
                }
            } else {
                let mut e = [0usize; 2];
                let mut k = 0;
                if itl != itr { e[k] = t; k += 1; }
                if ibl != ibr { e[k] = b; k += 1; }
                if itl != ibl { e[k] = l; k += 1; }
                if itr != ibr { e[k] = rt; k += 1; }
                debug_assert_eq!(k, 2);
                link(e[0], e[1]);
            }
        }
    }
    let point = |id: usize| -> (f64, f64) {
        let (cell, vert) = (id / 2, id % 2 == 1);
        let (r, c) = (cell / w, cell % w);
        let a = f[r * w + c] as f64;
        let b = if vert { f[(r + 1) * w + c] } else { f[r * w + c + 1] } as f64;
        let t = (level as f64 - a) / (b - a);
        if vert { (c as f64, r as f64 + t) } else { (c as f64 + t, r as f64) }
    };
    let mut visited: HashMap<usize, bool> = HashMap::with_capacity(adj.len());
    let mut keys: Vec<usize> = adj.keys().cloned().collect();
    keys.sort_unstable();
    let mut rings = Vec::new();
    for &s in &keys {
        if visited.contains_key(&s) {
            continue;
        }
        let mut ring = vec![point(s)];
        visited.insert(s, true);
        let (mut prev, mut cur) = (s, adj[&s][0]);
        let mut closed = false;
        while cur != usize::MAX {
            if cur == s {
                closed = true;
                break;
            }
            if visited.insert(cur, true).is_some() {
                break;
            }
            ring.push(point(cur));
            let nb = adj[&cur];
            let next = if nb[0] == prev { nb[1] } else { nb[0] };
            prev = cur;
            cur = next;
        }
        if closed {
            ring.push(ring[0]);
            rings.push(ring);
        }
    }
    rings
}

/// Trace a PNG/JPG/BMP into closed rings (mm, centred on the origin, +Y up).
///
/// Large inputs: the 8x upscale is reduced so the field stays under ~16 MP.
/// The blur sigma and minimum-area threshold scale with the factor actually used.
pub fn trace_image(bytes: &[u8], o: &TraceOpts) -> Result<Shape, String> {
    if !(o.width_mm > 0.0 && o.width_mm.is_finite()) || !o.level.is_finite() {
        return Err("invalid trace options".into());
    }
    let (f, w, h, up) = load_field(bytes)?;
    let level = o.level as f32;
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0usize, usize::MAX, 0usize);
    for y in 0..h {
        for x in 0..w {
            if f[y * w + x] > level {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x0 == usize::MAX {
        return Err("no artwork found in image".into());
    }
    let (pw, ph) = (w + 2 * PAD, h + 2 * PAD);
    let mut padded = vec![0f32; pw * ph];
    for y in 0..h {
        padded[(y + PAD) * pw + PAD..(y + PAD) * pw + PAD + w].copy_from_slice(&f[y * w..(y + 1) * w]);
    }
    drop(f);
    let scale = o.width_mm / ((x1 - x0) as f64).max(1.0);
    let cx = (x0 + x1) as f64 / 2.0 + PAD as f64;
    let cy = (y0 + y1) as f64 / 2.0 + PAD as f64;
    let min_area = 4.0 * (up * up) as f64;
    let mut closed = Vec::new();
    for ring in contours(&padded, pw, ph, level) {
        if ring.len() < 4 {
            continue;
        }
        let mut a = 0.0;
        for k in 0..ring.len() - 1 {
            a += ring[k].0 * ring[k + 1].1 - ring[k + 1].0 * ring[k].1;
        }
        if (a / 2.0).abs() < min_area {
            continue;
        }
        let mm: Vec<Pt> = ring.iter().map(|p| ((p.0 - cx) * scale, -(p.1 - cy) * scale)).collect();
        closed.push(rdp_closed(&mm, RDP_TOL_MM));
    }
    if closed.is_empty() {
        return Err("no artwork found in image".into());
    }
    Ok(Shape { closed, open: Vec::new() })
}
