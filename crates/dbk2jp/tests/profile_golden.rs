mod common;
use common::{field_208_swap, golden_ep2, hex};
use dbk2jp::profile::*;

#[test]
fn arm_cc_matches_python() {
    let p = tbk_dpss();
    let park = field_208_swap().to_counts(0.0, 0.0, true).unwrap();
    let got: Vec<String> = p.arm_sequence(0xCC).iter().map(|b| hex(&p.arm_batch(*b, park))).collect();
    assert_eq!(got.len(), 2);
    assert_eq!(got, golden_ep2("arm_cc"));
}

#[test]
fn arm_zero_matches_python() {
    let p = tbk_dpss();
    let park = field_208_swap().to_counts(0.0, 0.0, true).unwrap();
    let got: Vec<String> = p.arm_sequence(0).iter().map(|b| hex(&p.arm_batch(*b, park))).collect();
    assert_eq!(got, golden_ep2("arm_00"));
}

#[test]
fn arm_zero_is_a_single_zero_pass() {
    assert_eq!(tbk_dpss().arm_sequence(0), vec![0x00]);
    assert_eq!(tbk_dpss().arm_sequence(0xCC), vec![0x00, 0xCC]);
    assert!(standard_fiber().arm_sequence(0xCC).is_empty());
}

#[test]
fn pump_header_matches_python() {
    let start = field_208_swap().to_counts(0.0, 0.0, false).unwrap();
    let got = hex(&tbk_dpss().mark_header(0xCC, 30.0, start));
    assert_eq!(vec![got], golden_ep2("pump_header"));
}

#[test]
fn fiber_header_shape() {
    let h = standard_fiber().mark_header(0x80, 40.0, (1, 2));
    assert_eq!(h.len(), 12 * 5);
    assert_eq!(&h[0..12], &dbk2jp::cmd(0x0211, 0x1100, 0x0100, 0, 0, 0));
    assert_eq!(&h[12..24], &dbk2jp::set_power_raw(40.0, 0x80, 0, 50.0));
}

#[test]
fn power_byte_rounds_and_clamps() {
    let p = tbk_dpss();
    assert_eq!(power_byte(40.0, &p), 102);
    assert_eq!(power_byte(100.0, &p), 255);
    assert_eq!(power_byte(0.0, &p), 0);
    assert_eq!(power_byte(150.0, &p), 255);
    assert_eq!(power_byte(-5.0, &p), 0);
    assert_eq!(power_byte(f64::NAN, &p), 0);
    let mut q = tbk_dpss();
    q.max_power_pct = 50.0;
    assert_eq!(power_byte(100.0, &q), 128);
}

#[test]
fn profiles_by_id() {
    assert!(by_id("tbk-dpss").unwrap().needs_arm);
    assert!(!by_id("fiber").unwrap().needs_arm);
    assert!(by_id("nope").is_none());
}
