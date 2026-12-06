#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dbk2jp::{Board, Job, Machine, MachineConfig};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use watchdog::{watch, Outcome};

struct Log(Option<std::fs::File>);

impl Log {
    fn open(path: &Path) -> Log {
        Log(std::fs::OpenOptions::new().create(true).append(true).open(path).ok())
    }
    fn line(&mut self, msg: &str) {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        if let Some(f) = &mut self.0 {
            let _ = writeln!(f, "[{t:.3}] {msg}");
        }
    }
}

fn load_config(path: Option<&Path>, log: &mut Log) -> MachineConfig {
    let Some(p) = path else { return MachineConfig::default() };
    let Ok(s) = std::fs::read_to_string(p) else {
        log.line("config missing or unreadable, using defaults");
        return MachineConfig::default();
    };
    match serde_json::from_str::<MachineConfig>(&s) {
        Ok(c) => c,
        Err(_) => MachineConfig::from_prototype_json(&s).unwrap_or_else(|e| {
            log.line(&format!("config invalid ({e}), using defaults"));
            MachineConfig::default()
        }),
    }
}

fn open_board(log: &mut Log) -> Option<Board> {
    let start = Instant::now();
    loop {
        match Board::open(0) {
            Ok(b) => return Some(b),
            Err(e) => {
                if start.elapsed() >= Duration::from_secs(5) {
                    log.line(&format!("could not open board within 5 s: {e}"));
                    return None;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut config: Option<PathBuf> = None;
    while let Some(a) = args.next() {
        if a == "--config" {
            config = args.next().map(PathBuf::from);
        }
    }
    let log_path = config
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.join("watchdog.log")))
        .unwrap_or_else(|| PathBuf::from("watchdog.log"));
    let mut log = Log::open(&log_path);
    log.line("watchdog started");

    let stdin = std::io::stdin();
    if watch(stdin.lock()) == Outcome::CleanExit {
        log.line("app said bye, exiting");
        return;
    }
    log.line("app died without bye: shutting the laser down");
    let cfg = load_config(config.as_deref(), &mut log);
    let Some(board) = open_board(&mut log) else { return };
    match Machine::open(board, cfg) {
        Ok(mut m) => {
            m.shutdown();
            let w = m.take_warnings();
            if w.is_empty() {
                log.line("shutdown complete");
            }
            for x in w {
                log.line(&format!("warning: {x}"));
            }
        }
        Err(e) => {
            log.line(&format!("Machine::open failed ({e}); falling back to bare laser off, pump may not be disarmed"));
            match Board::open(0).map_err(|e| e.to_string()).and_then(|b| Job::new(b, "fiber", None)) {
                Ok(mut job) => {
                    job.laser_off();
                    for x in job.warnings.drain(..) {
                        log.line(&format!("warning: {x}"));
                    }
                    log.line("laser off sent");
                }
                Err(e) => log.line(&format!("fallback failed: {e}")),
            }
        }
    }
}
