//! Compile limits derived from the machine configuration.

use dbk2jp::{profile, MachineConfig};
use engrave_core::Limits;

/// Limits for `engrave_core::compile` for this machine: field, offset and the
/// profile's arm/disarm overhead (0 for an unknown profile).
pub fn job_limits(cfg: &MachineConfig) -> Limits {
    Limits {
        field_mm: cfg.field_mm,
        offset_mm: cfg.offset_mm,
        arm_overhead_s: profile::by_id(&cfg.profile).map_or(0.0, |p| p.arm_overhead_s()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_follow_config_and_profile() {
        let mut c = MachineConfig::default();
        c.offset_mm = (1.0, -2.0);
        let l = job_limits(&c);
        assert_eq!(l.field_mm, 208.0);
        assert_eq!(l.offset_mm, (1.0, -2.0));
        assert!(l.arm_overhead_s > 0.0);
        c.profile = "fiber".into();
        assert_eq!(job_limits(&c).arm_overhead_s, 0.0);
        c.profile = "nope".into();
        assert_eq!(job_limits(&c).arm_overhead_s, 0.0);
    }
}
