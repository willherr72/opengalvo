use crate::fill::{hatch, order_runs};
use crate::geom::{split_long, BBox, Pt, Shape, Transform};
use serde::{Deserialize, Serialize};

const MAX_RUNS: usize = 2_000_000;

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

pub fn compile(items: &[Item], lim: &Limits) -> Result<CompiledJob, String> {
    if items.is_empty() {
        return Err("nothing to mark: the job has no items".into());
    }
    let half = lim.field_mm / 2.0;
    let mut groups: Vec<(MarkSettings, Vec<Vec<Pt>>, Pt)> = Vec::new();
    let mut total_runs = 0usize;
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
        let mut runs: Vec<Vec<Pt>> = Vec::new();
        if s.fill && !shape.closed.is_empty() {
            let diag = (bb.x1 - bb.x0).hypot(bb.y1 - bb.y0);
            if diag / s.pitch_mm > MAX_RUNS as f64 {
                return Err(format!("{}: too many hatch lines (pitch {} mm is too fine)", it.name, s.pitch_mm));
            }
            for (a, b) in hatch(&shape.closed, s.pitch_mm, s.angle_deg) {
                runs.push(vec![a, b]);
                if total_runs + runs.len() > MAX_RUNS {
                    return Err(format!("{}: too many runs (limit {})", it.name, MAX_RUNS));
                }
            }
        }
        if s.outline {
            runs.extend(shape.closed.iter().filter(|r| r.len() >= 2).cloned());
        }
        if s.outline || !s.fill || shape.closed.is_empty() {
            runs.extend(shape.open.iter().filter(|r| r.len() >= 2).cloned());
        }
        if runs.is_empty() {
            continue;
        }
        total_runs += runs.len();
        if total_runs > MAX_RUNS {
            return Err(format!("too many runs (limit {MAX_RUNS})"));
        }
        bbox = union(bbox, Some(bb));

        let max_leg = s.speed_mm_s * 0.060;
        let runs: Vec<Vec<Pt>> = runs.iter().map(|r| split_long(r, max_leg)).collect();
        let gi = match groups.iter().position(|g| g.0 == *s) {
            Some(i) => i,
            None => {
                groups.push((s.clone(), Vec::new(), (0.0, 0.0)));
                groups.len() - 1
            }
        };
        let start = groups[gi].2;
        let ordered = order_runs(runs, start);
        if let Some(last) = ordered.last().and_then(|r| r.last()) {
            groups[gi].2 = *last;
        }
        groups[gi].1.extend(ordered);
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
