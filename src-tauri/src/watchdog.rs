//! Supervision of the `opengalvo-watchdog` child process.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Watchdog {
    child: Child,
    stdin: Option<ChildStdin>,
}

#[cfg(windows)]
const EXE: &str = "opengalvo-watchdog.exe";
#[cfg(not(windows))]
const EXE: &str = "opengalvo-watchdog";

/// The watchdog binary next to the app exe; in dev also the workspace target dirs.
pub fn find_exe() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        dirs.push(d);
    }
    if cfg!(debug_assertions) {
        let ws = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target");
        dirs.push(ws.join("debug"));
        dirs.push(ws.join("release"));
    }
    dirs.into_iter().map(|d| d.join(EXE)).find(|p| p.is_file())
}

impl Watchdog {
    pub fn start(exe: &Path, config: &Path) -> Result<Watchdog, String> {
        let mut child = Command::new(exe)
            .arg("--config")
            .arg(config)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start {}: {e}", exe.display()))?;
        let stdin = child.stdin.take();
        Ok(Watchdog { child, stdin })
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Send one `ping` line; false if the pipe is broken.
    pub fn ping(&mut self) -> bool {
        self.send("ping\n")
    }

    fn send(&mut self, line: &str) -> bool {
        match &mut self.stdin {
            Some(s) => s.write_all(line.as_bytes()).and_then(|_| s.flush()).is_ok(),
            None => false,
        }
    }

    /// Kill a child that is unresponsive (broken pipe) before replacing it.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Tell the watchdog the app is quitting cleanly and wait briefly for it.
    pub fn bye(mut self) {
        self.send("bye\n");
        self.stdin = None;
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_exe_is_an_error() {
        let r = Watchdog::start(Path::new("definitely-not-here-opengalvo-watchdog"), Path::new("x.json"));
        assert!(r.is_err());
    }

    #[test]
    fn real_watchdog_says_bye_cleanly_when_built() {
        let Some(exe) = find_exe() else {
            eprintln!("watchdog not built, skipping");
            return;
        };
        let cfg = std::env::temp_dir().join(format!("opengalvo-wd-{}.json", std::process::id()));
        std::fs::write(&cfg, "{}").unwrap();
        let mut w = Watchdog::start(&exe, &cfg).unwrap();
        assert!(w.alive());
        assert!(w.ping());
        let t = Instant::now();
        w.bye();
        assert!(t.elapsed() < Duration::from_secs(2), "bye should end the child, not time out");
        let _ = std::fs::remove_file(&cfg);
        let _ = std::fs::remove_file(std::env::temp_dir().join("watchdog.log"));
    }
}
