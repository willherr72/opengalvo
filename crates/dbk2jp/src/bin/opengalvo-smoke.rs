//! Hardware smoke test for the dbk2jp driver (TBK 958M / DBK2JP + DPSS).
//!
//!   opengalvo-smoke [--config <machine.json>] <command>
//!
//!   status              unlocked, laser OK (SGIN), inputs (may run the unlock sequence, which writes)
//!   frame [secs]        red guide beam traces a 20 mm square at the centre (laser never fires)
//!   square <pct> <spd> [--at x,y]  FIRES: hatched 5 mm square (default centre +30,0), 0.05 mm pitch
//!   line <secs>         FIRES: one unbroken lit run on a 10 mm line, for the kill test
//!   off                 shutdown only: laser off, red off, pump disarmed
//!
//! Firing commands print power, speed and estimated time and need `FIRE` typed.
//! Ctrl-C stops the run and shuts the machine down.

use dbk2jp::unlock;
use dbk2jp::usb::Board;
use dbk2jp::{Job, Machine, MachineConfig, MarkParams};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

type Seg = ((f64, f64), (f64, f64));

enum Work<'a> {
    Segments(&'a [Seg]),
    Path(&'a [(f64, f64)]),
}

const DEFAULT_CONFIG: &str = "prototype/tbk/machine.json";
const FREQ_KHZ: f64 = 30.0;
const HATCH_PITCH_MM: f64 = 0.05;
const SQUARE_MM: f64 = 5.0;
const SQUARE_CENTRE: (f64, f64) = (30.0, 0.0);
const FRAME_MM: f64 = 20.0;
const LINE_SPEED: f64 = 200.0;
const LINE_POWER: f64 = 40.0;
const LINE_X: (f64, f64) = (30.0, 40.0);
const LINE_Y: f64 = -10.0;

const USAGE: &str = "\
opengalvo-smoke: hardware smoke test for the dbk2jp driver

USAGE:
    opengalvo-smoke [--config <path>] <command>

OPTIONS:
    --config <path>   machine config (default: prototype/tbk/machine.json)
    -h, --help        show this help

COMMANDS:
    status                 unlocked, laser OK, inputs. Never fires, but may run
                           the unlock sequence (that writes to the board).
    frame [secs]           red guide beam traces a 20 mm square at the centre
                           for secs (default 10). The laser never fires.
    square <power%> <mm/s> [--at x,y]
                           FIRES a hatched 5 mm square centred at x,y mm
                           (default 30,0; 0.05 mm pitch, 30 kHz). Needs FIRE typed.
    line <secs>            FIRES one unbroken run back and forth over a 10 mm
                           line at x +30..+40, y -10 mm (40 %, 200 mm/s) for
                           secs. For the kill test. Needs FIRE typed.
    off                    shutdown only: laser off, red off, pump disarmed.

Ctrl-C stops the current run and shuts the machine down.";

fn usage_err(msg: &str) -> String {
    format!("{msg}\n\n{USAGE}")
}

fn seg_len(s: &Seg) -> f64 {
    ((s.1 .0 - s.0 .0).powi(2) + (s.1 .1 - s.0 .1).powi(2)).sqrt()
}

/// Serpentine scanlines over a square: horizontal lines, alternating direction.
fn square_hatch(centre: (f64, f64), side: f64, pitch: f64) -> Vec<Seg> {
    let (x0, x1) = (centre.0 - side / 2.0, centre.0 + side / 2.0);
    let y0 = centre.1 - side / 2.0;
    let n = (side / pitch).round() as usize;
    (0..=n)
        .map(|i| {
            let y = y0 + i as f64 * pitch;
            if i % 2 == 0 { ((x0, y), (x1, y)) } else { ((x1, y), (x0, y)) }
        })
        .collect()
}

/// One polyline back and forth over the kill-test line, so the laser stays lit throughout.
fn kill_line(secs: f64) -> Vec<(f64, f64)> {
    let pass_s = (LINE_X.1 - LINE_X.0) / LINE_SPEED;
    let n = ((secs / pass_s).ceil() as usize).max(1);
    (0..=n).map(|i| (if i % 2 == 0 { LINE_X.0 } else { LINE_X.1 }, LINE_Y)).collect()
}

fn open_machine(cfg_path: &str) -> Result<Machine, String> {
    let text = std::fs::read_to_string(cfg_path).map_err(|e| format!("cannot read config {cfg_path}: {e}"))?;
    let cfg = MachineConfig::from_prototype_json(&text)?;
    let board = Board::open(0).map_err(|e| e.to_string())?;
    Machine::open(board, cfg)
}

/// Print the plan and require the exact word FIRE.
fn confirm_fire(power: f64, speed: f64, est_s: f64, what: &str, confirming: &AtomicBool) -> Result<(), String> {
    println!("About to FIRE the laser: {what}");
    println!("  power    {power} %");
    println!("  speed    {speed} mm/s");
    println!("  estimate about {est_s:.1} s of marking (plus a few seconds to arm and disarm)");
    println!("Goggles on (808 + 1064 nm), lid closed. Type FIRE and press Enter to proceed:");
    print!("> ");
    let _ = std::io::stdout().flush();
    confirming.store(true, Ordering::SeqCst);
    let mut line = String::new();
    let n = std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    confirming.store(false, Ordering::SeqCst);
    if n == 0 || line.trim_end_matches(['\r', '\n']) != "FIRE" {
        return Err("not confirmed (you must type exactly FIRE): nothing was fired".into());
    }
    Ok(())
}

fn run_mark(m: &mut Machine, work: Work, power: f64, speed: f64, stop: &AtomicBool) -> Result<(), String> {
    let p = MarkParams { power_pct: power, speed_mm_s: speed, freq_khz: FREQ_KHZ };
    let r = match work {
        Work::Segments(s) => m.mark_segments(s, &p, stop),
        Work::Path(pts) => m.mark_path(pts, &p, stop),
    };
    m.shutdown();
    let warned = report_warnings(m);
    let r = r?;
    println!("done: {} vectors, {:.2} s{}", r.vectors, r.seconds, if r.stopped { " (STOPPED early)" } else { "" });
    warned
}

/// Print every driver warning to stderr; Err if there were any.
fn report_warnings(m: &mut Machine) -> Result<(), String> {
    let w = m.take_warnings();
    for line in &w {
        eprintln!("WARNING: {line}");
    }
    if w.is_empty() {
        Ok(())
    } else {
        Err(format!("{} warning(s): the laser may not be safe, check the supply current and power-cycle if in doubt", w.len()))
    }
}

fn status() -> Result<(), String> {
    // A bare Job in "fiber" mode that never programs an output: only status reads.
    let board = Board::open(0).map_err(|e| e.to_string())?;
    let mut j = Job::new(board, "fiber", None)?;
    let mut unlocked = j.unlocked();
    if !unlocked {
        unlock::unlock(&mut j.board, None, true);
        unlocked = j.unlocked();
    }
    println!("unlocked: {unlocked}");
    match j.sgin() {
        Some(ok) => println!("laser OK (SGIN): {ok}"),
        None => println!("laser OK (SGIN): no reply"),
    }
    match j.inputs() {
        Some(v) => println!("inputs: 0x{v:02X}"),
        None => println!("inputs: no reply"),
    }
    Ok(())
}

fn real_main() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let mut cfg_path = DEFAULT_CONFIG.to_string();
    if let Some(i) = args.iter().position(|a| a == "--config") {
        if i + 1 >= args.len() {
            return Err(usage_err("--config needs a path"));
        }
        cfg_path = args[i + 1].clone();
        args.drain(i..=i + 1);
    }
    let mut at = SQUARE_CENTRE;
    if let Some(i) = args.iter().position(|a| a == "--at") {
        let v = args.get(i + 1).ok_or_else(|| usage_err("--at needs x,y"))?;
        let parsed = v.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?)));
        at = parsed.filter(|(x, y)| x.is_finite() && y.is_finite()).ok_or_else(|| usage_err("--at needs x,y in mm, e.g. --at 30,-20"))?;
        args.drain(i..=i + 1);
    }
    let Some(cmd) = args.first().cloned() else {
        return Err(usage_err("missing command"));
    };
    let rest = &args[1..];
    let num = |i: usize, name: &str| -> Result<f64, String> {
        rest.get(i)
            .ok_or_else(|| usage_err(&format!("missing <{name}>")))?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| usage_err(&format!("<{name}> must be a positive number")))
    };

    let stop = Arc::new(AtomicBool::new(false));
    let confirming = Arc::new(AtomicBool::new(false));
    {
        let (stop, confirming) = (stop.clone(), confirming.clone());
        ctrlc::set_handler(move || {
            if confirming.load(Ordering::SeqCst) {
                // Nothing programmed yet: just leave.
                std::process::exit(130);
            }
            stop.store(true, Ordering::SeqCst);
        })
        .map_err(|e| format!("cannot install Ctrl-C handler: {e}"))?;
    }

    match cmd.as_str() {
        "status" => status(),
        "off" => match open_machine(&cfg_path) {
            Ok(mut m) => {
                m.shutdown();
                report_warnings(&mut m)?;
                println!("shutdown done: laser off, red off, pump disarmed");
                Ok(())
            }
            Err(e) => {
                eprintln!("could not open the machine ({e}); sending a bare laser-off");
                let board = Board::open(0).map_err(|e| e.to_string())?;
                let mut j = Job::new(board, "fiber", None)?;
                j.laser_off();
                for w in std::mem::take(&mut j.warnings) {
                    eprintln!("WARNING: {w}");
                }
                println!("bare laser-off sent");
                Err("pump NOT disarmed: power-cycle the laser".into())
            }
        },
        "frame" => {
            let secs = if rest.is_empty() { 10.0 } else { num(0, "secs")? };
            let h = FRAME_MM / 2.0;
            let square = vec![vec![(-h, -h), (h, -h), (h, h), (-h, h)]];
            let mut m = open_machine(&cfg_path)?;
            println!("red frame ({FRAME_MM} mm square at centre) for {secs} s; Ctrl-C to stop early");
            {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs_f64(secs));
                    stop.store(true, Ordering::SeqCst);
                });
            }
            let r = m.red_trace(&square, 400.0, &stop);
            m.shutdown();
            let warned = report_warnings(&mut m);
            r?;
            warned?;
            println!("frame done");
            Ok(())
        }
        "square" => {
            let (power, speed) = (num(0, "power%")?, num(1, "speed")?);
            if power > 100.0 {
                return Err(usage_err("<power%> must be at most 100"));
            }
            let segs = square_hatch(at, SQUARE_MM, HATCH_PITCH_MM);
            let est = segs.iter().map(seg_len).sum::<f64>() / speed;
            confirm_fire(power, speed, est, &format!("{SQUARE_MM} mm hatched square at x {} mm, y {} mm, {} lines", at.0, at.1, segs.len()), &confirming)?;
            let mut m = open_machine(&cfg_path)?;
            run_mark(&mut m, Work::Segments(&segs), power, speed, &stop)
        }
        "line" => {
            let secs = num(0, "secs")?;
            let pts = kill_line(secs);
            let est = pts.windows(2).map(|w| seg_len(&(w[0], w[1]))).sum::<f64>() / LINE_SPEED;
            confirm_fire(LINE_POWER, LINE_SPEED, est, "unbroken run over a 10 mm line (kill test)", &confirming)?;
            let mut m = open_machine(&cfg_path)?;
            run_mark(&mut m, Work::Path(&pts), LINE_POWER, LINE_SPEED, &stop)
        }
        other => Err(usage_err(&format!("unknown command `{other}`"))),
    }
}

fn main() {
    if let Err(e) = real_main() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
