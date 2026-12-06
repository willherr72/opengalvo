//! `Machine`: the only safe way to drive the laser.
//!
//! Every sequence here is a port of the proven Python prototype (`tbk.py`:
//! `red_light`, `trace_red`, `arm_pump`, `pump_header`, `mark`). The rules:
//!
//! * the board must report unlocked before anything is written on EP 0x02;
//! * the pump setpoint is latched to zero when the machine opens and again
//!   after every job, and `shutdown` attempts every step even when earlier
//!   ones fail;
//! * geometry outside the field is refused before the first write;
//! * once a job has armed anything, any error runs `shutdown` before returning.

use crate::config::MachineConfig;
use crate::job::{Job, PathOpts, Speed};
use crate::profile::{self, power_byte, LaserProfile};
use crate::protocol::{cmd, set_power_raw};
use crate::unlock;
use crate::usb::Board;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Laser type code the prototype's `red_light` programs (fiber, 0x11).
const FIBER_CODE: u16 = 0x1100;

/// What `run_mark` streams: disjoint segments, or one connected polyline.
#[derive(Clone, Copy)]
enum Work<'a> {
    Segments(&'a [((u16, u16), (u16, u16))]),
    Path(&'a [(u16, u16)]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkParams {
    pub power_pct: f64,
    pub speed_mm_s: f64,
    pub freq_khz: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkReport {
    pub vectors: usize,
    pub seconds: f64,
    pub stopped: bool,
}

pub struct Machine {
    job: Job,
    cfg: MachineConfig,
    profile: LaserProfile,
    /// Where the mirrors dwell during arm passes.
    park: (u16, u16),
    /// Multiplies this type's own sleeps (the job's pacing is not scaled).
    time_scale: f64,
    /// Longest stretch of vector time sent between checks of the stop flag.
    chunk_s: f64,
    /// Something that needs `shutdown` has been programmed.
    dirty: bool,
    /// Machine-level failures (shutdown steps) not yet reported to the caller.
    warnings: Vec<String>,
}

/// Longest lit vector the 16-bit duration field can hold, in seconds.
const MAX_LEG_S: f64 = 0.065535;

impl Machine {
    /// Unlock the board (error if it does not report state 2, with nothing
    /// written on EP 0x02), then disarm once.
    pub fn open(board: Board, cfg: MachineConfig) -> Result<Machine, String> {
        let profile = profile::by_id(&cfg.profile).ok_or_else(|| format!("unknown laser profile `{}`", cfg.profile))?;
        let mut job = Job::new(board, "fiber", Some(cfg.field()))?;
        unlock::unlock(&mut job.board, None, true);
        if unlock::encrypt_state(&mut job.board) != Some(2) {
            return Err("board did not unlock: power-cycle the laser and retry".into());
        }
        let park = job.mm(0.0, 0.0, true)?;
        let mut m = Machine { job, cfg, profile, park, time_scale: 1.0, chunk_s: 1.0, dirty: false, warnings: Vec::new() };
        m.job.laser_off();
        m.disarm()?;
        Ok(m)
    }

    /// Scale this type's inter-step sleeps and set the longest vector time per
    /// stop-flag check. Tests use it to stay fast; leave it alone otherwise.
    #[doc(hidden)]
    pub fn set_pacing(&mut self, time_scale: f64, chunk_s: f64) {
        self.time_scale = time_scale.max(0.0);
        self.chunk_s = chunk_s.max(1e-6);
    }

    /// Drain every warning: the job's (e.g. laser-off could not be written) and
    /// the machine's own (failed shutdown steps). Empty means nothing went wrong.
    pub fn take_warnings(&mut self) -> Vec<String> {
        let mut w = std::mem::take(&mut self.job.warnings);
        w.append(&mut self.warnings);
        w
    }

    pub fn config(&self) -> &MachineConfig {
        &self.cfg
    }

    pub fn profile(&self) -> &LaserProfile {
        &self.profile
    }

    /// Sleep `secs` (scaled), in short slices so `stop` is honoured.
    /// Returns true if `stop` ended the wait early.
    fn nap(&self, secs: f64, stop: Option<&AtomicBool>) -> bool {
        let end = Instant::now() + Duration::from_secs_f64((secs * self.time_scale).max(0.0));
        loop {
            if stop.map_or(false, |s| s.load(Ordering::SeqCst)) {
                return true;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(left.min(Duration::from_millis(20)));
        }
    }

    /// Prototype `_reset`: clear cache, reset, run.
    fn reset(&mut self) {
        for c in [0x0106u16, 0x0105, 0x0104] {
            self.job.board.ask(&cmd(c, 0, 0, 0, 0, 0), 1200, 3, 0.04);
        }
    }

    /// One arm pass at `byte`: reset, arm batch, let it run, silence.
    /// The silence step runs even when the write failed.
    fn arm_pass(&mut self, byte: u8) -> Result<(), String> {
        self.reset();
        let blob = self.profile.arm_batch(byte, self.park);
        let wrote = self.job.board.write_data(&blob).map(|_| ()).map_err(|e| e.to_string());
        self.nap(0.5, None);
        self.job.laser_off();
        self.nap(0.3, None);
        wrote
    }

    /// Latch a zero pump setpoint (no-op for profiles that need no arming).
    pub fn disarm(&mut self) -> Result<(), String> {
        let mut first_err = None;
        for b in self.profile.arm_sequence(0x00) {
            if let Err(e) = self.arm_pass(b) {
                first_err.get_or_insert(e);
            }
        }
        first_err.map_or(Ok(()), Err)
    }

    /// Guide beam on/off via the red port, plus a zero-power header (MO off)
    /// so the engine accepts the unlit jumps that move the dot.
    pub fn red(&mut self, on: bool) -> Result<(), String> {
        if on {
            self.dirty = true;
        }
        self.reset();
        self.job.out(self.cfg.red_port, on as u16);
        let mut blob = cmd(0x0211, FIBER_CODE, 0, 0, 0, 0).to_vec();
        blob.extend(set_power_raw(30.0, 0, 0, 0.0));
        blob.extend(cmd(0x0217, 0, 0, 0, 0, 0));
        blob.extend(cmd(0x0208, 0, 0, 0, 0, 0));
        self.job.board.write_data(&blob).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Trace closed loops (mm, clamped to the field) with only the red beam on
    /// until `stop` is set. The laser never fires.
    pub fn red_trace(&mut self, loops_mm: &[Vec<(f64, f64)>], speed_mm_s: f64, stop: &AtomicBool) -> Result<(), String> {
        if !(speed_mm_s > 0.0 && speed_mm_s.is_finite()) {
            return Err("red trace speed must be positive".into());
        }
        let mut loops: Vec<Vec<(u16, u16)>> = Vec::new();
        for l in loops_mm {
            let pts = l.iter().map(|&(x, y)| self.job.mm(x, y, true)).collect::<Result<Vec<_>, _>>()?;
            if !pts.is_empty() {
                loops.push(pts);
            }
        }
        let mut prev = *loops.last().and_then(|l| l.last()).ok_or("red trace needs at least one point")?;
        let mm_per_count = self.job.field.mm_per_count();
        let mut blobs: Vec<(Vec<u8>, f64)> = Vec::new();
        for l in &loops {
            let (mut blob, mut us_sum) = (Vec::new(), 0u64);
            for &p in l {
                let d_mm = (p.0 as f64 - prev.0 as f64).hypot(p.1 as f64 - prev.1 as f64) * mm_per_count;
                let us = ((d_mm / speed_mm_s * 1e6) as u64).max(200);
                blob.extend(cmd(0x0241, us.min(u16::MAX as u64) as u16, p.0, p.1, 0, 0));
                us_sum += us;
                prev = p;
            }
            blobs.push((blob, us_sum as f64 * 1e-6));
        }
        if let Err(e) = self.red(true) {
            let _ = self.red(false);
            return Err(e);
        }
        let mut result = Ok(());
        'run: while !stop.load(Ordering::SeqCst) {
            for (blob, secs) in &blobs {
                if let Err(e) = self.job.board.write_data(blob) {
                    result = Err(e.to_string());
                    break 'run;
                }
                if self.nap(secs * 0.9, Some(stop)) {
                    break 'run;
                }
            }
        }
        self.nap(0.3, None);
        let off = self.red(false);
        result.and(off)
    }

    /// Fire the laser along `segs_mm`. Arms the pump, marks, then disarms.
    /// Refuses (before any write) segments outside the field, a frequency
    /// outside the profile, a non-positive speed, or no segments at all.
    pub fn mark_segments(
        &mut self,
        segs_mm: &[((f64, f64), (f64, f64))],
        p: &MarkParams,
        stop: &AtomicBool,
    ) -> Result<MarkReport, String> {
        if segs_mm.is_empty() {
            return Err("no segments to mark".into());
        }
        self.check_params(p)?;
        let mut segs = Vec::with_capacity(segs_mm.len());
        for (i, (a, b)) in segs_mm.iter().enumerate() {
            // NaN would slip past the field check and become (0, 0).
            if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
                return Err(format!("segment {i} has a non-finite coordinate"));
            }
            let ca = self.job.mm(a.0, a.1, false).map_err(|e| format!("segment {i} start: {e}"))?;
            let cb = self.job.mm(b.0, b.1, false).map_err(|e| format!("segment {i} end: {e}"))?;
            segs.push((ca, cb));
        }
        let lens: Vec<f64> = segs_mm.iter().map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1)).collect();
        self.check_legs(&lens, p.speed_mm_s)?;
        self.park = segs[0].0;
        self.start_mark(p, Work::Segments(&segs), &lens, stop)
    }

    /// Fire the laser along one connected polyline: every leg is lit, with no
    /// jumps between legs and the run-end dwell only after the last point.
    /// Same refusals and the same sequence as `mark_segments`; needs at least
    /// two points.
    pub fn mark_path(&mut self, points_mm: &[(f64, f64)], p: &MarkParams, stop: &AtomicBool) -> Result<MarkReport, String> {
        if points_mm.len() < 2 {
            return Err("a path needs at least two points".into());
        }
        self.check_params(p)?;
        let mut pts = Vec::with_capacity(points_mm.len());
        for (i, &(x, y)) in points_mm.iter().enumerate() {
            if !(x.is_finite() && y.is_finite()) {
                return Err(format!("point {i} has a non-finite coordinate"));
            }
            pts.push(self.job.mm(x, y, false).map_err(|e| format!("point {i}: {e}"))?);
        }
        let lens: Vec<f64> = points_mm.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).collect();
        self.check_legs(&lens, p.speed_mm_s)?;
        self.park = pts[0];
        self.start_mark(p, Work::Path(&pts), &lens, stop)
    }

    /// Every leg is lit and its duration must fit the 16-bit field: refuse
    /// rather than silently run faster than the requested speed.
    fn check_legs(&self, lens_mm: &[f64], speed_mm_s: f64) -> Result<(), String> {
        for (i, len) in lens_mm.iter().enumerate() {
            if len / speed_mm_s > MAX_LEG_S {
                return Err(format!(
                    "segment {i} is {len:.2} mm at {speed_mm_s} mm/s = {:.0} ms, longer than the {:.1} ms one vector can hold:                      split the segment into shorter pieces or raise the speed",
                    len / speed_mm_s * 1e3,
                    MAX_LEG_S * 1e3
                ));
            }
        }
        Ok(())
    }

    fn check_params(&self, p: &MarkParams) -> Result<(), String> {
        if !(p.speed_mm_s > 0.0 && p.speed_mm_s.is_finite()) {
            return Err(format!("speed must be positive, got {} mm/s", p.speed_mm_s));
        }
        let (lo, hi) = self.profile.freq_khz;
        if !(p.freq_khz >= lo && p.freq_khz <= hi) {
            return Err(format!("frequency {} kHz is outside {}..={} kHz for {}", p.freq_khz, lo, hi, self.profile.name));
        }
        if !p.power_pct.is_finite() {
            return Err("power must be a number".into());
        }
        Ok(())
    }

    /// Everything is validated: from here a failure runs `shutdown`.
    fn start_mark(&mut self, p: &MarkParams, work: Work, lens_mm: &[f64], stop: &AtomicBool) -> Result<MarkReport, String> {
        let byte = power_byte(p.power_pct, &self.profile);
        self.dirty = true;
        match self.run_mark(work, lens_mm, p, byte, stop) {
            Ok(r) => Ok(r),
            Err(e) => {
                self.shutdown();
                Err(e)
            }
        }
    }

    fn run_mark(&mut self, work: Work, lens_mm: &[f64], p: &MarkParams, byte: u8, stop: &AtomicBool) -> Result<MarkReport, String> {
        let t0 = Instant::now();
        for b in self.profile.arm_sequence(byte) {
            if stop.load(Ordering::SeqCst) {
                return self.stopped_before_marking(t0);
            }
            self.arm_pass(b)?;
        }
        if stop.load(Ordering::SeqCst) {
            return self.stopped_before_marking(t0);
        }
        self.reset();
        let header = self.profile.mark_header(byte, p.freq_khz, self.park);
        self.job.board.write_data(&header).map_err(|e| e.to_string())?;

        let opts = PathOpts { delay: 100, jump_speed: 600, jump_delay: 300, ..Default::default() };
        // Pacing clock starts once the header is on the wire, like the Python `mark`.
        let t_stream = Instant::now();
        let (mut vectors, mut total_us, mut stopped) = (0usize, 0u64, false);
        let mut i = 0;
        let n = lens_mm.len();
        while i < n {
            if stop.load(Ordering::SeqCst) {
                stopped = true;
                break;
            }
            let (mut j, mut acc) = (i, 0.0);
            while j < n && (j == i || acc < self.chunk_s) {
                acc += lens_mm[j] / p.speed_mm_s;
                j += 1;
            }
            let speed = Speed::MmPerSec(p.speed_mm_s);
            let e = match work {
                Work::Segments(segs) => self.job.segments(&segs[i..j], speed, opts)?,
                // Chunks of one polyline: no jump at the join, and the run-end
                // dwell only on the final chunk.
                Work::Path(pts) => {
                    let o = PathOpts { chained: i > 0, delay: if j == n { opts.delay } else { opts.corner_delay }, ..opts };
                    self.job.path(&pts[i..=j], None, speed, o)?
                }
            };
            vectors += e.commands;
            total_us += e.us;
            i = j;
            // Job paces at ~92 % of each chunk, so the backlog would grow without
            // bound: hold the queue to about one chunk of vector time.
            let wait = total_us as f64 * 1e-6 - self.chunk_s - t_stream.elapsed().as_secs_f64();
            if wait > 0.0 && self.nap(wait, Some(stop)) {
                stopped = true;
                break;
            }
        }
        // Let the queue empty before silencing, so laser_off never lands behind
        // live vectors. A stop only bounds the wait to the capped backlog.
        let backlog = (total_us as f64 * 1e-6 - t_stream.elapsed().as_secs_f64()).max(0.0);
        if stopped {
            self.nap(backlog.min(self.chunk_s), None);
        } else if self.nap(backlog + 0.3, Some(stop)) {
            stopped = true;
            let backlog = (total_us as f64 * 1e-6 - t_stream.elapsed().as_secs_f64()).max(0.0);
            self.nap(backlog.min(self.chunk_s), None);
        }
        let seconds = t0.elapsed().as_secs_f64();
        self.job.laser_off();
        self.disarm()?;
        self.dirty = false;
        Ok(MarkReport { vectors, seconds, stopped })
    }

    /// A stop arrived while arming: never write the mark header (it enables the
    /// pump); silence and disarm straight away.
    fn stopped_before_marking(&mut self, t0: Instant) -> Result<MarkReport, String> {
        self.job.laser_off();
        self.disarm()?;
        self.dirty = false;
        Ok(MarkReport { vectors: 0, seconds: t0.elapsed().as_secs_f64(), stopped: true })
    }

    /// Silence everything: laser_off, red off, disarm. Every step is attempted
    /// whatever the earlier ones did, and nothing here can panic out.
    pub fn shutdown(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| self.job.laser_off()));
        let mut fails: Vec<String> = Vec::new();
        match catch_unwind(AssertUnwindSafe(|| self.red(false))) {
            Ok(Err(e)) => fails.push(format!("red beam off failed: {e}")),
            Err(_) => fails.push("red beam off panicked".into()),
            Ok(Ok(())) => {}
        }
        match catch_unwind(AssertUnwindSafe(|| self.disarm())) {
            Ok(Err(e)) => fails.push(format!("pump disarm failed: {e}. Power-cycle the laser.")),
            Err(_) => fails.push("pump disarm panicked. Power-cycle the laser.".into()),
            Ok(Ok(())) => {}
        }
        self.warnings.extend(fails);
        self.dirty = false;
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if self.dirty {
            self.shutdown();
        }
    }
}
