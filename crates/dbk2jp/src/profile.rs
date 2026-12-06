//! Laser profiles: the byte recipes that fire a particular laser source.
//! The TBK DPSS recipe is hardware-proven and checked against Python captures.

use crate::protocol::{cmd, set_power_raw};

#[derive(Clone, Debug, PartialEq)]
pub struct LaserProfile {
    pub id: &'static str,
    pub name: &'static str,
    pub verified: bool,
    /// Allowed marking frequency range in kHz.
    pub freq_khz: (f64, f64),
    pub max_power_pct: f64,
    pub needs_arm: bool,
}

const ARM_CODE: u16 = 0x1100;
const MARK_CODE: u16 = 0x3300;
const MO_FLAG: u16 = 0x0100;
const MARK_BYTE: u8 = 0xCC;

pub fn tbk_dpss() -> LaserProfile {
    LaserProfile {
        id: "tbk-dpss",
        name: "TBK 958M (5 W DPSS)",
        verified: true,
        freq_khz: (30.0, 30.0),
        max_power_pct: 100.0,
        needs_arm: true,
    }
}

pub fn standard_fiber() -> LaserProfile {
    LaserProfile {
        id: "fiber",
        name: "Standard fiber (unverified)",
        verified: false,
        freq_khz: (20.0, 80.0),
        max_power_pct: 100.0,
        needs_arm: false,
    }
}

pub fn by_id(id: &str) -> Option<LaserProfile> {
    match id {
        "tbk-dpss" => Some(tbk_dpss()),
        "fiber" => Some(standard_fiber()),
        _ => None,
    }
}

/// Power percent to the 0..=255 power byte, clamped to the profile's maximum.
pub fn power_byte(pct: f64, profile: &LaserProfile) -> u8 {
    if pct.is_nan() {
        return 0;
    }
    let p = pct.clamp(0.0, profile.max_power_pct.max(0.0));
    (p * 255.0 / 100.0).round().clamp(0.0, 255.0) as u8
}

impl LaserProfile {
    /// Seconds one marking pass spends arming and disarming, on top of its
    /// vectors and the 0.3 s drain: the source for estimates
    /// (`engrave_core::Limits::arm_overhead_s`).
    ///
    /// Read from `Machine`'s sequence, not measured on hardware. One arm pass
    /// is a reset (3 asks with 40 ms settles, ~0.12 s) + 0.5 s run + laser_off
    /// + 0.3 s silence, ~0.94 s. A job arms twice (0x00 then the power byte),
    /// resets once more before the header, and disarms once:
    /// 2 x 0.94 + 0.12 + 0.94 ~= 2.9 s. Profiles that need no arming: 0.
    pub fn arm_overhead_s(&self) -> f64 {
        if self.needs_arm {
            2.9
        } else {
            0.0
        }
    }

    /// EP 0x02 batch for one arm pass at `byte` (header + jump to park + 10 dwell vectors).
    pub fn arm_batch(&self, byte: u8, park: (u16, u16)) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(cmd(0x0211, ARM_CODE, MO_FLAG, 0, 0, 0));
        v.extend(set_power_raw(30.0, byte, 0, 50.0));
        v.extend(cmd(0x0217, 0, 0, 0, 0, 0));
        v.extend(cmd(0x0208, 0, 0, 0, 0, 0));
        v.extend(cmd(0x0241, 500, park.0, park.1, 0, 500));
        for _ in 0..10 {
            v.extend(cmd(0x0243, 20_000, park.0, park.1, 0, 0));
        }
        v
    }

    /// Bytes to latch for a job at `byte`: [0x00, byte], or [0x00] when byte == 0.
    pub fn arm_sequence(&self, byte: u8) -> Vec<u8> {
        if !self.needs_arm {
            Vec::new()
        } else if byte == 0 {
            vec![0x00]
        } else {
            vec![0x00, byte]
        }
    }

    /// EP 0x02 header for the marking job (no vectors), ending with a jump to `start`.
    /// For the TBK DPSS the pump current comes from the arm latch, so the mark
    /// power word always carries 0xCC and `byte` is ignored.
    pub fn mark_header(&self, byte: u8, freq_khz: f64, start: (u16, u16)) -> Vec<u8> {
        let mut v = Vec::new();
        if self.needs_arm {
            v.extend(cmd(0x0211, MARK_CODE, MO_FLAG, 8000, 0, 0));
            v.extend(set_power_raw(30.0, MARK_BYTE, 0, 50.0));
            v.extend(cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0));
            v.extend(cmd(0x0213, 0, 0, 0x00FF, 0, 0));
        } else {
            v.extend(cmd(0x0211, ARM_CODE, MO_FLAG, 0, 0, 0));
            v.extend(set_power_raw(freq_khz, byte, 0, 50.0));
        }
        v.extend(cmd(0x0217, 0, 0, 0, 0, 0));
        v.extend(cmd(0x0208, 0, 0, 0, 0, 0));
        v.extend(cmd(0x0241, 500, start.0, start.1, 0, 500));
        v
    }
}
