//! The device thread: owns the `Machine`, runs every activity, enforces the
//! safety rules (watchdog, check-before-fire, stop, shutdown on quit).

use crate::store::Store;
use dbk2jp::{Machine, MachineConfig, MarkParams, MarkProgress};
use engrave_core::{CompiledJob, Pt};
use serde::Serialize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Why Fire/Dry run are refused without the watchdog, with the fix that fits
/// this build: a dev build lacks the sidecar, an installed app lost it.
pub const WATCHDOG_MSG: &str = if cfg!(debug_assertions) {
    "Safety watchdog not running \u{2014} build it with `npm run build:watchdog`"
} else {
    "Safety watchdog not running \u{2014} the safety watchdog (opengalvo-watchdog.exe) is missing next to the app: reinstall, or check antivirus quarantine"
};
const RED_SPEED_MM_S: f64 = 400.0;
const ORIENT_MAX: Duration = Duration::from_secs(20);
/// Fallback when the OS cannot report USB plug/unplug events: how often an
/// idle, connected board is asked whether it is still there. With events
/// (`set_idle_poll(None)`) an idle board sees no USB traffic at all.
const DEFAULT_IDLE_POLL: Duration = Duration::from_secs(1);
/// Unanswered pings in a row before the board counts as lost (one missed
/// reply can be a hiccup; an unplugged board fails every time).
const PING_MISSES: u32 = 2;
const LOST_MSG: &str = "Connection to the laser was lost (USB unplugged or laser powered off). Plug it back in and press Connect.";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind")]
pub enum Activity {
    Idle,
    Framing,
    DryRun,
    Firing { pass: usize, passes: usize },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DeviceStatus {
    pub connected: bool,
    pub activity: Activity,
    pub watchdog: bool,
    pub message: Option<String>,
    pub profile: String,
}

pub enum Cmd {
    Connect,
    Disconnect,
    Frame(Vec<Vec<Pt>>),
    StopFrame,
    DryRun(Vec<Vec<Pt>>),
    Fire(CompiledJob),
    OrientTrace,
    Stop,
    Quit,
    /// Internal: the watchdog supervisor reports the child's health.
    Watchdog(bool),
    /// Internal: the OS saw a laser board (same USB id) arrive or leave.
    UsbChanged { removed: bool },
}

#[derive(Clone, Debug)]
pub enum DeviceEvent {
    Status(DeviceStatus),
    /// `pass`/`passes` count repeats (1-based current pass, total repeats).
    Progress { sent_s: f64, total_s: f64, pass: usize, passes: usize },
    Done { stopped: bool, warnings: Vec<String> },
    Error(String),
}

pub type Opener = Box<dyn Fn(&MachineConfig) -> Result<Machine, String> + Send>;

/// A command plus the stop epoch read when it was sent: a Stop (epoch bump)
/// after that cancels it, even while it waits in the queue.
struct Env {
    cmd: Cmd,
    epoch: u64,
}

pub struct Device {
    tx: Mutex<Sender<Env>>,
    epoch: Arc<AtomicU64>,
    /// Claimed (compare_exchange) by Fire/DryRun/OrientTrace from before they
    /// compile until the worker ends that activity.
    busy: Arc<AtomicBool>,
    /// A shutdown reported a failed pump disarm: do not tell the watchdog `bye`.
    disarm_failed: Arc<AtomicBool>,
    status: Arc<Mutex<DeviceStatus>>,
    stop: Arc<AtomicBool>,
    quitting: Arc<AtomicBool>,
    /// Idle liveness poll period in ms; 0 = off (USB events are used instead).
    idle_poll_ms: Arc<AtomicU64>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

/// Gives the claim back if dropped while armed (build error or panic).
struct ClaimGuard<'a> {
    dev: &'a Device,
    armed: bool,
}

impl Drop for ClaimGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.dev.release();
        }
    }
}

/// Holds the machine while an activity runs. If the activity panics, Drop
/// runs the shutdown and parks its warnings where `panicked` can read them.
struct Guard {
    m: Option<Machine>,
    sink: Arc<Mutex<Vec<String>>>,
}

impl Guard {
    fn new(m: Machine, sink: Arc<Mutex<Vec<String>>>) -> Guard {
        Guard { m: Some(m), sink }
    }
    fn take(&mut self) -> Machine {
        self.m.take().expect("machine already taken")
    }
}

impl Deref for Guard {
    type Target = Machine;
    fn deref(&self) -> &Machine {
        self.m.as_ref().expect("machine already taken")
    }
}

impl DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut Machine {
        self.m.as_mut().expect("machine already taken")
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut m) = self.m.take() {
            m.shutdown();
            let w = m.take_warnings();
            self.sink.lock().unwrap_or_else(|p| p.into_inner()).extend(w);
        }
    }
}

type Emit = Arc<Mutex<Box<dyn Fn(DeviceEvent) + Send>>>;

impl Device {
    pub fn spawn(store: Store, events: impl Fn(DeviceEvent) + Send + 'static, opener: Opener) -> Device {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(DeviceStatus {
            connected: false,
            activity: Activity::Idle,
            watchdog: false,
            message: None,
            profile: store.machine().profile,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let quitting = Arc::new(AtomicBool::new(false));
        let epoch = Arc::new(AtomicU64::new(0));
        let busy = Arc::new(AtomicBool::new(false));
        let disarm_failed = Arc::new(AtomicBool::new(false));
        let idle_poll_ms = Arc::new(AtomicU64::new(DEFAULT_IDLE_POLL.as_millis() as u64));
        let emit: Emit = Arc::new(Mutex::new(Box::new(events)));
        let (ptx, prx) = mpsc::channel::<DeviceEvent>();
        let fwd_emit = emit.clone();
        let forwarder = std::thread::spawn(move || {
            for ev in prx {
                (fwd_emit.lock().unwrap_or_else(|p| p.into_inner()))(ev);
            }
        });
        let worker = Worker {
            rx,
            pending: None,
            store,
            opener,
            machine: None,
            status: status.clone(),
            stop: stop.clone(),
            quitting: quitting.clone(),
            epoch: epoch.clone(),
            busy: busy.clone(),
            job_cmd: false,
            sink: Arc::new(Mutex::new(Vec::new())),
            disarm_failed: disarm_failed.clone(),
            emit,
            progress_tx: ptx,
            progress_ctx: Arc::new(Mutex::new((0, 0))),
            ping_misses: 0,
            idle_poll_ms: idle_poll_ms.clone(),
        };
        let handle = std::thread::spawn(move || {
            worker.run();
            let _ = forwarder.join();
        });
        Device { tx: Mutex::new(tx), epoch, busy, disarm_failed, status, stop, quitting, idle_poll_ms, handle: Mutex::new(Some(handle)) }
    }

    /// How an idle, connected board is checked for unplugging: `Some(period)`
    /// polls it, `None` relies on `usb_changed` events from the OS.
    pub fn set_idle_poll(&self, every: Option<Duration>) {
        let ms = every.map_or(0, |d| d.as_millis().max(1) as u64);
        self.idle_poll_ms.store(ms, Ordering::SeqCst);
    }

    /// The OS reports a laser board arriving or leaving: check the one we hold.
    pub fn usb_changed(&self, removed: bool) {
        let _ = self.send(Cmd::UsbChanged { removed });
    }

    /// Cancel everything running or queued: bump the epoch, then raise the flag.
    pub fn request_stop(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Claim the laser for a job (Fire/DryRun/OrientTrace) and read the stop
    /// epoch: do this BEFORE compiling, so a Stop pressed meanwhile cancels it.
    /// Refuses at once if another job holds the claim.
    pub fn claim(&self) -> Result<u64, String> {
        self.busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| "The laser is busy: press Stop first".to_string())?;
        Ok(self.epoch.load(Ordering::SeqCst))
    }

    /// Give a claim back (compile failed, or the send failed).
    pub fn release(&self) {
        self.busy.store(false, Ordering::SeqCst);
    }

    /// Claim, build the job command (compile) and queue it stamped with the
    /// epoch read before the build. A build error releases the claim.
    pub fn send_job(&self, build: impl FnOnce() -> Result<Cmd, String>) -> Result<(), String> {
        let epoch = self.claim()?;
        // Releases the claim if `build` errors or panics (e.g. inside compile).
        let mut guard = ClaimGuard { dev: self, armed: true };
        let c = build()?;
        let r = self.send_at(c, epoch);
        guard.armed = false; // the worker owns the claim now (send_at releases on failure)
        r
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Queue a command. Job commands claim the laser themselves.
    pub fn send(&self, c: Cmd) -> Result<(), String> {
        if matches!(c, Cmd::Fire(_) | Cmd::DryRun(_) | Cmd::OrientTrace) {
            let e = self.claim()?;
            return self.send_at(c, e);
        }
        let e = self.epoch.load(Ordering::SeqCst);
        self.send_at(c, e)
    }

    /// Queue `c` stamped with `epoch` (job commands must hold the claim).
    /// Stop-like commands (and any job while framing) also raise the stop flag
    /// so a blocked trace or mark returns at once.
    fn send_at(&self, c: Cmd, epoch: u64) -> Result<(), String> {
        let activity = self.status().activity;
        let job = matches!(c, Cmd::Fire(_) | Cmd::DryRun(_) | Cmd::OrientTrace);
        match &c {
            Cmd::Stop | Cmd::Disconnect => self.request_stop(),
            Cmd::Quit => {
                self.quitting.store(true, Ordering::SeqCst);
                self.request_stop();
            }
            // A frame request must not queue up behind a running job.
            Cmd::Frame(_) if self.busy.load(Ordering::SeqCst) => return Ok(()),
            // "Stop framing" must not kill a firing job (or one about to start),
            // but does end framing, a dry run and the orient trace.
            Cmd::StopFrame if matches!(activity, Activity::Firing { .. }) || (self.busy.load(Ordering::SeqCst) && activity == Activity::Idle) => return Ok(()),
            Cmd::Watchdog(_) | Cmd::UsbChanged { .. } => {}
            _ if matches!(activity, Activity::Framing | Activity::DryRun) => self.stop.store(true, Ordering::SeqCst),
            _ => {}
        }
        let epoch = if matches!(c, Cmd::Stop | Cmd::Disconnect | Cmd::Quit) { self.epoch.load(Ordering::SeqCst) } else { epoch };
        let r = self.tx.lock().unwrap_or_else(|p| p.into_inner()).send(Env { cmd: c, epoch }).map_err(|_| "device thread is not running".to_string());
        if r.is_err() && job {
            self.release();
        }
        r
    }

    /// Report the watchdog child's health (Fire and DryRun need it).
    pub fn set_watchdog(&self, ok: bool) {
        let _ = self.send(Cmd::Watchdog(ok));
    }

    pub fn status(&self) -> DeviceStatus {
        self.status.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Quit: stop any activity, shut the laser down, wait for the thread (at
    /// most `timeout`). True only if the thread ended and no disarm failed:
    /// only then is it right to tell the watchdog `bye`.
    pub fn quit_and_join(&self, timeout: Duration) -> bool {
        let _ = self.send(Cmd::Quit);
        let h = self.handle.lock().unwrap_or_else(|p| p.into_inner()).take();
        let Some(h) = h else { return !self.disarm_failed.load(Ordering::SeqCst) };
        let end = Instant::now() + timeout;
        while !h.is_finished() {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = h.join();
        !self.disarm_failed.load(Ordering::SeqCst)
    }
}

struct Worker {
    rx: Receiver<Env>,
    pending: Option<Env>,
    store: Store,
    opener: Opener,
    machine: Option<Machine>,
    status: Arc<Mutex<DeviceStatus>>,
    stop: Arc<AtomicBool>,
    quitting: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
    /// The command being handled is a job that holds the claim.
    job_cmd: bool,
    /// Shutdown warnings from a machine lost to a panic (see `Guard`).
    sink: Arc<Mutex<Vec<String>>>,
    disarm_failed: Arc<AtomicBool>,
    emit: Emit,
    progress_tx: Sender<DeviceEvent>,
    /// (current pass, total passes) for progress events.
    progress_ctx: Arc<Mutex<(usize, usize)>>,
    /// Unanswered idle pings in a row.
    ping_misses: u32,
    idle_poll_ms: Arc<AtomicU64>,
}

impl Worker {
    fn run(mut self) {
        loop {
            let env = match self.pending.take() {
                Some(c) => c,
                // Connected and idle: wake up now and then to check the board
                // is still there, so an unplug shows up without a command.
                None if self.machine.is_some() && self.idle_poll().is_some() => match self.rx.recv_timeout(self.idle_poll().unwrap()) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => {
                        self.ping();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match self.rx.recv() {
                    Ok(c) => c,
                    Err(_) => break,
                },
            };
            if matches!(env.cmd, Cmd::Quit) {
                break;
            }
            self.job_cmd = matches!(env.cmd, Cmd::Fire(_) | Cmd::DryRun(_) | Cmd::OrientTrace);
            if catch_unwind(AssertUnwindSafe(|| self.handle(env))).is_err() {
                self.panicked();
            }
            self.release_job();
        }
        self.drop_machine(true);
    }

    fn idle_poll(&self) -> Option<Duration> {
        match self.idle_poll_ms.load(Ordering::SeqCst) {
            0 => None,
            ms => Some(Duration::from_millis(ms)),
        }
    }

    fn ping_once(&mut self) -> bool {
        catch_unwind(AssertUnwindSafe(|| self.machine.as_mut().map_or(true, |m| m.ping()))).unwrap_or(false)
    }

    /// A board like ours left the bus: is it the one we hold? Ask it up to
    /// `PING_MISSES` times; no answer at all means it is gone.
    fn usb_removed(&mut self) {
        if self.machine.is_none() {
            return;
        }
        for i in 0..PING_MISSES {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(50));
            }
            if self.ping_once() {
                return;
            }
        }
        self.ping_misses = 0;
        self.usb_fail(LOST_MSG.to_string(), Vec::new());
    }

    /// Idle liveness poll (fallback): after `PING_MISSES` unanswered status
    /// queries in a row the board is treated as unplugged and the UI is told.
    fn ping(&mut self) {
        let alive = self.ping_once();
        if alive {
            self.ping_misses = 0;
            return;
        }
        self.ping_misses += 1;
        if self.ping_misses >= PING_MISSES {
            self.ping_misses = 0;
            self.usb_fail(LOST_MSG.to_string(), Vec::new());
        }
    }

    fn emit(&self, ev: DeviceEvent) {
        (self.emit.lock().unwrap_or_else(|p| p.into_inner()))(ev);
    }

    fn set(&self, f: impl FnOnce(&mut DeviceStatus)) {
        let s = {
            let mut g = self.status.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut g);
            g.clone()
        };
        self.emit(DeviceEvent::Status(s));
    }

    /// A handler panicked: silence the laser and report, but keep the thread alive.
    fn panicked(&mut self) {
        if let Some(mut m) = self.machine.take() {
            m.shutdown();
            let w = m.take_warnings();
            self.sink.lock().unwrap_or_else(|p| p.into_inner()).extend(w);
        }
        // A machine held by an activity's `Guard` was shut down while unwinding.
        let w: Vec<String> = std::mem::take(&mut *self.sink.lock().unwrap_or_else(|p| p.into_inner()));
        self.note_warnings(&w);
        self.release_job();
        self.set(|s| {
            s.connected = false;
            s.activity = Activity::Idle;
            s.message = Some("Internal error: device handler panicked".into());
        });
        let mut msg = "Internal error in the device thread; the laser was shut down. Reconnect to continue.".to_string();
        if !w.is_empty() {
            msg = format!("{msg} ({})", w.join("; "));
        }
        self.emit(DeviceEvent::Error(msg));
    }

    /// Remember a failed pump disarm so quit does not tell the watchdog `bye`.
    fn note_warnings(&self, w: &[String]) {
        if w.iter().any(|x| x.contains("disarm")) {
            self.disarm_failed.store(true, Ordering::SeqCst);
        }
    }

    /// The job activity is over (any way): give the claim back.
    fn release_job(&mut self) {
        if self.job_cmd {
            self.job_cmd = false;
            self.busy.store(false, Ordering::SeqCst);
        }
    }

    fn stale(&self, epoch: u64) -> bool {
        self.epoch.load(Ordering::SeqCst) != epoch
    }

    /// A Stop arrived after this command was sent: it never runs.
    fn discard(&mut self) {
        self.release_job();
        self.emit(DeviceEvent::Done { stopped: true, warnings: Vec::new() });
    }

    fn set_activity(&self, a: Activity) {
        self.set(|s| s.activity = a);
    }

    /// Clear the stop flag for a new activity sent at `epoch`. False if a Stop
    /// arrived since (checked after the clear, so a Stop is never erased).
    fn clear_stop(&self, epoch: u64) -> bool {
        self.stop.store(self.quitting.load(Ordering::SeqCst), Ordering::SeqCst);
        !self.stale(epoch)
    }

    /// True when another command is already waiting (it is kept in `pending`).
    fn peek(&mut self) -> Option<&Env> {
        if self.pending.is_none() {
            self.pending = self.rx.try_recv().ok();
        }
        self.pending.as_ref()
    }

    fn superseded(&mut self) -> bool {
        matches!(self.peek(), Some(Env { cmd: Cmd::Frame(_) | Cmd::OrientTrace | Cmd::DryRun(_) | Cmd::Fire(_), .. }))
    }

    fn drop_machine(&mut self, report: bool) {
        if let Some(mut m) = self.machine.take() {
            m.shutdown();
            let w = m.take_warnings();
            self.note_warnings(&w);
            if report && !w.is_empty() {
                self.emit(DeviceEvent::Error(w.join("; ")));
            }
        }
        self.set(|s| {
            s.connected = false;
            s.activity = Activity::Idle;
        });
    }

    /// A transport failure: the machine is gone, say so.
    fn usb_fail(&mut self, mut e: String, warnings: Vec<String>) {
        self.note_warnings(&warnings);
        if !warnings.is_empty() {
            e = format!("{e} ({})", warnings.join("; "));
        }
        self.machine = None;
        self.release_job();
        self.set(|s| {
            s.connected = false;
            s.activity = Activity::Idle;
            s.message = Some(e.clone());
        });
        self.emit(DeviceEvent::Error(e));
    }

    fn refuse(&mut self, msg: &str) {
        self.release_job();
        self.emit(DeviceEvent::Error(msg.to_string()));
    }

    fn ready(&self, needs_watchdog: bool) -> Result<(), &'static str> {
        let s = self.status.lock().unwrap_or_else(|p| p.into_inner());
        if !s.connected || self.machine.is_none() {
            return Err("Not connected to the laser");
        }
        if needs_watchdog && !s.watchdog {
            return Err(WATCHDOG_MSG);
        }
        Ok(())
    }

    fn handle(&mut self, env: Env) {
        let e = env.epoch;
        if matches!(env.cmd, Cmd::Frame(_) | Cmd::OrientTrace | Cmd::DryRun(_) | Cmd::Fire(_)) && self.stale(e) {
            return self.discard();
        }
        match env.cmd {
            Cmd::Connect => self.connect(),
            Cmd::Disconnect => self.drop_machine(true),
            Cmd::Watchdog(ok) => {
                if self.status.lock().unwrap_or_else(|p| p.into_inner()).watchdog != ok {
                    self.set(|s| s.watchdog = ok);
                }
            }
            Cmd::Frame(loops) => self.trace(loops, Activity::Framing, false, e),
            Cmd::DryRun(runs) => self.trace(runs, Activity::DryRun, true, e),
            Cmd::Fire(job) => self.fire(job, e),
            Cmd::OrientTrace => self.orient(e),
            Cmd::UsbChanged { removed: true } => self.usb_removed(),
            // A board arriving changes nothing until the user presses Connect.
            Cmd::UsbChanged { removed: false } => {}
            // The flag was already raised by `send`; whatever was running has ended.
            Cmd::StopFrame | Cmd::Stop => {}
            Cmd::Quit => {}
        }
    }

    fn connect(&mut self) {
        self.drop_machine(true);
        let cfg = self.store.machine();
        match (self.opener)(&cfg) {
            Ok(mut m) => {
                let tx = self.progress_tx.clone();
                let ctx = self.progress_ctx.clone();
                m.set_progress(Some(Box::new(move |p: MarkProgress| {
                    let (pass, passes) = *ctx.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = tx.send(DeviceEvent::Progress { sent_s: p.sent_s, total_s: p.total_s, pass, passes });
                })));
                self.machine = Some(m);
                self.ping_misses = 0;
                self.set(|s| {
                    s.connected = true;
                    s.activity = Activity::Idle;
                    s.message = None;
                    s.profile = cfg.profile.clone();
                });
            }
            Err(e) => {
                self.set(|s| {
                    s.connected = false;
                    s.message = Some(e.clone());
                    s.profile = cfg.profile.clone();
                });
                self.emit(DeviceEvent::Error(e));
            }
        }
    }

    /// Frame (red only) or dry run (red trace of the job's runs): loops until stopped.
    fn trace(&mut self, loops: Vec<Vec<Pt>>, activity: Activity, needs_watchdog: bool, epoch: u64) {
        if let Err(m) = self.ready(needs_watchdog) {
            return self.refuse(m);
        }
        let loops: Vec<Vec<Pt>> = loops.into_iter().filter(|l| !l.is_empty()).collect();
        if loops.is_empty() {
            return self.refuse("Nothing to trace");
        }
        if !self.clear_stop(epoch) {
            return self.discard();
        }
        let mut m = Guard::new(self.machine.take().expect("ready checked"), self.sink.clone());
        self.set_activity(activity);
        let r = m.red_trace(&loops, RED_SPEED_MM_S, &self.stop);
        self.finish(m.take(), r.map(|_| true));
    }

    fn orient(&mut self, epoch: u64) {
        if let Err(m) = self.ready(false) {
            return self.refuse(m);
        }
        const C: f64 = 0x8000 as f64;
        const R: f64 = 0x2000 as f64;
        let p = |x: f64, y: f64| (x as u16, y as u16);
        let loops = vec![
            vec![p(C - R, C - R), p(C + R, C - R), p(C + R, C + R), p(C - R, C + R)],
            vec![p(C, C), p(C + R * 0.8, C)],
            vec![p(C, C), p(C, C + R * 0.4)],
        ];
        if !self.clear_stop(epoch) {
            return self.discard();
        }
        let mut m = Guard::new(self.machine.take().expect("ready checked"), self.sink.clone());
        self.set_activity(Activity::Framing);
        let finished = Arc::new(AtomicBool::new(false));
        let (fin, stop) = (finished.clone(), self.stop.clone());
        std::thread::spawn(move || {
            let t = Instant::now();
            while t.elapsed() < ORIENT_MAX && !fin.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(50));
            }
            if !fin.load(Ordering::SeqCst) {
                stop.store(true, Ordering::SeqCst);
            }
        });
        let r = m.red_trace_counts(&loops, 200, &self.stop);
        finished.store(true, Ordering::SeqCst);
        self.finish(m.take(), r.map(|_| true));
    }

    /// Common end of a red-trace activity.
    fn finish(&mut self, mut m: Machine, r: Result<bool, String>) {
        match r {
            Err(e) => {
                // Run the real shutdown now so its warnings are not lost in Drop.
                m.shutdown();
                let w = m.take_warnings();
                drop(m);
                self.usb_fail(e, w);
            }
            Ok(stopped) => {
                let warnings = m.take_warnings();
                self.note_warnings(&warnings);
                self.machine = Some(m);
                self.set_activity(Activity::Idle);
                self.release_job();
                if !self.superseded() {
                    self.emit(DeviceEvent::Done { stopped, warnings });
                }
            }
        }
    }

    fn fire(&mut self, job: CompiledJob, epoch: u64) {
        if let Err(m) = self.ready(true) {
            return self.refuse(m);
        }
        if job.passes.is_empty() {
            return self.refuse("Nothing to fire");
        }
        let params: Vec<MarkParams> = job
            .passes
            .iter()
            .map(|p| MarkParams { power_pct: p.settings.power_pct, speed_mm_s: p.settings.speed_mm_s, freq_khz: p.settings.freq_khz })
            .collect();
        let mut m = Guard::new(self.machine.take().expect("ready checked"), self.sink.clone());
        // Refuse the whole job before anything fires.
        for (i, pass) in job.passes.iter().enumerate() {
            if let Err(e) = m.check_runs(&pass.runs, &params[i]) {
                self.machine = Some(m.take());
                return self.refuse(&format!("Pass {}: {e}", i + 1));
            }
        }
        let total: usize = job.passes.iter().map(|p| p.repeat as usize).sum();
        if total == 0 {
            self.machine = Some(m.take());
            return self.refuse("Nothing to fire");
        }
        if !self.clear_stop(epoch) {
            self.machine = Some(m.take());
            return self.discard();
        }
        let (mut idx, mut stopped, mut err) = (0usize, false, None);
        'all: for (pass, par) in job.passes.iter().zip(&params) {
            for _ in 0..pass.repeat {
                if self.stop.load(Ordering::SeqCst) {
                    stopped = true;
                    break 'all;
                }
                idx += 1;
                *self.progress_ctx.lock().unwrap_or_else(|e| e.into_inner()) = (idx, total);
                self.set_activity(Activity::Firing { pass: idx, passes: total });
                match m.mark_runs(&pass.runs, par, &self.stop) {
                    Ok(r) if r.stopped => {
                        stopped = true;
                        break 'all;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        err = Some(e);
                        break 'all;
                    }
                }
            }
        }
        if let Some(e) = err {
            return self.finish(m.take(), Err(e));
        }
        if stopped {
            m.shutdown();
        }
        self.finish(m.take(), Ok(stopped));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbk2jp::usb::{BoardError, Result as UsbResult, Xfer};
    use dbk2jp::{Board, Transport};
    use engrave_core::{MarkSettings, Pass};

    type Log = Arc<Mutex<Vec<(u8, Vec<u8>)>>>;

    /// Fake board: 0x0102 reports unlocked, other EP6 commands are echoed.
    struct Fake {
        log: Log,
        failing: Arc<AtomicBool>,
        last: Vec<u8>,
    }

    impl Transport for Fake {
        fn path(&self) -> String {
            "fake".into()
        }
        fn xfer(&mut self, ep: u8, payload: &[u8], read_len: usize, _t: u32) -> UsbResult<Xfer> {
            if self.failing.load(Ordering::SeqCst) {
                return Err(BoardError::Transfer("fake board unplugged".into()));
            }
            if read_len > 0 {
                let mut st = vec![0u8; 12];
                st[..2].copy_from_slice(&self.last.get(..2).map(|s| [s[0], s[1]]).unwrap_or([0, 0]));
                st[7] = 2;
                let moved = st.len();
                return Ok(Xfer { nt: 0, usbd: 0, data: st, moved });
            }
            self.log.lock().unwrap().push((ep, payload.to_vec()));
            if ep == 0x06 {
                self.last = payload.to_vec();
            }
            Ok(Xfer { nt: 0, usbd: 0, data: Vec::new(), moved: payload.len() })
        }
        fn abort_pipe(&mut self, _ep: u8) -> bool {
            true
        }
        fn reset_pipe(&mut self, _ep: u8) -> bool {
            true
        }
        fn close(&mut self) {}
    }

    struct Rig {
        dev: Device,
        events: Arc<Mutex<Vec<DeviceEvent>>>,
        log: Log,
        failing: Arc<AtomicBool>,
    }

    fn rig() -> Rig {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let failing = Arc::new(AtomicBool::new(false));
        let events = Arc::new(Mutex::new(Vec::new()));
        let (l, f, e) = (log.clone(), failing.clone(), events.clone());
        let opener: Opener = Box::new(move |cfg| {
            let t = Fake { log: l.clone(), failing: f.clone(), last: Vec::new() };
            let mut m = Machine::open(Board::with_transport(Box::new(t)), cfg.clone())?;
            m.set_pacing(0.0, 0.05);
            Ok(m)
        });
        let dir = std::env::temp_dir().join(format!("opengalvo-dev-{}-{:?}", std::process::id(), std::thread::current().id()));
        let dev = Device::spawn(Store::new(dir), move |ev| e.lock().unwrap().push(ev), opener);
        Rig { dev, events, log, failing }
    }

    impl Rig {
        fn wait(&self, what: &str, f: impl Fn(&[DeviceEvent]) -> bool) {
            let end = Instant::now() + Duration::from_secs(10);
            while Instant::now() < end {
                if f(&self.events.lock().unwrap()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("timed out waiting for {what}; events: {:?}", self.events.lock().unwrap());
        }
        fn ready(&self) {
            self.dev.set_watchdog(true);
            self.dev.send(Cmd::Connect).unwrap();
            self.wait("connected", |e| e.iter().any(|x| matches!(x, DeviceEvent::Status(s) if s.connected && s.watchdog)));
        }
        fn errors(&self) -> Vec<String> {
            self.events.lock().unwrap().iter().filter_map(|e| if let DeviceEvent::Error(m) = e { Some(m.clone()) } else { None }).collect()
        }
    }

    /// One pass at ~10 s of marking (100 mm at 10 mm/s), starting at the field centre.
    fn long_job() -> CompiledJob {
        let run: Vec<Pt> = (0..=200).map(|i| (i as f64 * 0.5 - 50.0, 0.0)).collect();
        job_of(vec![(run, 1)])
    }

    fn job_of(passes: Vec<(Vec<Pt>, u32)>) -> CompiledJob {
        CompiledJob {
            passes: passes
                .into_iter()
                .map(|(run, repeat)| Pass {
                    settings: MarkSettings { power_pct: 10.0, speed_mm_s: 10.0, freq_khz: 30.0, ..Default::default() },
                    runs: vec![run],
                    repeat,
                })
                .collect(),
            estimate_s: 10.0,
            lit_mm: 100.0,
            bbox: None,
        }
    }

    fn square() -> Vec<Vec<Pt>> {
        vec![vec![(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)]]
    }

    fn activity_seq(e: &[DeviceEvent]) -> Vec<Activity> {
        let mut v: Vec<Activity> = Vec::new();
        for x in e {
            if let DeviceEvent::Status(s) = x {
                if v.last() != Some(&s.activity) {
                    v.push(s.activity.clone());
                }
            }
        }
        v
    }

    #[test]
    fn fire_without_connect_is_refused() {
        let r = rig();
        r.dev.set_watchdog(true);
        r.dev.send(Cmd::Fire(long_job())).unwrap();
        r.wait("error", |e| e.iter().any(|x| matches!(x, DeviceEvent::Error(m) if m.contains("Not connected"))));
        assert!(r.log.lock().unwrap().is_empty());
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn fire_and_dry_run_without_watchdog_are_refused() {
        let r = rig();
        r.dev.send(Cmd::Connect).unwrap();
        r.wait("connected", |e| e.iter().any(|x| matches!(x, DeviceEvent::Status(s) if s.connected)));
        let n = r.log.lock().unwrap().len();
        r.dev.send(Cmd::Fire(long_job())).unwrap();
        r.wait("fire error", |e| e.iter().any(|x| matches!(x, DeviceEvent::Error(m) if m.contains("watchdog"))));
        r.dev.send(Cmd::DryRun(square())).unwrap();
        r.wait("two errors", |e| e.iter().filter(|x| matches!(x, DeviceEvent::Error(m) if m.contains("watchdog"))).count() == 2);
        assert_eq!(r.log.lock().unwrap().len(), n, "nothing may be written when refused");
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn frame_then_fire_stops_framing_first() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::Frame(square())).unwrap();
        r.wait("framing", |e| activity_seq(e).contains(&Activity::Framing));
        r.dev.send(Cmd::Fire(job_of(vec![(vec![(0.0, 0.0), (0.5, 0.0)], 1)]))).unwrap();
        r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: false, .. })));
        let seq = activity_seq(&r.events.lock().unwrap());
        let pos = |p: fn(&Activity) -> bool| seq.iter().position(p).unwrap();
        let (f, fire) = (pos(|a| *a == Activity::Framing), pos(|a| matches!(a, Activity::Firing { .. })));
        assert!(f < fire);
        let idle_between = seq[f..fire].contains(&Activity::Idle);
        assert!(idle_between, "framing must end (Idle) before firing: {seq:?}");
        assert!(r.errors().is_empty(), "{:?}", r.errors());
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn repeats_are_separate_armed_jobs_and_counted() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::Fire(job_of(vec![(vec![(0.0, 0.0), (0.5, 0.0)], 2), (vec![(0.0, 0.0), (0.0, 0.5)], 1)]))).unwrap();
        r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { .. })));
        let seq = activity_seq(&r.events.lock().unwrap());
        for k in 1..=3 {
            assert!(seq.contains(&Activity::Firing { pass: k, passes: 3 }), "{seq:?}");
        }
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn bad_pass_refuses_whole_job_before_anything_fires() {
        let r = rig();
        r.ready();
        let n = r.log.lock().unwrap().len();
        // second pass leaves the 208 mm field
        r.dev.send(Cmd::Fire(job_of(vec![(vec![(0.0, 0.0), (0.5, 0.0)], 1), (vec![(0.0, 0.0), (500.0, 0.0)], 1)]))).unwrap();
        r.wait("error", |e| e.iter().any(|x| matches!(x, DeviceEvent::Error(_))));
        assert_eq!(r.log.lock().unwrap().len(), n);
        assert!(r.dev.status().connected, "a refused job is not a USB failure");
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn stop_during_fire_reports_stopped() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::Fire(long_job())).unwrap();
        r.wait("firing", |e| activity_seq(e).iter().any(|a| matches!(a, Activity::Firing { .. })));
        std::thread::sleep(Duration::from_millis(200));
        r.dev.request_stop();
        r.wait("stopped done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: true, .. })));
        r.wait("idle", |_| r.dev.status().activity == Activity::Idle);
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn transport_failure_disconnects_with_error() {
        let r = rig();
        r.ready();
        r.failing.store(true, Ordering::SeqCst);
        r.dev.send(Cmd::Frame(square())).unwrap();
        r.wait("error", |e| e.iter().any(|x| matches!(x, DeviceEvent::Error(_))));
        r.wait("disconnected", |_| !r.dev.status().connected);
        assert_eq!(r.dev.status().activity, Activity::Idle);
        let errs = r.errors();
        assert!(errs.iter().any(|m| m.contains("Power-cycle")), "shutdown warning must reach the Error: {errs:?}");
        assert!(!r.dev.quit_and_join(Duration::from_secs(10)), "a failed disarm means no bye to the watchdog");
    }

    #[test]
    fn unplug_while_idle_is_noticed() {
        let r = rig();
        r.ready();
        r.failing.store(true, Ordering::SeqCst);
        // No command: the idle thread must notice on its own.
        r.wait("disconnected", |_| !r.dev.status().connected);
        assert_eq!(r.dev.status().activity, Activity::Idle);
        let errs = r.errors();
        assert!(errs.iter().any(|m| m.contains("was lost")), "the user is told why: {errs:?}");
        // Plugged back in: Connect works again.
        r.failing.store(false, Ordering::SeqCst);
        r.dev.send(Cmd::Connect).unwrap();
        r.wait("reconnected", |_| r.dev.status().connected);
        let _ = r.dev.quit_and_join(Duration::from_secs(10));
    }

    #[test]
    fn usb_removal_event_disconnects_without_polling() {
        let r = rig();
        r.dev.set_idle_poll(None);
        r.ready();
        r.failing.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(1500));
        assert!(r.dev.status().connected, "with polling off, nothing touches USB while idle");
        r.dev.usb_changed(true);
        r.wait("disconnected", |_| !r.dev.status().connected);
        assert!(r.errors().iter().any(|m| m.contains("was lost")));
        let _ = r.dev.quit_and_join(Duration::from_secs(10));
    }

    #[test]
    fn usb_events_for_a_live_board_change_nothing() {
        let r = rig();
        r.dev.set_idle_poll(None);
        r.ready();
        r.dev.send(Cmd::Frame(square())).unwrap();
        r.wait("framing", |_| r.dev.status().activity == Activity::Framing);
        r.dev.usb_changed(false);
        r.dev.usb_changed(true);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(r.dev.status().activity, Activity::Framing, "a USB event must not stop the frame");
        r.dev.send(Cmd::StopFrame).unwrap();
        r.wait("idle", |_| r.dev.status().activity == Activity::Idle);
        r.dev.usb_changed(true);
        std::thread::sleep(Duration::from_millis(300));
        assert!(r.dev.status().connected, "the board still answers");
        assert!(r.errors().is_empty(), "{:?}", r.errors());
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn quit_while_firing_shuts_down_and_exits() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::Fire(long_job())).unwrap();
        r.wait("firing", |e| activity_seq(e).iter().any(|a| matches!(a, Activity::Firing { .. })));
        wait_marking(&r);
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
        let log = r.log.lock().unwrap();
        let ep2: Vec<&Vec<u8>> = log.iter().filter(|(ep, b)| *ep == 0x02 && b.len() > 12).map(|(_, b)| b).collect();
        // shutdown ends with an arm pass (header 0211/0x1100) after the last marking header
        let last_arm = ep2.iter().rposition(|b| b[..12] == dbk2jp::cmd(0x0211, 0x1100, 0x0100, 0, 0, 0)[..]).expect("a disarm batch");
        let last_mark = ep2.iter().rposition(|b| b[..12] == dbk2jp::cmd(0x0211, 0x3300, 0x0100, 8000, 0, 0)[..]);
        assert!(last_mark.is_some(), "the job must have started marking");
        assert!(last_mark.map_or(true, |m| last_arm > m), "shutdown must disarm after the last marking header");
        assert!(r.events.lock().unwrap().iter().any(|e| matches!(e, DeviceEvent::Done { stopped: true, .. })));
    }

    fn marks(r: &Rig) -> usize {
        r.log.lock().unwrap().iter().filter(|(ep, b)| *ep == 0x02 && b.len() >= 12 && b[..12] == dbk2jp::cmd(0x0211, 0x3300, 0x0100, 8000, 0, 0)[..]).count()
    }

    /// Wait until the job's marking header has been written (arming comes first).
    fn wait_marking(r: &Rig) {
        let end = Instant::now() + Duration::from_secs(10);
        while marks(r) == 0 {
            assert!(Instant::now() < end, "never started marking");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn stop_right_after_fire_never_marks() {
        for _ in 0..5 {
            let r = rig();
            r.ready();
            r.dev.send(Cmd::Fire(long_job())).unwrap();
            r.dev.request_stop();
            r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: true, .. })));
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(marks(&r), 0, "a Stop right after Fire must prevent marking");
            assert!(r.dev.quit_and_join(Duration::from_secs(10)));
        }
    }

    #[test]
    fn fire_queued_during_firing_is_refused_and_stop_ends_all() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::Fire(long_job())).unwrap();
        r.wait("firing", |e| activity_seq(e).iter().any(|a| matches!(a, Activity::Firing { .. })));
        wait_marking(&r);
        assert!(r.dev.send(Cmd::Fire(long_job())).is_err(), "second job while firing is refused");
        assert!(r.dev.send(Cmd::DryRun(square())).is_err());
        r.dev.request_stop();
        r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: true, .. })));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(marks(&r), 1, "only the first job may mark");
        assert_eq!(r.dev.status().activity, Activity::Idle);
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn fire_queued_before_stop_during_frame_gap_is_cancelled() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::Frame(square())).unwrap();
        r.wait("framing", |e| activity_seq(e).contains(&Activity::Framing));
        r.dev.send(Cmd::Fire(long_job())).unwrap();
        r.dev.request_stop();
        r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: true, .. })));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(marks(&r), 0);
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn stop_during_compile_cancels_the_job() {
        let r = rig();
        r.ready();
        // the "compile" takes a while; Stop is pressed meanwhile
        r.dev.send_job(|| {
            r.dev.request_stop();
            Ok(Cmd::Fire(long_job()))
        })
        .unwrap();
        r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: true, .. })));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(marks(&r), 0);
        assert!(!r.dev.send(Cmd::Fire(long_job())).is_err(), "claim is released after the discard");
        r.dev.request_stop();
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn double_fire_from_two_threads_marks_once() {
        let r = rig();
        r.ready();
        let results: Vec<Result<(), String>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..2)
                .map(|_| {
                    sc.spawn(|| {
                        r.dev.send_job(|| {
                            std::thread::sleep(Duration::from_millis(100)); // compile
                            Ok(Cmd::Fire(long_job()))
                        })
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(results.iter().filter(|x| x.is_ok()).count(), 1, "{results:?}");
        wait_marking(&r);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(marks(&r), 1);
        r.dev.request_stop();
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn panic_while_compiling_releases_the_claim() {
        let r = rig();
        r.ready();
        let res = std::panic::catch_unwind(AssertUnwindSafe(|| r.dev.send_job(|| -> Result<Cmd, String> { panic!("compile blew up") })));
        assert!(res.is_err());
        assert!(!r.dev.is_busy());
        assert!(r.dev.send(Cmd::Fire(job_of(vec![(vec![(0.0, 0.0), (0.5, 0.0)], 1)]))).is_ok());
        r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { stopped: false, .. })));
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn stop_frame_ends_a_dry_run_and_orient_trace() {
        let r = rig();
        r.ready();
        r.dev.send(Cmd::DryRun(square())).unwrap();
        r.wait("dry run", |e| activity_seq(e).contains(&Activity::DryRun));
        r.dev.send(Cmd::StopFrame).unwrap();
        r.wait("idle", |_| r.dev.status().activity == Activity::Idle && !r.dev.is_busy());
        r.dev.send(Cmd::OrientTrace).unwrap();
        r.wait("orient", |_| r.dev.status().activity == Activity::Framing);
        r.dev.send(Cmd::StopFrame).unwrap();
        r.wait("idle2", |_| r.dev.status().activity == Activity::Idle && !r.dev.is_busy());
        assert!(r.errors().is_empty(), "{:?}", r.errors());
        assert!(r.dev.quit_and_join(Duration::from_secs(10)));
    }

    #[test]
    fn watchdog_message_fits_the_build() {
        if cfg!(debug_assertions) {
            assert!(WATCHDOG_MSG.contains("npm run build:watchdog"), "{WATCHDOG_MSG}");
        } else {
            assert!(WATCHDOG_MSG.contains("reinstall") && WATCHDOG_MSG.contains("opengalvo-watchdog.exe"), "{WATCHDOG_MSG}");
        }
        assert!(!WATCHDOG_MSG.contains("cargo build -p watchdog"));
    }

    /// Simulated end to end: PNG file -> import -> job summary -> Fire through
    /// the `fire` command's path -> exact wire sequence on a fake board; then a
    /// dry run of the same item through the `dry_run` command's path.
    mod e2e {
        use super::*;
        use crate::geometry::{import_file_inner, job_summary_inner};
        use dbk2jp::profile::tbk_dpss;
        use dbk2jp::{cmd, set_power_raw};
        use engrave_core::Item;

        fn cmds(b: &[u8]) -> Vec<[u16; 6]> {
            b.chunks(12).map(|c| std::array::from_fn(|i| u16::from_be_bytes([c[i * 2], c[i * 2 + 1]]))).collect()
        }

        /// Name one EP 0x02 batch: L (laser_off), R (red beam header),
        /// A<byte> (arm pass), H (mark header), V (vectors only), else `?`.
        fn label(b: &[u8]) -> String {
            let off: Vec<u8> = [cmd(0x0211, 0x1100, 0, 0, 0, 0), cmd(0x0210, 0, 0, 0, 0, 0), cmd(0x0217, 0, 0, 0, 0, 0), cmd(0x0208, 0, 0, 0, 0, 0)].concat();
            let red: Vec<u8> = [cmd(0x0211, 0x1100, 0, 0, 0, 0), set_power_raw(30.0, 0, 0, 0.0), cmd(0x0217, 0, 0, 0, 0, 0), cmd(0x0208, 0, 0, 0, 0, 0)].concat();
            let c = cmds(b);
            if b == off.as_slice() {
                return "L".into();
            }
            if b == red.as_slice() {
                return "R".into();
            }
            if c.iter().all(|x| x[0] == 0x0241 || x[0] == 0x0243) {
                return "V".into();
            }
            if c.len() == 15 && c[0] == [0x0211, 0x1100, 0x0100, 0, 0, 0] {
                let park = (c[4][2], c[4][3]);
                if let Some(byte) = (0..=255u8).find(|&x| tbk_dpss().arm_batch(x, park) == b) {
                    return format!("A{byte:02X}");
                }
            }
            if c.first() == Some(&[0x0211, 0x3300, 0x0100, 8000, 0, 0]) {
                let start = (c[c.len() - 1][2], c[c.len() - 1][3]);
                if tbk_dpss().mark_header(0x66, 30.0, start) == b {
                    return "H".into();
                }
            }
            format!("?{:04X}", c.first().map_or(0, |x| x[0]))
        }

        /// Labels of the EP 0x02 batches from `skip` on, runs of V collapsed.
        fn labels(log: &[(u8, Vec<u8>)], skip: usize) -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for (_, b) in log.iter().skip(skip).filter(|(ep, _)| *ep == 0x02) {
                let l = label(b);
                if !(l == "V" && out.last().map(String::as_str) == Some("V")) {
                    out.push(l);
                }
            }
            out
        }

        fn wait_long(r: &Rig, what: &str, f: impl Fn(&[DeviceEvent]) -> bool) {
            let end = Instant::now() + Duration::from_secs(90);
            while Instant::now() < end {
                if f(&r.events.lock().unwrap()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("timed out waiting for {what}; events: {:?}", r.events.lock().unwrap());
        }

        /// A 200 px black disc on white, encoded in memory, written to a temp dir,
        /// imported at 20 mm wide with power 40 % and speed 500 mm/s.
        fn disc_item() -> Item {
            let n = 200u32;
            let c = n as f64 / 2.0;
            let img = image::GrayImage::from_fn(n, n, |x, y| {
                let (dx, dy) = (x as f64 - c, y as f64 - c);
                image::Luma([if dx * dx + dy * dy < (c * 0.6) * (c * 0.6) { 0u8 } else { 255u8 }])
            });
            let mut png = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
            let dir = std::env::temp_dir().join(format!("opengalvo-e2e-{}-{:?}", std::process::id(), std::thread::current().id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("disc.png");
            std::fs::write(&path, &png).unwrap();
            let mut item = import_file_inner(path.to_str().unwrap(), 20.0).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            item.settings.power_pct = 40.0;
            item.settings.speed_mm_s = 500.0;
            item
        }

        /// Every vector coordinate of the EP 0x02 batches from `skip` on, in mm.
        fn vector_points(log: &[(u8, Vec<u8>)], skip: usize, ids: &[u16]) -> Vec<(f64, f64)> {
            let field = MachineConfig::default().field();
            log.iter()
                .skip(skip)
                .filter(|(ep, b)| *ep == 0x02 && label(b) == "V")
                .flat_map(|(_, b)| cmds(b))
                .filter(|c| ids.contains(&c[0]))
                .map(|c| field.to_mm(c[2] as f64, c[3] as f64))
                .collect()
        }

        fn assert_inside(pts: &[(f64, f64)], bb: &engrave_core::BBox, what: &str) {
            let half = MachineConfig::default().field_mm / 2.0;
            let tol = 0.01; // one galvo count is ~0.003 mm on a 208 mm field
            for &(x, y) in pts {
                assert!(x.abs() <= half && y.abs() <= half, "{what} ({x}, {y}) outside the field");
                assert!(
                    x >= bb.x0 - tol && x <= bb.x1 + tol && y >= bb.y0 - tol && y <= bb.y1 + tol,
                    "{what} ({x}, {y}) outside the job bbox {bb:?}"
                );
            }
        }

        #[test]
        fn png_import_to_fire_on_a_fake_board() {
            let cfg = MachineConfig::default();
            let item = disc_item();
            assert!(!item.shape.closed.is_empty(), "the disc traced to a closed outline");

            let s = job_summary_inner(&[item.clone()], &cfg);
            assert_eq!(s.error, None);
            assert_eq!(s.passes.len(), 1, "{s:?}");
            assert!(s.estimate_s > 0.0, "{s:?}");
            assert_eq!((s.passes[0].power_pct, s.passes[0].speed_mm_s), (40.0, 500.0));

            let r = rig();
            r.ready(); // Connect + watchdog alive
            let open_len = r.log.lock().unwrap().len();
            // Exactly what the `fire` command does: claim, compile, queue.
            r.dev.send_job(|| crate::fire_cmd(&[item.clone()], &cfg)).unwrap();
            wait_long(&r, "done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { .. })));
            let log = r.log.lock().unwrap().clone();

            let l = labels(&log, 0);
            assert_eq!(
                l,
                ["L", "A00", "L", /* fire: */ "A00", "L", "A66", "L", "H", "V", "L", "A00", "L"],
                "open = laser_off + arm(0x00); fire = arm(0x00), arm(0x66), header, vectors, laser_off, arm(0x00)"
            );
            assert_eq!(labels(&log, open_len)[..3], ["A00", "L", "A66"], "the fire's batches start after open");

            let bb = match crate::fire_cmd(&[item.clone()], &cfg).unwrap() {
                Cmd::Fire(j) => j.bbox.expect("job bbox"),
                _ => unreachable!(),
            };
            let lit = vector_points(&log, open_len, &[0x0243]);
            assert!(lit.len() > 100, "mark vectors were sent: {}", lit.len());
            assert_inside(&lit, &bb, "mark vector");
            assert_inside(&vector_points(&log, open_len, &[0x0241]), &bb, "jump");

            let ev = r.events.lock().unwrap().clone();
            let done: Vec<_> = ev.iter().filter(|e| matches!(e, DeviceEvent::Done { .. })).collect();
            assert_eq!(done.len(), 1);
            assert!(matches!(done[0], DeviceEvent::Done { stopped: false, warnings } if warnings.is_empty()), "{done:?}");
            assert!(r.errors().is_empty(), "{:?}", r.errors());
            assert!(ev.iter().any(|e| matches!(e, DeviceEvent::Status(s) if s.activity == Activity::Firing { pass: 1, passes: 1 })));
            assert!(ev.iter().any(|e| matches!(e, DeviceEvent::Progress { .. })), "progress was reported");
            assert_eq!(r.dev.status().activity, Activity::Idle);
            assert!(r.dev.quit_and_join(Duration::from_secs(10)));
        }

        #[test]
        fn dry_run_of_the_same_item_only_traces_red() {
            let cfg = MachineConfig::default();
            let item = disc_item();
            let r = rig();
            r.ready();
            let skip = r.log.lock().unwrap().len();
            // Exactly what the `dry_run` command does.
            let runs = match crate::dry_run_cmd(&[item.clone()], &cfg).unwrap() {
                Cmd::DryRun(runs) => runs.len(),
                _ => unreachable!(),
            };
            assert!(runs > 10);
            r.dev.send_job(|| crate::dry_run_cmd(&[item.clone()], &cfg)).unwrap();
            // Two full rounds of the trace.
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                let n = r.log.lock().unwrap().iter().skip(skip).filter(|(ep, b)| *ep == 0x02 && b.len() >= 12 && b[..2] == [0x02, 0x41]).count();
                if n >= 2 * runs {
                    break;
                }
                assert!(Instant::now() < end, "trace never went round twice ({n} of {} batches)", 2 * runs);
                std::thread::sleep(Duration::from_millis(5));
            }
            // What the `stop` command does.
            r.dev.request_stop();
            r.dev.send(Cmd::Stop).unwrap();
            r.wait("done", |e| e.iter().any(|x| matches!(x, DeviceEvent::Done { .. })));
            r.wait("idle", |_| r.dev.status().activity == Activity::Idle && !r.dev.is_busy());
            let log = r.log.lock().unwrap().clone();

            let l = labels(&log, skip);
            assert_eq!(l, ["R", "V", "R"], "red header, red vectors, red header (off)");
            for (_, b) in log.iter().skip(skip).filter(|(ep, _)| *ep == 0x02) {
                for c in cmds(b) {
                    assert_ne!(c[0], 0x0243, "no lit vector in a dry run");
                    if c[0] == 0x0211 {
                        assert_ne!(c[1], 0x3300, "no mark header in a dry run");
                        assert_eq!(c[2], 0, "MO (arm) flag never set in a dry run");
                    }
                }
            }
            let outs: Vec<u16> = log.iter().skip(skip).filter(|(ep, b)| *ep == 0x06 && b[..2] == [0x01, 0x11]).map(|(_, b)| cmds(b)[0][2]).collect();
            assert_eq!(outs.first(), Some(&1), "OUT0 on first: {outs:?}");
            assert_eq!(outs.last(), Some(&0), "OUT0 off last: {outs:?}");
            assert!(log.iter().skip(skip).filter(|(ep, b)| *ep == 0x06 && b[..2] == [0x01, 0x11]).all(|(_, b)| cmds(b)[0][1] == 0), "only port 0");

            let bb = match crate::fire_cmd(&[item], &cfg).unwrap() {
                Cmd::Fire(j) => j.bbox.expect("job bbox"),
                _ => unreachable!(),
            };
            let pts = vector_points(&log, skip, &[0x0241]);
            assert!(!pts.is_empty());
            assert_inside(&pts, &bb, "red vector");
            assert!(r.errors().is_empty(), "{:?}", r.errors());
            assert!(r.events.lock().unwrap().iter().any(|e| matches!(e, DeviceEvent::Done { stopped: true, warnings } if warnings.is_empty())));
            assert!(r.dev.quit_and_join(Duration::from_secs(10)));
        }
    }
}
