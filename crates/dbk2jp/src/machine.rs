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
use crate::job::{Job, PathOpts, Speed, SEG_MIN};
use crate::profile::{self, power_byte, LaserProfile};
use crate::protocol::{cmd, set_power_raw};
use crate::unlock;
use crate::usb::Board;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Laser type code the prototype's `red_light` programs (fiber, 0x11).
const FIBER_CODE: u16 = 0x1100;

/// What `run_mark` streams: lit polylines (counts), each marked end to end.
#[derive(Clone, Copy)]
enum Work<'a> {
    Runs(&'a [Vec<(u16, u16)>]),
}

/// Longest vector the 16-bit duration field holds, in microseconds.
pub const MAX_VECTOR_US: u32 = 65_535;

/// Lit time queued so far and for the whole job, in seconds (jumps not counted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkProgress {
    pub sent_s: f64,
    pub total_s: f64,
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
    progress: Option<Box<dyn FnMut(MarkProgress) + Send>>,
}

/// Longest lit vector the 16-bit duration field can hold, in seconds.
const MAX_LEG_S: f64 = MAX_VECTOR_US as f64 * 1e-6;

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
        let mut m = Machine { job, cfg, profile, park, time_scale: 1.0, chunk_s: 1.0, dirty: false, warnings: Vec::new(), progress: None };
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

    /// Cheap liveness check for an idle machine: the board answers a status
    /// query. False when it is unplugged, powered off or not answering.
    pub fn ping(&mut self) -> bool {
        self.job.status().is_some()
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
        self.trace_red(&blobs, stop)
    }

    /// Trace closed loops given in raw galvo counts (no field size, offset,
    /// swap or mirror applied: calibration uses this to find them) with only
    /// the red beam on until `stop` is set. Each move is one unlit vector of
    /// `vector_us` (1..=65 535). Never arms; MO stays off.
    pub fn red_trace_counts(&mut self, loops: &[Vec<(u16, u16)>], vector_us: u32, stop: &AtomicBool) -> Result<(), String> {
        if !(1..=MAX_VECTOR_US).contains(&vector_us) {
            return Err(format!("red trace vector time must be 1..={MAX_VECTOR_US} us, got {vector_us}"));
        }
        let mut blobs: Vec<(Vec<u8>, f64)> = Vec::new();
        for l in loops.iter().filter(|l| !l.is_empty()) {
            let mut blob = Vec::with_capacity(l.len() * 12);
            for &p in l {
                blob.extend(cmd(0x0241, vector_us as u16, p.0, p.1, 0, 0));
            }
            blobs.push((blob, (vector_us as u64 * l.len() as u64) as f64 * 1e-6));
        }
        if blobs.is_empty() {
            return Err("red trace needs at least one point".into());
        }
        self.trace_red(&blobs, stop)
    }

    /// Red on, write `blobs` (with their vector time in seconds) round and
    /// round until `stop`, then let the queue drain and turn red off.
    fn trace_red(&mut self, blobs: &[(Vec<u8>, f64)], stop: &AtomicBool) -> Result<(), String> {
        if let Err(e) = self.red(true) {
            let _ = self.red(false);
            return Err(e);
        }
        let mut result = Ok(());
        'run: while !stop.load(Ordering::SeqCst) {
            for (blob, secs) in blobs {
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

    /// Report vector time queued after each chunk (None to stop reporting).
    /// The callback runs on the marking thread between chunks, with the laser
    /// armed: it must return quickly (e.g. forward to a channel), never block.
    pub fn set_progress(&mut self, cb: Option<Box<dyn FnMut(MarkProgress) + Send>>) {
        self.progress = cb;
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
        let runs: Vec<Vec<(f64, f64)>> = segs_mm.iter().map(|&(a, b)| vec![a, b]).collect();
        self.mark_runs(&runs, p, stop)
    }

    /// Fire the laser along one connected polyline: every leg is lit, with no
    /// jumps between legs and the run-end dwell only after the last point.
    /// Same refusals and the same sequence as `mark_segments`; needs at least
    /// two points.
    pub fn mark_path(&mut self, points_mm: &[(f64, f64)], p: &MarkParams, stop: &AtomicBool) -> Result<MarkReport, String> {
        self.mark_runs(&[points_mm.to_vec()], p, stop)
    }

    /// Several lit polylines in ONE armed job: jump between runs, each run lit
    /// end to end. Every run needs two or more finite points inside the field.
    pub fn mark_runs(&mut self, runs_mm: &[Vec<(f64, f64)>], p: &MarkParams, stop: &AtomicBool) -> Result<MarkReport, String> {
        let (runs, lens) = self.validate_runs(runs_mm, p)?;
        self.park = runs[0][0];
        self.start_mark(p, Work::Runs(&runs), &lens, stop)
    }

    /// Every refusal `mark_runs` would make, with no write of any kind: an
    /// empty job, bad parameters (speed, a frequency outside the profile,
    /// power), a run under two points, a non-finite or out-of-field point, or
    /// a leg too long for one vector. Check every pass of a job with this
    /// before firing the first one.
    pub fn check_runs(&self, runs_mm: &[Vec<(f64, f64)>], p: &MarkParams) -> Result<(), String> {
        self.validate_runs(runs_mm, p).map(|_| ())
    }

    /// The runs in counts plus every leg length (mm), or the first refusal.
    fn validate_runs(&self, runs_mm: &[Vec<(f64, f64)>], p: &MarkParams) -> Result<(Vec<Vec<(u16, u16)>>, Vec<f64>), String> {
        if runs_mm.is_empty() {
            return Err("no runs to mark".into());
        }
        self.check_params(p)?;
        let mut runs: Vec<Vec<(u16, u16)>> = Vec::with_capacity(runs_mm.len());
        let mut lens: Vec<f64> = Vec::new();
        for (r, run) in runs_mm.iter().enumerate() {
            if run.len() < 2 {
                return Err(format!("run {r} needs at least two points"));
            }
            let mut pts = Vec::with_capacity(run.len());
            for (i, &(x, y)) in run.iter().enumerate() {
                // NaN would slip past the field check and become (0, 0).
                if !(x.is_finite() && y.is_finite()) {
                    return Err(format!("run {r} point {i} has a non-finite coordinate"));
                }
                pts.push(self.job.mm(x, y, false).map_err(|e| format!("run {r} point {i}: {e}"))?);
            }
            lens.extend(run.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)));
            runs.push(pts);
        }
        self.check_legs(&lens, p.speed_mm_s)?;
        Ok((runs, lens))
    }

    /// Every leg is lit and its duration must fit the 16-bit field: refuse
    /// rather than silently run faster than the requested speed.
    fn check_legs(&self, lens_mm: &[f64], speed_mm_s: f64) -> Result<(), String> {
        for (i, len) in lens_mm.iter().enumerate() {
            if len / speed_mm_s > MAX_LEG_S {
                return Err(format!(
                    "segment {i} is {len:.2} mm at {speed_mm_s} mm/s = {:.0} ms, longer than the {:.1} ms one vector can hold: split the segment into shorter pieces or raise the speed",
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
        let Work::Runs(runs) = work;
        // Flat leg table: (run, index in run). A leg is a run start when idx == 0.
        let legs: Vec<(usize, usize)> = runs.iter().enumerate().flat_map(|(r, v)| (0..v.len() - 1).map(move |k| (r, k))).collect();
        let total_s: f64 = lens_mm.iter().map(|l| l / p.speed_mm_s).sum();
        // Every run opens with a jump (Param0 jump_speed + Param4 jump_delay)
        // and its last leg carries the run-end dwell (Param4 delay).
        let run_start = |k: usize| legs[k].1 == 0;
        let run_end = |k: usize| legs[k].1 + 2 == runs[legs[k].0].len();
        // Param4 dwells of leg k, which the Job's Param0 sum leaves out.
        let dwell_us = |k: usize| {
            (if run_start(k) { opts.jump_delay as u64 } else { 0 }) + (if run_end(k) { opts.delay as u64 } else { 0 })
        };
        // Modelled board time of leg k, so a chunk's model matches real time
        // and a stop is honoured within about chunk_s, also for fills of tiny runs.
        let leg_s = |k: usize| {
            (lens_mm[k] / p.speed_mm_s).max(SEG_MIN)
                + if run_start(k) { opts.jump_speed as f64 * 1e-6 } else { 0.0 }
                + dwell_us(k) as f64 * 1e-6
        };
        let mut sent_s = 0.0f64;
        let mut i = 0;
        let n = legs.len();
        while i < n {
            if stop.load(Ordering::SeqCst) {
                stopped = true;
                break;
            }
            let (mut j, mut acc) = (i, 0.0);
            while j < n && (j == i || acc < self.chunk_s) {
                acc += leg_s(j);
                j += 1;
            }
            // A chunk that would end inside a run may not also hold earlier runs
            // (their run-end dwell and this chunk's corner join differ): cut it
            // back to the last run boundary.
            let ends_mid_run = |j: usize| j < n && legs[j].1 != 0;
            if ends_mid_run(j) {
                if let Some(c) = (i + 1..j).rev().find(|&k| legs[k].1 == 0) {
                    j = c;
                }
            }
            let speed = Speed::MmPerSec(p.speed_mm_s);
            let mut pts: Vec<(u16, u16)> = Vec::new();
            let mut lit: Vec<bool> = Vec::new();
            for k in i..j {
                let (r, idx) = legs[k];
                if idx == 0 {
                    if k > i {
                        lit.push(false); // jump between runs
                    }
                    pts.push(runs[r][0]);
                } else if k == i {
                    pts.push(runs[r][idx]);
                }
                pts.push(runs[r][idx + 1]);
                lit.push(true);
            }
            let o = PathOpts { chained: legs[i].1 != 0, delay: if ends_mid_run(j) { opts.corner_delay } else { opts.delay }, ..opts };
            let e = self.job.path(&pts, Some(&lit), speed, o)?;
            sent_s += (i..j).map(|k| lens_mm[k] / p.speed_mm_s).sum::<f64>();
            if j == n {
                sent_s = total_s;
            }
            // A panicking callback must not unwind out of an armed job: drop it,
            // record a warning, and keep marking so shutdown runs normally.
            if let Some(cb) = self.progress.as_mut() {
                if catch_unwind(AssertUnwindSafe(|| cb(MarkProgress { sent_s, total_s }))).is_err() {
                    self.progress = None;
                    self.warnings.push("progress callback panicked and was removed; marking continued".into());
                }
            }
            vectors += e.commands;
            // Pace on Param0 plus the Param4 dwells, so the drain before
            // laser_off covers the jump delays and run-end dwells too.
            total_us += e.us + (i..j).map(dwell_us).sum::<u64>();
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
