//! Power x speed test-grid generator (layout matches prototype `cmd_grid`).
use crate::geom::{Pt, Shape, Transform};
use crate::job::{Item, MarkSettings};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridSpec {
    pub powers: Vec<f64>,
    pub speeds: Vec<f64>,
    pub cell_mm: f64,
    pub pitch_mm: f64,
    pub freq_khz: f64,
    pub centre: Pt,
}

impl Default for GridSpec {
    fn default() -> Self {
        GridSpec {
            powers: vec![20.0, 40.0, 60.0, 80.0],
            speeds: vec![300.0, 600.0, 1000.0, 2000.0],
            cell_mm: 3.0,
            pitch_mm: 0.05,
            freq_khz: 30.0,
            centre: (0.0, 0.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GridCell {
    pub power_pct: f64,
    pub speed_mm_s: f64,
    pub centre: Pt,
}

pub fn test_grid(spec: &GridSpec) -> Result<(Vec<Item>, Vec<GridCell>), String> {
    if spec.powers.is_empty() || spec.speeds.is_empty() {
        return Err("grid needs at least one power and one speed".into());
    }
    let all = spec
        .powers
        .iter()
        .chain(&spec.speeds)
        .chain([&spec.cell_mm, &spec.pitch_mm, &spec.freq_khz, &spec.centre.0, &spec.centre.1]);
    if !all.into_iter().all(|v| v.is_finite()) {
        return Err("grid contains a non-finite number".into());
    }
    if spec.powers.iter().any(|p| !(0.0..=100.0).contains(p)) {
        return Err("grid powers must be within 0..=100 %".into());
    }
    if spec.speeds.iter().any(|s| *s <= 0.0) {
        return Err("grid speeds must be > 0".into());
    }
    if spec.cell_mm <= 0.0 || spec.pitch_mm <= 0.0 {
        return Err("grid cell size and pitch must be > 0".into());
    }
    let c = spec.cell_mm;
    let gap = c * 0.5;
    let (nr, nc) = (spec.powers.len() as f64, spec.speeds.len() as f64);
    let w = nc * c + (nc - 1.0) * gap;
    let h = nr * c + (nr - 1.0) * gap;
    let mut items = Vec::new();
    let mut cells = Vec::new();
    for (ri, &p) in spec.powers.iter().enumerate() {
        for (ci, &s) in spec.speeds.iter().enumerate() {
            let x = spec.centre.0 - w / 2.0 + ci as f64 * (c + gap);
            let y = spec.centre.1 + h / 2.0 - ri as f64 * (c + gap) - c;
            let ring = vec![(x, y), (x + c, y), (x + c, y + c), (x, y + c), (x, y)];
            items.push(Item {
                id: format!("grid-r{ri}-c{ci}"),
                name: format!("{p}% {s} mm/s"),
                shape: Shape { closed: vec![ring], open: vec![] },
                transform: Transform::default(),
                settings: MarkSettings {
                    power_pct: p,
                    speed_mm_s: s,
                    freq_khz: spec.freq_khz,
                    pitch_mm: spec.pitch_mm,
                    ..Default::default()
                },
            });
            cells.push(GridCell { power_pct: p, speed_mm_s: s, centre: (x + c / 2.0, y + c / 2.0) });
        }
    }
    let maxp = spec.powers.iter().cloned().fold(f64::MIN, f64::max);
    let mins = spec.speeds.iter().cloned().fold(f64::MAX, f64::min);
    let my = spec.centre.1 - h / 2.0 - gap * 0.6;
    let mx = spec.centre.0 - w / 2.0;
    items.push(Item {
        id: "grid-mark".into(),
        name: "orientation mark".into(),
        shape: Shape { closed: vec![], open: vec![vec![(mx, my), (mx + c, my)]] },
        transform: Transform::default(),
        settings: MarkSettings {
            power_pct: maxp,
            speed_mm_s: mins,
            freq_khz: spec.freq_khz,
            pitch_mm: spec.pitch_mm,
            ..Default::default()
        },
    });
    Ok((items, cells))
}
