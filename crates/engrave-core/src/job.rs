use crate::fill::{hatch, order_runs};
use crate::geom::{split_long, BBox, Pt, Shape, Transform};
use serde::{Deserialize, Serialize};

const MAX_RUNS: usize = 2_000_000;
const MAX_POINTS: f64 = 20_000_000.0;
const MAX_ORDERED: usize = 20_000;
const MAX_PASSES: u32 = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarkSettings {
    pub power_pct: f64,
    pub speed_mm_s: f64,
    pub freq_khz: f64,
    pub passes: u32,
    pub fill: bool,
    pub pitch_mm: f64,
    pub angle_deg: f64,
    pub outline: bool,
}

impl Default for MarkSettings {
    fn default() -> Self {
        MarkSettings {
            power_pct: 40.0,
            speed_mm_s: 500.0,
            freq_khz: 30.0,
            passes: 1,
            fill: true,
            pitch_mm: 0.05,
            angle_deg: 0.0,
            outline: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub shape: Shape,
    pub transform: Transform,
    pub settings: MarkSettings,
}

#[derive(Clone, Debug)]
pub struct Pass {
    pub settings: MarkSettings,
    pub runs: Vec<Vec<Pt>>,
}

#[derive(Clone, Debug)]
pub struct CompiledJob {
    pub passes: Vec<Pass>,
    pub estimate_s: f64,
    pub lit_mm: f64,
    pub bbox: Option<BBox>,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub field_mm: f64,
    pub arm_overhead_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameMode {
    BBox,
    Outline,
}

fn check_settings(it: &Item) -> Result<(), String> {
    let s = &it.settings;
    let n = &it.name;
    let t = &it.transform;
    if ![t.x, t.y, t.scale, t.rot_deg].iter().all(|v| v.is_finite()) {
        return Err(format!("{n}: transform has a non-finite number"));
    }
    if ![s.power_pct, s.speed_mm_s, s.freq_khz, s.pitch_mm, s.angle_deg].iter().all(|v| v.is_finite()) {
        return Err(format!("{n}: settings contain a non-finite number"));
    }
    if !(t.scale > 0.0) {
        return Err(format!("{n}: scale must be greater than 0"));
    }
    if s.passes > MAX_PASSES {
        return Err(format!("{n}: passes must be at most {MAX_PASSES}"));
    }
    if !(s.pitch_mm > 0.0) {
        return Err(format!("{n}: pitch must be greater than 0"));
    }
    if !(s.speed_mm_s > 0.0) {
        return Err(format!("{n}: speed must be greater than 0"));
    }
    if s.passes == 0 {
        return Err(format!("{n}: passes must be at least 1"));
    }
    if !(0.0..=100.0).contains(&s.power_pct) {
        return Err(format!("{n}: power must be within 0 to 100 %"));
    }
    if !(s.freq_khz > 0.0) {
        return Err(format!("{n}: frequency must be greater than 0"));
    }
    Ok(())
}

fn union(a: Option<BBox>, b: Option<BBox>) -> Option<BBox> {
    match (a, b) {
        (Some(a), Some(b)) => Some(BBox { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) }),
        (a, None) => a,
        (None, b) => b,
    }
}

fn run_len(r: &[Pt]) -> f64 {
    r.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

/// Upper-bound count of hatch runs (even-odd pairs per scan line), without building them.
/// Returns None if the scan-line count alone exceeds `cap`.
fn count_hatch_runs(rings: &[Vec<Pt>], pitch: f64, angle_deg: f64, cap: usize) -> Option<usize> {
    let (s, c) = angle_deg.to_radians().sin_cos();
    let mut edges: Vec<(f64, f64)> = Vec::new();
    for r in rings {
        let rp: Vec<f64> = r.iter().map(|p| -p.0 * s + p.1 * c).collect();
        for w in rp.windows(2) {
            edges.push((w[0].min(w[1]), w[0].max(w[1])));
        }
    }
    let ymin = edges.iter().fold(f64::INFINITY, |a, e| a.min(e.0));
    let ymax = edges.iter().fold(f64::NEG_INFINITY, |a, e| a.max(e.1));
    if edges.is_empty() {
        return Some(0);
    }
    let lines_f = ((ymax - ymin) / pitch).ceil();
    if lines_f >= cap as f64 {
        return None;
    }
    let lines = lines_f as usize + 1;
    let mut diff = vec![0i64; lines + 2];
    for (lo, hi) in edges {
        let i0 = (((lo - ymin) / pitch - 0.5).ceil().max(0.0) as usize).min(lines);
        let i1 = (((hi - ymin) / pitch - 0.5).ceil().max(0.0) as usize).min(lines);
        if i1 > i0 {
            diff[i0] += 1;
            diff[i1] -= 1;
        }
    }
    let mut cur = 0i64;
    let mut runs = 0usize;
    for d in diff.iter().take(lines) {
        cur += d;
        runs += (cur as usize) / 2;
    }
    Some(runs)
}

pub fn compile(items: &[Item], lim: &Limits) -> Result<CompiledJob, String> {
    if items.is_empty() {
        return Err("nothing to mark: the job has no items".into());
    }
    if !(lim.field_mm.is_finite() && lim.field_mm > 0.0) || !(lim.arm_overhead_s.is_finite() && lim.arm_overhead_s >= 0.0) {
        return Err("invalid machine limits (field size or arm overhead)".into());
    }
    let half = lim.field_mm / 2.0;
    let mut groups: Vec<(MarkSettings, Vec<Vec<Pt>>, Pt)> = Vec::new();
    let mut total_runs = 0usize;
    let mut total_pts = 0.0f64;
    let mut bbox: Option<BBox> = None;

    for it in items {
        check_settings(it)?;
        let shape = it.shape.transformed(&it.transform);
        let all_finite = shape.closed.iter().chain(shape.open.iter()).flatten().all(|p| p.0.is_finite() && p.1.is_finite());
        if !all_finite {
            return Err(format!("{}: geometry has a non-finite number", it.name));
        }
        let Some(bb) = shape.bbox() else { continue };
        if bb.x0 < -half || bb.x1 > half || bb.y0 < -half || bb.y1 > half {
            return Err(format!(
                "{}: lies outside the {} mm marking field (spans x {:.2}..{:.2}, y {:.2}..{:.2} mm)",
                it.name, lim.field_mm, bb.x0, bb.x1, bb.y0, bb.y1
            ));
        }
        let s = &it.settings;
        let mut hatch_runs: Vec<Vec<Pt>> = Vec::new();
        if s.fill && !shape.closed.is_empty() {
            let n = count_hatch_runs(&shape.closed, s.pitch_mm, s.angle_deg, MAX_RUNS)
                .ok_or_else(|| format!("{}: too many hatch lines (pitch {} mm is too fine)", it.name, s.pitch_mm))?;
            if total_runs + n > MAX_RUNS {
                return Err(format!("{}: too many runs (limit {})", it.name, MAX_RUNS));
            }
            hatch_runs = hatch(&shape.closed, s.pitch_mm, s.angle_deg).into_iter().map(|(a, b)| vec![a, b]).collect();
        }
        let mut path_runs: Vec<Vec<Pt>> = Vec::new();
        if s.outline {
            path_runs.extend(shape.closed.iter().filter(|r| r.len() >= 2).cloned());
        }
        path_runs.extend(shape.open.iter().filter(|r| r.len() >= 2).cloned());
        let n_runs = hatch_runs.len() + path_runs.len();
        if n_runs == 0 {
            continue;
        }
        total_runs += n_runs;
        if total_runs > MAX_RUNS {
            return Err(format!("too many runs (limit {MAX_RUNS})"));
        }
        bbox = union(bbox, Some(bb));

        let max_leg = s.speed_mm_s * 0.060;
        let est_pts: f64 = hatch_runs
            .iter()
            .chain(path_runs.iter())
            .map(|r| r.len() as f64 + run_len(r) / max_leg)
            .sum();
        total_pts += est_pts;
        if total_pts > MAX_POINTS {
            return Err("too many points after splitting long legs (speed too low for this artwork)".into());
        }
        let split = |runs: Vec<Vec<Pt>>| -> Vec<Vec<Pt>> { runs.iter().map(|r| split_long(r, max_leg)).collect() };
        let hatch_runs = split(hatch_runs);
        let mut path_runs = split(path_runs);

        let gi = match groups.iter().position(|g| g.0 == *s) {
            Some(i) => i,
            None => {
                groups.push((s.clone(), Vec::new(), (0.0, 0.0)));
                groups.len() - 1
            }
        };
        // Hatch output is already serpentine: keep its order. Only rings/open runs are reordered.
        if let Some(last) = hatch_runs.last().and_then(|r| r.last()) {
            groups[gi].2 = *last;
        }
        groups[gi].1.extend(hatch_runs);
        if path_runs.len() <= MAX_ORDERED {
            path_runs = order_runs(path_runs, groups[gi].2);
        }
        if let Some(last) = path_runs.last().and_then(|r| r.last()) {
            groups[gi].2 = *last;
        }
        groups[gi].1.extend(path_runs);
    }

    if groups.is_empty() {
        return Err("nothing to mark: no item produces any marking".into());
    }

    let mut passes = Vec::new();
    let mut estimate_s = 0.0;
    let mut lit_mm = 0.0;
    for (s, runs, _) in groups {
        let len: f64 = runs.iter().map(|r| run_len(r)).sum();
        let mut jumps = 0usize;
        let mut travel = 0.0;
        let mut cur: Pt = (0.0, 0.0);
        for r in &runs {
            let d = (r[0].0 - cur.0).hypot(r[0].1 - cur.1);
            if d > 1e-9 {
                jumps += 1;
                travel += d;
            }
            cur = *r.last().unwrap();
        }
        let per_pass = len / s.speed_mm_s
            + jumps as f64 * 300e-6
            + travel / 600.0
            + runs.len() as f64 * 100e-6
            + lim.arm_overhead_s
            + 0.3;
        for _ in 0..s.passes {
            estimate_s += per_pass;
            lit_mm += len;
            passes.push(Pass { settings: s.clone(), runs: runs.clone() });
        }
    }
    Ok(CompiledJob { passes, estimate_s, lit_mm, bbox })
}

pub fn frame_loops(items: &[Item], mode: FrameMode) -> Vec<Vec<Pt>> {
    match mode {
        FrameMode::BBox => {
            let bb = items.iter().fold(None, |acc, it| union(acc, it.shape.transformed(&it.transform).bbox()));
            match bb {
                Some(b) => vec![vec![(b.x0, b.y0), (b.x1, b.y0), (b.x1, b.y1), (b.x0, b.y1), (b.x0, b.y0)]],
                None => Vec::new(),
            }
        }
        FrameMode::Outline => {
            let mut out = Vec::new();
            for it in items {
                let s = it.shape.transformed(&it.transform);
                out.extend(s.closed.into_iter().filter(|r| !r.is_empty()));
                out.extend(s.open.into_iter().filter(|r| !r.is_empty()));
            }
            out
        }
    }
}
