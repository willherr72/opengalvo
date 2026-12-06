use engrave_core::*;

#[test]
fn default_grid_layout() {
    let (items, cells) = test_grid(&GridSpec::default()).unwrap();
    assert_eq!(items.len(), 17);
    assert_eq!(cells.len(), 16);
    assert_eq!(cells[0].power_pct, 20.0);
    assert_eq!(cells[0].speed_mm_s, 300.0);
    let maxy = cells.iter().map(|c| c.centre.1).fold(f64::MIN, f64::max);
    assert_eq!(cells[0].centre.1, maxy);
    assert!((cells[1].centre.0 - cells[0].centre.0 - 4.5).abs() < 1e-9);
    assert!((cells[0].centre.1 - cells[4].centre.1 - 4.5).abs() < 1e-9);
    // grid centred on (0,0): W = 4*3+3*1.5 = 16.5
    assert!((cells[0].centre.0 + 16.5 / 2.0 - 1.5).abs() < 1e-9);
    assert_eq!(items[0].id, "grid-r0-c0");
    assert_eq!(items[16].id, "grid-mark");
}

#[test]
fn empty_or_bad_spec_errs() {
    let mut s = GridSpec::default();
    s.powers.clear();
    assert!(test_grid(&s).is_err());
    let mut s = GridSpec::default();
    s.speeds[0] = 0.0;
    assert!(test_grid(&s).is_err());
    let mut s = GridSpec::default();
    s.powers[0] = 101.0;
    assert!(test_grid(&s).is_err());
    let mut s = GridSpec::default();
    s.cell_mm = f64::NAN;
    assert!(test_grid(&s).is_err());
}

#[test]
fn grid_compiles_to_16_passes() {
    let (items, _) = test_grid(&GridSpec::default()).unwrap();
    let j = compile(&items, &Limits { field_mm: 208.0, arm_overhead_s: 2.2, offset_mm: (0.0, 0.0) }).unwrap();
    assert_eq!(j.passes.len(), 16);
    assert!(j.passes.iter().all(|p| p.repeat == 1));
}
