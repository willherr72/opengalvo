//! Geometry commands: import, text, preview, frame loops, job summary, test grid, projects.

use crate::limits::job_limits;
use crate::AppState;
use dbk2jp::MachineConfig;
use engrave_core::{
    compile, import_svg, test_grid, text_shape, trace_image, FrameMode, Fonts, GridCell, GridSpec, Item,
    MarkSettings, Pt, Shape, TraceOpts, Transform,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// An imported or generated item (same wire shape as `Item`).
pub type ItemDto = Item;

const MAX_PREVIEW_RUNS: usize = 200_000;
const PROJECT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Project {
    pub version: u32,
    pub items: Vec<Item>,
}

#[derive(Serialize, Debug)]
pub struct PreviewDto {
    pub runs: Vec<Vec<Pt>>,
    pub estimate_s: f64,
    pub error: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct PassSummary {
    pub power_pct: f64,
    pub speed_mm_s: f64,
    pub freq_khz: f64,
    pub repeat: u32,
    pub runs: usize,
}

#[derive(Serialize, Debug)]
pub struct JobSummaryDto {
    pub passes: Vec<PassSummary>,
    pub estimate_s: f64,
    pub error: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct GridDto {
    pub items: Vec<Item>,
    pub cells: Vec<GridCell>,
}

fn fresh_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros());
    format!("{t:x}-{:x}", N.fetch_add(1, Ordering::Relaxed))
}

fn new_item(name: String, shape: Shape) -> ItemDto {
    Item { id: fresh_id(), name, shape, transform: Transform::default(), settings: MarkSettings::default() }
}

pub fn import_file_inner(path: &str, width_mm: f64) -> Result<ItemDto, String> {
    let p = Path::new(path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let kind = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" => false,
        "svg" => true,
        _ => {
            let shown = if ext.is_empty() { "(none)".to_string() } else { format!(".{ext}") };
            return Err(format!("Unsupported file type '{shown}' — use PNG, JPG, BMP or SVG"));
        }
    };
    let bytes = std::fs::read(p).map_err(|e| format!("Cannot read {path}: {e}"))?;
    let shape = if kind {
        import_svg(&bytes, &Fonts::system())?
    } else {
        trace_image(&bytes, &TraceOpts { width_mm, level: 0.1 })?
    };
    let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("import").to_string();
    Ok(new_item(name, shape))
}

pub fn add_text_inner(text: &str, family: &str, size_mm: f64) -> Result<ItemDto, String> {
    if text.trim().is_empty() {
        return Err("Enter some text first".into());
    }
    let shape = text_shape(text, family, size_mm, &Fonts::system())?;
    Ok(new_item(text.to_string(), shape))
}

pub fn preview_inner(items: &[Item], cfg: &MachineConfig) -> PreviewDto {
    let fail = |e: String| PreviewDto { runs: vec![], estimate_s: 0.0, error: Some(e) };
    let job = match compile(items, &job_limits(cfg)) {
        Ok(j) => j,
        Err(e) => return fail(e),
    };
    let n: usize = job.passes.iter().map(|p| p.runs.len()).sum();
    if n > MAX_PREVIEW_RUNS {
        return fail(format!("Preview too large to draw ({n} lines) — it will still mark"));
    }
    PreviewDto {
        runs: job.passes.into_iter().flat_map(|p| p.runs).collect(),
        estimate_s: job.estimate_s,
        error: None,
    }
}

pub fn frame_loops_inner(items: &[Item], outline: bool, cfg: &MachineConfig) -> Result<Vec<Vec<Pt>>, String> {
    // red_trace clamps silently, so only frame what compile accepts.
    compile(items, &job_limits(cfg))?;
    Ok(engrave_core::frame_loops(items, if outline { FrameMode::Outline } else { FrameMode::BBox }))
}

pub fn job_summary_inner(items: &[Item], cfg: &MachineConfig) -> JobSummaryDto {
    match compile(items, &job_limits(cfg)) {
        Ok(j) => JobSummaryDto {
            passes: j
                .passes
                .iter()
                .map(|p| PassSummary {
                    power_pct: p.settings.power_pct,
                    speed_mm_s: p.settings.speed_mm_s,
                    freq_khz: p.settings.freq_khz,
                    repeat: p.repeat,
                    runs: p.runs.len(),
                })
                .collect(),
            estimate_s: j.estimate_s,
            error: None,
        },
        Err(e) => JobSummaryDto { passes: vec![], estimate_s: 0.0, error: Some(e) },
    }
}

pub fn grid_items_inner(spec: &GridSpec) -> Result<GridDto, String> {
    let (items, cells) = test_grid(spec)?;
    Ok(GridDto { items, cells })
}

pub fn save_project_inner(path: &str, project: &Project) -> Result<(), String> {
    if project.version != PROJECT_VERSION {
        return Err(format!("Cannot save project version {}", project.version));
    }
    crate::store::write_json(Path::new(path), project)
}

pub fn open_project_inner(path: &str) -> Result<Project, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {path}: {e}"))?;
    let p: Project = serde_json::from_str(&text).map_err(|e| format!("Not a valid OpenGalvo project: {e}"))?;
    if p.version > PROJECT_VERSION {
        return Err(format!(
            "This project was saved by a newer OpenGalvo (file version {}, this app reads {PROJECT_VERSION}) — update the app",
            p.version
        ));
    }
    if p.version != PROJECT_VERSION {
        return Err(format!("Unsupported project version {}", p.version));
    }
    Ok(p)
}

pub fn font_families() -> Vec<String> {
    static CACHE: OnceLock<Vec<String>> = OnceLock::new();
    CACHE.get_or_init(|| Fonts::system().families()).clone()
}

#[tauri::command(async)]
pub fn import_file(path: String, width_mm: f64) -> Result<ItemDto, String> {
    import_file_inner(&path, width_mm)
}

#[tauri::command(async)]
pub fn add_text(text: String, family: String, size_mm: f64) -> Result<ItemDto, String> {
    add_text_inner(&text, &family, size_mm)
}

#[tauri::command(async)]
pub fn list_font_families() -> Vec<String> {
    font_families()
}

#[tauri::command(async)]
pub(crate) fn preview(st: tauri::State<AppState>, items: Vec<Item>) -> PreviewDto {
    preview_inner(&items, &st.store.machine())
}

#[tauri::command(async)]
pub(crate) fn frame_loops(st: tauri::State<AppState>, items: Vec<Item>, outline: bool) -> Result<Vec<Vec<Pt>>, String> {
    frame_loops_inner(&items, outline, &st.store.machine())
}

#[tauri::command(async)]
pub(crate) fn job_summary(st: tauri::State<AppState>, items: Vec<Item>) -> JobSummaryDto {
    job_summary_inner(&items, &st.store.machine())
}

#[tauri::command(async)]
pub fn grid_items(spec: GridSpec) -> Result<GridDto, String> {
    grid_items_inner(&spec)
}

#[tauri::command(async)]
pub fn save_project(path: String, project: Project) -> Result<(), String> {
    save_project_inner(&path, &project)
}

#[tauri::command(async)]
pub fn open_project(path: String) -> Result<Project, String> {
    open_project_inner(&path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engrave_core::{MarkSettings, Shape};

    fn tmpdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("opengalvo-geo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn disc_png(path: &std::path::Path, n: u32) {
        let c = n as f64 / 2.0;
        let img = image::GrayImage::from_fn(n, n, |x, y| {
            let (dx, dy) = (x as f64 - c, y as f64 - c);
            image::Luma([if dx * dx + dy * dy < (c * 0.6) * (c * 0.6) { 0u8 } else { 255u8 }])
        });
        img.save(path).unwrap();
    }

    fn square_item(side: f64) -> Item {
        let h = side / 2.0;
        Item {
            id: "a".into(),
            name: "sq".into(),
            shape: Shape { closed: vec![vec![(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)]], open: vec![] },
            settings: MarkSettings { pitch_mm: 0.1, ..MarkSettings::default() },
            ..Item::default()
        }
    }

    #[test]
    fn imports_png_and_svg() {
        let d = tmpdir("imp");
        let p = d.join("disc.png");
        disc_png(&p, 200);
        let it = import_file_inner(p.to_str().unwrap(), 20.0).unwrap();
        assert_eq!(it.name, "disc");
        assert!(!it.id.is_empty());
        assert!(!it.shape.closed.is_empty());
        let s = d.join("box.svg");
        std::fs::write(&s, r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="8"/></svg>"#).unwrap();
        let it2 = import_file_inner(s.to_str().unwrap(), 20.0).unwrap();
        assert_eq!(it2.name, "box");
        assert_ne!(it.id, it2.id);
        assert!(!it2.shape.closed.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unknown_extension_names_supported_types() {
        let e = import_file_inner("foo.xyz", 10.0).unwrap_err();
        assert!(e.contains(".xyz") && e.contains("PNG, JPG, BMP or SVG"), "{e}");
        assert!(import_file_inner("noext", 10.0).unwrap_err().contains("Unsupported"));
    }

    #[test]
    fn big_png_imports_quickly() {
        let d = tmpdir("big");
        let p = d.join("big.png");
        disc_png(&p, 4000);
        let t = std::time::Instant::now();
        let it = import_file_inner(p.to_str().unwrap(), 100.0).unwrap();
        assert!(t.elapsed().as_secs_f64() < 10.0, "{:?}", t.elapsed());
        assert!(!it.shape.closed.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn preview_of_2mm_square_has_20_runs() {
        let p = preview_inner(&[square_item(2.0)], &MachineConfig::default());
        assert_eq!(p.error, None);
        assert_eq!(p.runs.len(), 20);
        assert!(p.estimate_s > 0.0);
    }

    #[test]
    fn preview_reports_errors_and_flattens_once() {
        let mut far = square_item(2.0);
        far.transform.x = 500.0;
        let p = preview_inner(&[far], &MachineConfig::default());
        assert!(p.runs.is_empty() && p.error.is_some());
        let mut it = square_item(2.0);
        it.settings.passes = 3;
        assert_eq!(preview_inner(&[it], &MachineConfig::default()).runs.len(), 20);
    }

    #[test]
    fn preview_too_large_is_refused() {
        let mut it = square_item(100.0);
        it.settings.pitch_mm = 0.0004;
        let p = preview_inner(&[it], &MachineConfig::default());
        assert!(p.error.as_deref().unwrap().contains("Preview too large"), "{:?}", p.error);
        assert!(p.runs.is_empty());
        assert!(p.error.is_some());
    }

    #[test]
    fn frame_loops_follow_compile_validity() {
        let l = frame_loops_inner(&[square_item(2.0)], false, &MachineConfig::default()).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].len(), 5);
        let mut far = square_item(2.0);
        far.transform.x = 500.0;
        assert!(frame_loops_inner(&[far], true, &MachineConfig::default()).is_err());
    }

    #[test]
    fn job_summary_lists_passes() {
        let mut a = square_item(2.0);
        a.settings.passes = 2;
        let s = job_summary_inner(&[a], &MachineConfig::default());
        assert_eq!(s.error, None);
        assert_eq!(s.passes.len(), 1);
        assert_eq!(s.passes[0].repeat, 2);
        assert_eq!(s.passes[0].runs, 20);
        assert_eq!(s.passes[0].power_pct, 40.0);
        assert!(s.estimate_s > 0.0);
        let mut far = square_item(2.0);
        far.transform.y = 900.0;
        let e = job_summary_inner(&[far], &MachineConfig::default());
        assert!(e.error.is_some() && e.passes.is_empty());
    }

    #[test]
    fn grid_items_returns_cells() {
        let g = grid_items_inner(&engrave_core::GridSpec::default()).unwrap();
        assert_eq!(g.items.len(), 17); // cells + orientation mark
        assert_eq!(g.cells.len(), 16);
    }

    #[test]
    fn project_round_trips_and_rejects_future_versions() {
        let d = tmpdir("proj");
        let f = d.join("a.ogproj");
        let proj = Project { version: 1, items: vec![square_item(2.0)] };
        save_project_inner(f.to_str().unwrap(), &proj).unwrap();
        let back = open_project_inner(f.to_str().unwrap()).unwrap();
        assert_eq!(back.version, 1);
        assert_eq!(back.items.len(), 1);
        assert_eq!(back.items[0].shape, proj.items[0].shape);
        std::fs::write(&f, r#"{"version":2,"items":[]}"#).unwrap();
        assert!(open_project_inner(f.to_str().unwrap()).unwrap_err().contains("newer"));
        std::fs::write(&f, "{nope").unwrap();
        assert!(open_project_inner(f.to_str().unwrap()).is_err());
        assert!(save_project_inner(f.to_str().unwrap(), &Project { version: 7, items: vec![] }).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn text_item_and_fonts() {
        let fams = font_families();
        if let Some(f) = fams.first() {
            if let Ok(it) = add_text_inner("Hi", f, 5.0) {
                assert_eq!(it.name, "Hi");
            }
        }
        assert!(add_text_inner("", "x", 5.0).is_err());
    }
}
