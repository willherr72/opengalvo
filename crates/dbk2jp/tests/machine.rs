//! Machine safety sequences against fake boards. Nothing here touches hardware.
mod common;
use common::*;
use dbk2jp::profile::{power_byte, tbk_dpss};
use dbk2jp::usb::{Board, BoardError, Result, Transport, Xfer};
use dbk2jp::{Job, Machine, MachineConfig, MarkParams};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn unlocked() -> (Board, Arc<Mutex<Vec<Wire>>>) {
    scripted_board(|c| status_reply(c, 2))
}

fn fast(m: &mut Machine) {
    m.set_pacing(0.0, 1.0);
}

fn ep2(log: &Arc<Mutex<Vec<Wire>>>) -> Vec<Vec<u8>> {
    log.lock().unwrap().iter().filter(|w| w.ep == 0x02).map(|w| w.bytes.clone()).collect()
}

fn is_mo_on(b: &[u8]) -> bool {
    b.len() >= 12 && b[0] == 0x02 && b[1] == 0x11 && b[4] == 0x01 && b[5] == 0x00
}

fn park0() -> (u16, u16) {
    MachineConfig::default().field().to_counts(0.0, 0.0, true).unwrap()
}

fn params(power: f64) -> MarkParams {
    MarkParams { power_pct: power, speed_mm_s: 500.0, freq_khz: 30.0 }
}

/// Three short segments starting at the field centre (so every arm parks at the same point).
fn segs() -> Vec<((f64, f64), (f64, f64))> {
    vec![((0.0, 0.0), (5.0, 0.0)), ((5.0, 1.0), (0.0, 1.0)), ((0.0, 2.0), (5.0, 2.0))]
}

fn label(b: &[u8], a0: &[u8], a66: &[u8], hdr: &[u8], off: &[u8]) -> &'static str {
    if b == a0 {
        "A0"
    } else if b == a66 {
        "A66"
    } else if b == hdr {
        "H"
    } else if b == off {
        "L"
    } else {
        "V"
    }
}

fn labels(log: &Arc<Mutex<Vec<Wire>>>, skip: usize) -> Vec<&'static str> {
    let p = tbk_dpss();
    let park = park0();
    let a0 = p.arm_batch(0x00, park);
    let a66 = p.arm_batch(0x66, park);
    let hdr = p.mark_header(0x66, 30.0, park);
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let mut out: Vec<&'static str> = Vec::new();
    for b in ep2(log).iter().skip(skip) {
        let l = label(b, &a0, &a66, &hdr, &off);
        if !(l == "V" && out.last() == Some(&"V")) {
            out.push(l);
        }
    }
    out
}

fn unhex_batch(h: &str) -> Vec<u8> {
    (0..h.len() / 2).map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

#[test]
fn open_refuses_a_locked_board() {
    let (b, log) = scripted_board(|c| status_reply(c, 0));
    assert!(Machine::open(b, MachineConfig::default()).is_err());
    assert!(ep2(&log).is_empty(), "nothing may go on EP 0x02 for a locked board");
}

#[test]
fn open_refuses_an_unknown_profile() {
    let (b, log) = unlocked();
    let cfg = MachineConfig { profile: "nope".into(), ..MachineConfig::default() };
    assert!(Machine::open(b, cfg).is_err());
    assert!(ep2(&log).is_empty());
}

#[test]
fn open_disarms_first() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let all = ep2(&log);
    assert_eq!(all[0], unhex_batch(&golden_ep2("laser_off")[0]), "open silences first");
    assert_eq!(all[1], tbk_dpss().arm_batch(0x00, park0()), "then the first arm batch is arm(0x00)");
}

#[test]
fn mark_arms_marks_then_disarms() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let skip = 0;
    let r = m.mark_segments(&segs(), &params(40.0), &AtomicBool::new(false)).unwrap();
    assert!(!r.stopped && r.vectors > 0);
    assert_eq!(power_byte(40.0, &tbk_dpss()), 102);
    assert_eq!(
        labels(&log, skip),
        ["L", "A0", "L", "A0", "L", "A66", "L", "H", "V", "L", "A0", "L"]
    );
}

#[test]
fn zero_power_never_latches_above_zero() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    m.mark_segments(&segs(), &params(0.0), &AtomicBool::new(false)).unwrap();
    let a0 = tbk_dpss().arm_batch(0x00, park0());
    let arms: Vec<_> = ep2(&log).into_iter().filter(|b| is_mo_on(b) && &b[2..4] == [0x11, 0x00]).collect();
    assert!(arms.len() >= 3);
    assert!(arms.iter().all(|b| *b == a0), "every arm pass must carry power byte 0");
}

#[test]
fn outside_field_is_refused_before_any_write() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let before = log.lock().unwrap().len();
    let bad = vec![((0.0, 0.0), (150.0, 0.0))];
    assert!(m.mark_segments(&bad, &params(40.0), &AtomicBool::new(false)).is_err());
    assert_eq!(log.lock().unwrap().len(), before, "no write of any kind");
}

#[test]
fn bad_parameters_are_refused_before_any_write() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let before = log.lock().unwrap().len();
    let stop = AtomicBool::new(false);
    let mut p = params(40.0);
    p.freq_khz = 31.0;
    assert!(m.mark_segments(&segs(), &p, &stop).is_err(), "frequency outside the profile");
    p = params(40.0);
    p.speed_mm_s = 0.0;
    assert!(m.mark_segments(&segs(), &p, &stop).is_err(), "zero speed");
    p.speed_mm_s = -5.0;
    assert!(m.mark_segments(&segs(), &p, &stop).is_err(), "negative speed");
    assert!(m.mark_segments(&[], &params(40.0), &stop).is_err(), "no segments");
    for bad in [((f64::NAN, 0.0), (1.0, 0.0)), ((0.0, 0.0), (1.0, f64::NAN)), ((0.0, f64::INFINITY), (1.0, 0.0))] {
        assert!(m.mark_segments(&[bad], &params(40.0), &stop).is_err(), "non-finite coordinate");
    }
    assert_eq!(log.lock().unwrap().len(), before);
}

/// Fake board that records every attempted write (also failed ones), can fail
/// EP 0x02 writes after `fail_after` successes and can raise a stop flag after
/// the n-th EP 0x02 write.
struct Probe {
    attempts: Arc<Mutex<Vec<(u8, Vec<u8>, bool)>>>,
    last_cmd: Vec<u8>,
    ep2_seen: usize,
    fail_after: Option<usize>,
    stop_after: Option<(usize, Arc<AtomicBool>)>,
    times: Option<Arc<Mutex<Vec<(std::time::Instant, Vec<u8>)>>>>,
}

impl Transport for Probe {
    fn path(&self) -> String {
        "probe".into()
    }
    fn xfer(&mut self, ep: u8, payload: &[u8], read_len: usize, _t: u32) -> Result<Xfer> {
        if read_len > 0 {
            let data = status_reply(&self.last_cmd, 2);
            let moved = data.len();
            return Ok(Xfer { nt: 0, usbd: 0, data, moved });
        }
        let mut ok = true;
        if ep == 0x02 {
            if self.fail_after.map_or(false, |n| self.ep2_seen >= n) {
                ok = false;
            }
            self.ep2_seen += 1;
            if let Some(t) = &self.times {
                t.lock().unwrap().push((std::time::Instant::now(), payload.to_vec()));
            }
            if let Some((n, flag)) = &self.stop_after {
                if self.ep2_seen == *n {
                    flag.store(true, Ordering::SeqCst);
                }
            }
        } else {
            self.last_cmd = payload.to_vec();
        }
        self.attempts.lock().unwrap().push((ep, payload.to_vec(), ok));
        if ok {
            Ok(Xfer { nt: 0, usbd: 0, data: Vec::new(), moved: payload.len() })
        } else {
            Err(BoardError::Transfer("probe write failure".into()))
        }
    }
    fn abort_pipe(&mut self, _ep: u8) -> bool {
        true
    }
    fn reset_pipe(&mut self, _ep: u8) -> bool {
        true
    }
    fn close(&mut self) {}
}

type Attempts = Arc<Mutex<Vec<(u8, Vec<u8>, bool)>>>;

fn probe(fail_after: Option<usize>, stop_after: Option<(usize, Arc<AtomicBool>)>) -> (Board, Attempts) {
    let attempts: Attempts = Arc::new(Mutex::new(Vec::new()));
    let t = Probe { attempts: attempts.clone(), last_cmd: vec![], ep2_seen: 0, fail_after, stop_after, times: None };
    (Board::with_transport(Box::new(t)), attempts)
}

#[test]
fn write_failure_still_shuts_down() {
    // open = 3 EP2 writes (laser_off, arm 0x00, laser_off), arm 0x00 = 2, arm 0x66 = 2, header = 1: writes 1..=8 succeed,
    // the 9th (first vector chunk) fails and so does everything after it.
    let (b, att) = probe(Some(8), None);
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let r = m.mark_segments(&segs(), &params(40.0), &AtomicBool::new(false));
    assert!(r.is_err());
    m.shutdown();
    let a = att.lock().unwrap();
    let ep2s: Vec<_> = a.iter().filter(|(ep, _, _)| *ep == 0x02).collect();
    let first_fail = ep2s.iter().position(|(_, _, ok)| !*ok).expect("a write must have failed");
    assert_eq!(first_fail, 8);
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let a0 = tbk_dpss().arm_batch(0x00, park0());
    let after: Vec<&Vec<u8>> = ep2s[first_fail + 1..].iter().map(|(_, b, _)| b).collect();
    assert!(after.iter().any(|b| **b == off), "laser_off must be attempted after the failure");
    assert!(after.iter().any(|b| **b == a0), "arm(0x00) must be attempted after the failure");
}

#[test]
fn shutdown_attempts_every_step_when_everything_fails() {
    let (b, att) = probe(Some(3), None); // open's silence+disarm succeed, then every EP2 write fails
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let n0 = att.lock().unwrap().len();
    m.shutdown();
    let a = att.lock().unwrap();
    let new: Vec<_> = a[n0..].iter().collect();
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let a0 = tbk_dpss().arm_batch(0x00, park0());
    assert!(new.iter().any(|(ep, b, ok)| *ep == 0x02 && *b == off && !*ok));
    assert!(new.iter().any(|(ep, b, ok)| *ep == 0x02 && *b == a0 && !*ok), "disarm attempted");
    assert!(new.iter().any(|(ep, b, _)| *ep == 0x06 && b[0] == 0x01 && b[1] == 0x11), "red off attempted");
}

#[test]
fn red_trace_never_enables_mo() {
    let stop = Arc::new(AtomicBool::new(false));
    let (b, att) = probe(None, Some((7, stop.clone())));
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let n0 = att.lock().unwrap().len();
    let sq = vec![(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0), (-10.0, -10.0)];
    m.red_trace(&[sq], 1500.0, &stop).unwrap();
    let a = att.lock().unwrap();
    let new = &a[n0..];
    let mut outs = Vec::new();
    for (ep, bytes, _) in new {
        if *ep == 0x06 && bytes[0] == 0x01 && bytes[1] == 0x11 {
            outs.push(bytes[4..6].to_vec());
        }
        if *ep == 0x02 {
            for f in bytes.chunks(12) {
                let id = u16::from_be_bytes([f[0], f[1]]);
                assert_ne!(id, 0x0243, "no lit vector during a red trace");
                if id == 0x0211 {
                    assert_eq!(&f[4..6], [0, 0], "MO must stay off");
                }
            }
        }
    }
    assert_eq!(outs.first().unwrap(), &vec![0, 1], "OUT0 on first");
    assert_eq!(outs.last().unwrap(), &vec![0, 0], "OUT0 off last");
    assert!(new.iter().filter(|(ep, b, _)| *ep == 0x02 && b[1] == 0x41).count() >= 2, "traced at least twice");
}

#[test]
fn stop_flag_ends_mark_early_and_disarms() {
    // writes: open 3, arm 0x00 2, arm 0x66 2, header 1, first chunk = 9th.
    let stop = Arc::new(AtomicBool::new(false));
    let (b, att) = probe(None, Some((9, stop.clone())));
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    m.set_pacing(0.0, 0.001); // one segment per chunk
    let r = m.mark_segments(&segs(), &params(40.0), &stop).unwrap();
    assert!(r.stopped);
    let a = att.lock().unwrap();
    let ep2s: Vec<&Vec<u8>> = a.iter().filter(|(ep, _, _)| *ep == 0x02).map(|(_, b, _)| b).collect();
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let a0 = tbk_dpss().arm_batch(0x00, park0());
    // 9 writes up to and including the first chunk, then laser_off, arm(0x00), laser_off.
    assert_eq!(ep2s.len(), 9 + 3);
    assert_eq!(*ep2s[9], off);
    assert_eq!(*ep2s[10], a0);
    assert_eq!(*ep2s[11], off);
    assert_eq!(r.vectors, 2, "only the first segment was streamed (jump + line)");
}

#[test]
fn red_and_laser_off_match_python() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let n0 = log.lock().unwrap().len();
    m.red(true).unwrap();
    m.red(false).unwrap();
    let got: Vec<String> = log.lock().unwrap()[n0..]
        .iter()
        .map(|w| format!("{} {}", if w.ep == 0x02 { "ep2" } else { "ep6" }, hex(&w.bytes)))
        .collect();
    let golden = |n: &str| -> Vec<String> {
        let p = format!("{}/tests/golden/{}.golden", env!("CARGO_MANIFEST_DIR"), n);
        std::fs::read_to_string(p).unwrap().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    };
    let mut want = golden("red_on");
    want.extend(golden("red_off"));
    assert_eq!(got, want);

    // laser_off through the same Job type the Machine drives.
    let (b2, log2) = unlocked();
    let mut job = Job::new(b2, "fiber", Some(field_208_swap())).unwrap();
    job.laser_off();
    let got: Vec<String> = log2
        .lock()
        .unwrap()
        .iter()
        .map(|w| format!("{} {}", if w.ep == 0x02 { "ep2" } else { "ep6" }, hex(&w.bytes)))
        .collect();
    assert_eq!(got, golden("laser_off"));
}

#[test]
fn prototype_json_round_trips() {
    let c = MachineConfig::from_prototype_json(include_str!("../../../prototype/tbk/machine.json")).unwrap();
    assert_eq!((c.field_mm, c.swap_xy, c.negate_x, c.negate_y), (208.0, true, false, false));
    assert_eq!(c.offset_mm, (0.0, 0.0));
    let s = serde_json::to_string(&c).unwrap();
    assert_eq!(serde_json::from_str::<MachineConfig>(&s).unwrap(), c);
    assert!(MachineConfig::from_prototype_json("[1]").is_err());
    assert!(MachineConfig::from_prototype_json("{\"field_mm\":\"x\"}").is_err());
}

#[test]
fn stream_is_paced_and_drained_before_silence() {
    // Real time on purpose (~4 s): checks that no chunk runs more than chunk_s ahead
    // of the board and that laser_off waits for the whole job plus the 0.3 s tail.
    type Times = Arc<Mutex<Vec<(std::time::Instant, Vec<u8>)>>>;
    let times: Times = Arc::new(Mutex::new(Vec::new()));
    let attempts: Attempts = Arc::new(Mutex::new(Vec::new()));
    let t = Probe {
        attempts,
        last_cmd: vec![],
        ep2_seen: 0,
        fail_after: None,
        stop_after: None,
        times: Some(times.clone()),
    };
    let mut m = Machine::open(Board::with_transport(Box::new(t)), MachineConfig::default()).unwrap();
    let chunk_s = 0.05;
    m.set_pacing(1.0, chunk_s);
    // 32 collinear 5 mm segments at 100 mm/s: 50 ms each (Job caps one vector at 65 ms), 1.6 s of vectors, one chunk per segment.
    let segs: Vec<_> = (0..32).map(|i| ((-80.0 + 5.0 * i as f64, 0.0), (-75.0 + 5.0 * i as f64, 0.0))).collect();
    let p = MarkParams { power_pct: 40.0, speed_mm_s: 100.0, freq_khz: 30.0 };
    let start = MachineConfig::default().field().to_counts(-80.0, 0.0, false).unwrap();
    let hdr = tbk_dpss().mark_header(0x66, 30.0, start);
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let r = m.mark_segments(&segs, &p, &AtomicBool::new(false)).unwrap();
    assert!(!r.stopped);
    let w = times.lock().unwrap();
    let h = w.iter().position(|(_, b)| *b == hdr).expect("header written");
    let t_hdr = w[h].0;
    let o = h + w[h..].iter().position(|(_, b)| *b == off).expect("laser_off after the job");
    let chunks = &w[h + 1..o];
    assert_eq!(chunks.len(), 32);
    for (i, (t, _)) in chunks.iter().enumerate() {
        let need = i as f64 * 0.05 - chunk_s - 0.01;
        let got = t.duration_since(t_hdr).as_secs_f64();
        assert!(got >= need, "chunk {i} written at {got:.3}s, needs >= {need:.3}s");
    }
    let gap = w[o].0.duration_since(t_hdr).as_secs_f64();
    assert!(gap >= 1.6 + 0.3, "laser_off {gap:.3}s after the header; the job takes 1.6 s plus the 0.3 s tail");
}

#[test]
fn mark_path_is_one_unbroken_lit_run() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    // Tiny chunks: the polyline is streamed in many writes.
    m.set_pacing(0.0, 0.01);
    let pts: Vec<(f64, f64)> = (0..30).map(|i| if i % 2 == 0 { (0.0, 0.0) } else { (5.0, 0.0) }).collect();
    let r = m.mark_path(&pts, &params(40.0), &AtomicBool::new(false)).unwrap();
    assert!(!r.stopped);
    let hdr = tbk_dpss().mark_header(0x66, 30.0, park0());
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let w = ep2(&log);
    let h = w.iter().position(|b| *b == hdr).expect("header written");
    let o = h + w[h..].iter().position(|b| *b == off).expect("laser_off");
    assert!(o - h > 3, "the polyline should span several writes, got {}", o - h - 1);
    let cmds: Vec<&[u8]> = w[h + 1..o].iter().flat_map(|b| b.chunks(12)).collect();
    let id = |c: &[u8]| ((c[0] as u16) << 8) | c[1] as u16;
    let lit: Vec<usize> = (0..cmds.len()).filter(|&i| id(cmds[i]) == 0x0243).collect();
    assert_eq!(lit.len(), 29, "one lit vector per leg");
    let (first, last) = (lit[0], *lit.last().unwrap());
    assert!(
        !cmds[first..=last].iter().any(|c| id(c) == 0x0241),
        "no jump may sit between the first and last lit vector"
    );
    let p4 = |c: &[u8]| ((c[10] as u16) << 8) | c[11] as u16;
    assert_eq!(p4(cmds[last]), 100, "the last vector carries the run-end delay");
    assert!(lit[..lit.len() - 1].iter().all(|&i| p4(cmds[i]) == 0), "no earlier vector carries a delay");
}

#[test]
fn mark_path_refuses_bad_input_before_any_write() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    let n = log.lock().unwrap().len();
    let stop = AtomicBool::new(false);
    assert!(m.mark_path(&[(0.0, 0.0)], &params(40.0), &stop).is_err());
    assert!(m.mark_path(&[(0.0, 0.0), (f64::NAN, 0.0)], &params(40.0), &stop).is_err());
    assert!(m.mark_path(&[(0.0, 0.0), (500.0, 0.0)], &params(40.0), &stop).is_err());
    assert_eq!(log.lock().unwrap().len(), n);
}

#[test]
fn shutdown_failures_are_reported_as_warnings() {
    let (b, _att) = probe(Some(3), None); // open succeeds, then every EP2 write fails
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    assert!(m.take_warnings().is_empty(), "a clean open has no warnings");
    m.shutdown();
    let w = m.take_warnings();
    assert!(w.iter().any(|l| l.contains("silence the laser")), "{w:?}");
    assert!(w.iter().any(|l| l.contains("disarm")), "{w:?}");
    assert!(m.take_warnings().is_empty(), "take_warnings drains");
}

#[test]
fn clean_shutdown_has_no_warnings() {
    let (b, _log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    m.shutdown();
    assert!(m.take_warnings().is_empty());
}

#[test]
fn leg_too_long_for_one_vector_is_refused_before_any_write() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let before = log.lock().unwrap().len();
    let stop = AtomicBool::new(false);
    let mut p = params(40.0);
    p.speed_mm_s = 100.0;
    let e = m.mark_segments(&[((0.0, 0.0), (20.0, 0.0))], &p, &stop).unwrap_err();
    assert!(e.contains("split"), "{e}");
    assert!(m.mark_path(&[(0.0, 0.0), (20.0, 0.0)], &p, &stop).is_err());
    assert_eq!(log.lock().unwrap().len(), before, "no write of any kind");
    // 10 mm at 200 mm/s = 50 ms fits.
    p.speed_mm_s = 200.0;
    m.mark_path(&[(0.0, 0.0), (10.0, 0.0)], &p, &stop).unwrap();
}

#[test]
fn stop_during_arming_never_writes_the_mark_header() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let n0 = ep2(&log).len();
    let r = m.mark_segments(&segs(), &params(40.0), &AtomicBool::new(true)).unwrap();
    assert!(r.stopped && r.vectors == 0);
    let new: Vec<Vec<u8>> = ep2(&log).into_iter().skip(n0).collect();
    assert!(
        !new.iter().any(|b| b.len() >= 4 && b[0..4] == [0x02, 0x11, 0x33, 0x00]),
        "the pump-enable header must never be written"
    );
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let a0 = tbk_dpss().arm_batch(0x00, park0());
    assert_eq!(new.first(), Some(&off));
    assert!(new.contains(&a0), "disarmed");
    assert_eq!(new.last(), Some(&off), "ends silenced");
}

fn run_cmds(w: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let hdr = tbk_dpss().mark_header(0x66, 30.0, park0());
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let h = w.iter().position(|b| *b == hdr).expect("header written");
    let o = h + w[h..].iter().position(|b| *b == off).expect("laser_off");
    w[h + 1..o].iter().flat_map(|b| b.chunks(12).map(|c| c.to_vec()).collect::<Vec<_>>()).collect()
}

fn three_runs() -> Vec<Vec<(f64, f64)>> {
    (0..3)
        .map(|r| {
            let y = r as f64 * 2.0;
            vec![(0.0, y), (2.0, y), (2.0, y + 1.0), (0.0, y + 1.0)]
        })
        .collect()
}

fn check_runs_layout(chunk_s: f64) {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    m.set_pacing(0.0, chunk_s);
    let r = m.mark_runs(&three_runs(), &params(40.0), &AtomicBool::new(false)).unwrap();
    assert!(!r.stopped);
    let cmds = run_cmds(&ep2(&log));
    let id = |c: &[u8]| ((c[0] as u16) << 8) | c[1] as u16;
    let p4 = |c: &[u8]| ((c[10] as u16) << 8) | c[11] as u16;
    let lit: Vec<usize> = (0..cmds.len()).filter(|&i| id(&cmds[i]) == 0x0243).collect();
    assert_eq!(lit.len(), 9, "chunk_s {chunk_s}");
    let between = cmds[lit[0]..=*lit.last().unwrap()].iter().filter(|c| id(c) == 0x0241).count();
    assert_eq!(between, 2, "chunk_s {chunk_s}");
    let delayed: Vec<usize> = lit.iter().copied().filter(|&i| p4(&cmds[i]) == 100).collect();
    assert_eq!(delayed, vec![lit[2], lit[5], lit[8]], "chunk_s {chunk_s}");
    assert!(lit.iter().all(|&i| p4(&cmds[i]) == 0 || p4(&cmds[i]) == 100));
}

#[test]
fn mark_runs_jumps_only_between_runs() {
    check_runs_layout(0.004); // chunks never span two runs
    // Each run models as 11 ms (0.9 ms jump + 10 ms lit + 0.1 ms dwell); run 1 opens with 4.9 ms.
    check_runs_layout(0.013); // first chunk covers legs 0-3, ends mid-run 1, is cut back to leg 3
    check_runs_layout(1.0); // everything in one chunk
}

#[test]
fn panicking_progress_callback_cannot_skip_shutdown() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    m.set_pacing(0.0, 0.004);
    m.set_progress(Some(Box::new(|_| panic!("boom"))));
    let r = m.mark_runs(&three_runs(), &params(40.0), &AtomicBool::new(false));
    assert!(r.is_ok());
    let p = tbk_dpss();
    let a0 = p.arm_batch(0x00, park0());
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    let w = ep2(&log);
    let hdr = p.mark_header(0x66, 30.0, park0());
    let h = w.iter().position(|b| *b == hdr).expect("header");
    let last_a0 = w.iter().rposition(|b| *b == a0).expect("disarm");
    assert!(last_a0 > h, "disarm after marking");
    assert_eq!(w.last(), Some(&off), "ends with laser_off");
    let warns = m.take_warnings();
    assert!(warns.iter().any(|x| x.contains("callback")), "{warns:?}");
}

#[test]
fn mark_runs_refuses_bad_runs_before_any_write() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    let n = log.lock().unwrap().len();
    let stop = AtomicBool::new(false);
    let ok = vec![(0.0, 0.0), (1.0, 0.0)];
    assert!(m.mark_runs(&[ok.clone(), vec![(0.0, 0.0)]], &params(40.0), &stop).is_err());
    assert!(m.mark_runs(&[ok.clone(), vec![(0.0, 0.0), (f64::NAN, 0.0)]], &params(40.0), &stop).is_err());
    assert!(m.mark_runs(&[ok, vec![(0.0, 0.0), (150.0, 0.0)]], &params(40.0), &stop).is_err());
    assert!(m.mark_runs(&[], &params(40.0), &stop).is_err());
    assert_eq!(log.lock().unwrap().len(), n);
}

#[test]
fn progress_reaches_total() {
    let (b, _log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    m.set_pacing(0.0, 0.004);
    let ev = Arc::new(Mutex::new(Vec::new()));
    let e2 = ev.clone();
    m.set_progress(Some(Box::new(move |p| e2.lock().unwrap().push(p))));
    m.mark_runs(&three_runs(), &params(40.0), &AtomicBool::new(false)).unwrap();
    let ev = ev.lock().unwrap();
    assert!(ev.len() > 1);
    assert!(ev.windows(2).all(|w| w[1].sent_s >= w[0].sent_s));
    let last = ev.last().unwrap();
    assert!((last.sent_s - last.total_s).abs() < 1e-6);
    assert!((last.total_s - 15.0 / 500.0).abs() < 1e-9);
}

#[test]
fn segments_and_path_still_match() {
    let (b, log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let r = m.mark_segments(&segs(), &params(40.0), &AtomicBool::new(false)).unwrap();
    assert!(!r.stopped);
    let cmds = run_cmds(&ep2(&log));
    let id = |c: &Vec<u8>| ((c[0] as u16) << 8) | c[1] as u16;
    assert_eq!(cmds.iter().filter(|c| id(c) == 0x0243).count(), 3);
}

#[test]
fn check_runs_refuses_like_mark_runs_and_never_writes() {
    let (b, log) = unlocked();
    let m = Machine::open(b, MachineConfig::default()).unwrap();
    let n = log.lock().unwrap().len();
    let ok = vec![(0.0, 0.0), (1.0, 0.0)];
    assert!(m.check_runs(&[ok.clone()], &params(40.0)).is_ok());
    let mut p = params(40.0);
    p.freq_khz = 31.0;
    assert!(m.check_runs(&[ok.clone()], &p).unwrap_err().contains("frequency"));
    assert!(m.check_runs(&[], &params(40.0)).is_err());
    assert!(m.check_runs(&[ok.clone(), vec![(0.0, 0.0)]], &params(40.0)).is_err());
    assert!(m.check_runs(&[ok.clone(), vec![(0.0, 0.0), (f64::NAN, 0.0)]], &params(40.0)).is_err());
    assert!(m.check_runs(&[ok, vec![(0.0, 0.0), (150.0, 0.0)]], &params(40.0)).is_err());
    let mut slow = params(40.0);
    slow.speed_mm_s = 100.0;
    let e = m.check_runs(&[vec![(0.0, 0.0), (20.0, 0.0)]], &slow).unwrap_err();
    assert!(e.contains("one vector can hold: split"), "{e}");
    assert_eq!(log.lock().unwrap().len(), n, "check_runs writes nothing");
}

#[test]
fn chunks_count_jump_and_dwell_time() {
    // 400 runs of 0.5 mm at 2000 mm/s: 250 us lit, but each run also costs a
    // 600 us jump, a 300 us jump delay and a 100 us run-end dwell (1250 us).
    // Lit time alone is 0.1 s (one chunk at chunk_s 0.1); real time is 0.5 s.
    let (b, _log) = unlocked();
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    m.set_pacing(0.0, 0.1);
    let ev = Arc::new(Mutex::new(0usize));
    let e2 = ev.clone();
    m.set_progress(Some(Box::new(move |_| *e2.lock().unwrap() += 1)));
    let runs: Vec<Vec<(f64, f64)>> = (0..400).map(|k| {
        let y = -20.0 + k as f64 * 0.1;
        vec![(0.0, y), (0.5, y)]
    }).collect();
    let p = MarkParams { power_pct: 40.0, speed_mm_s: 2000.0, freq_khz: 30.0 };
    m.mark_runs(&runs, &p, &AtomicBool::new(false)).unwrap();
    let chunks = *ev.lock().unwrap();
    assert!(chunks >= 4, "0.5 s of board time in 0.1 s chunks, got {chunks} chunk(s)");
}

#[test]
fn paced_time_includes_jump_and_run_end_dwells() {
    // Fiber profile: no arm passes, so the real-time pacing stays short.
    // 500 runs of 0.1 mm at 2000 mm/s: Param0 is ~50 us lit + 600 us jump per
    // run (0.325 s), Param4 adds 300 us jump delay + 100 us dwell per run
    // (0.2 s). laser_off must wait for both plus the 0.3 s tail.
    type Times = Arc<Mutex<Vec<(std::time::Instant, Vec<u8>)>>>;
    let times: Times = Arc::new(Mutex::new(Vec::new()));
    let t = Probe {
        attempts: Arc::new(Mutex::new(Vec::new())),
        last_cmd: vec![],
        ep2_seen: 0,
        fail_after: None,
        stop_after: None,
        times: Some(times.clone()),
    };
    let cfg = MachineConfig { profile: "fiber".into(), ..MachineConfig::default() };
    let mut m = Machine::open(Board::with_transport(Box::new(t)), cfg.clone()).unwrap();
    m.set_pacing(1.0, 1.0);
    let runs: Vec<Vec<(f64, f64)>> = (0..500).map(|k| {
        let y = -25.0 + k as f64 * 0.1;
        vec![(0.0, y), (0.1, y)]
    }).collect();
    let p = MarkParams { power_pct: 40.0, speed_mm_s: 2000.0, freq_khz: 30.0 };
    let fiber = dbk2jp::profile::standard_fiber();
    let start = cfg.field().to_counts(0.0, -25.0, false).unwrap();
    let hdr = fiber.mark_header(power_byte(40.0, &fiber), 30.0, start);
    let off = unhex_batch(&golden_ep2("laser_off")[0]);
    m.mark_runs(&runs, &p, &AtomicBool::new(false)).unwrap();
    let w = times.lock().unwrap();
    let h = w.iter().position(|(_, b)| *b == hdr).expect("header written");
    let o = h + w[h..].iter().position(|(_, b)| *b == off).expect("laser_off after the job");
    let gap = w[o].0.duration_since(w[h].0).as_secs_f64();
    // Without the dwells the drain would end at ~0.625 s.
    assert!(gap >= 0.3 + 500.0 * (600.0 + 400.0) * 1e-6, "laser_off {gap:.3}s after the header; need >= 0.8 s");
}

#[test]
fn red_trace_counts_sends_raw_counts_with_red_only() {
    let stop = Arc::new(AtomicBool::new(false));
    // open = 3 EP2 writes, red on = 4th, loop writes 5 and 6, then stop.
    let (b, att) = probe(None, Some((6, stop.clone())));
    let mut m = Machine::open(b, MachineConfig::default()).unwrap();
    fast(&mut m);
    let n0 = att.lock().unwrap().len();
    assert!(m.red_trace_counts(&[vec![(1, 2)]], 0, &stop).is_err(), "zero vector time");
    assert!(m.red_trace_counts(&[vec![(1, 2)]], 70_000, &stop).is_err(), "vector time over 16 bits");
    assert!(m.red_trace_counts(&[vec![]], 500, &stop).is_err(), "no points");
    assert_eq!(att.lock().unwrap().len(), n0, "refusals write nothing");
    // Raw counts at the very edge of travel: no field mapping, swap or clamp.
    let lp: Vec<(u16, u16)> = vec![(0x0000, 0x1000), (0xFFFF, 0x1000), (0xFFFF, 0xF000), (0x0000, 0x1000)];
    m.red_trace_counts(&[lp.clone()], 750, &stop).unwrap();
    let a = att.lock().unwrap();
    let new = &a[n0..];
    let (mut outs, mut vecs) = (Vec::new(), Vec::new());
    for (ep, bytes, _) in new {
        if *ep == 0x06 && bytes[0] == 0x01 && bytes[1] == 0x11 {
            outs.push(bytes[4..6].to_vec());
        }
        if *ep == 0x02 {
            for f in bytes.chunks(12) {
                let w = |i: usize| u16::from_be_bytes([f[i], f[i + 1]]);
                assert_ne!(w(0), 0x0243, "no lit vector during a red trace");
                if w(0) == 0x0211 {
                    assert_eq!(w(4), 0, "MO must stay off");
                }
                if w(0) == 0x0241 {
                    vecs.push((w(2), w(4), w(6)));
                }
            }
        }
    }
    assert_eq!(outs.first().unwrap(), &vec![0, 1], "OUT0 on first");
    assert_eq!(outs.last().unwrap(), &vec![0, 0], "OUT0 off last");
    assert_eq!(vecs.len(), 2 * lp.len(), "the loop was written twice");
    for (k, v) in vecs.iter().enumerate() {
        let (x, y) = lp[k % lp.len()];
        assert_eq!(*v, (750, x, y));
    }
}

#[test]
fn arm_overhead_comes_from_the_profile() {
    assert_eq!(tbk_dpss().arm_overhead_s(), 2.9);
    assert_eq!(dbk2jp::profile::standard_fiber().arm_overhead_s(), 0.0);
}
