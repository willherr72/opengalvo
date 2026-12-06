use engrave_core::{import_svg, text_shape, Fonts};

const RECT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="5mm" viewBox="0 0 100 50"><rect width="100" height="50"/></svg>"#;

#[test]
fn rect_in_mm() {
    let s = import_svg(RECT.as_bytes(), &Fonts::system()).unwrap();
    let b = s.bbox().unwrap();
    assert!((b.x1 - b.x0 - 10.0).abs() < 1e-6 && (b.y1 - b.y0 - 5.0).abs() < 1e-6);
    assert!((b.x0 + b.x1).abs() < 1e-6 && (b.y0 + b.y1).abs() < 1e-6);
    assert_eq!(s.closed.len(), 1);
}

#[test]
fn px_units_are_96_dpi() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96"/></svg>"#;
    let b = import_svg(svg.as_bytes(), &Fonts::system()).unwrap().bbox().unwrap();
    assert!((b.x1 - b.x0 - 25.4).abs() < 1e-6 && (b.y1 - b.y0 - 25.4).abs() < 1e-6);
}

#[test]
fn circle_is_flattened_finely() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><circle cx="10" cy="10" r="10"/></svg>"#;
    let s = import_svg(svg.as_bytes(), &Fonts::system()).unwrap();
    assert_eq!(s.closed.len(), 1);
    for p in &s.closed[0] {
        assert!((p.0.hypot(p.1) - 10.0).abs() < 0.01, "{p:?}");
    }
    assert!(s.closed[0].len() > 20);
}

#[test]
fn stroke_only_path_is_open() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><path d="M0 0 L10 0" stroke="black" fill="none"/></svg>"#;
    let s = import_svg(svg.as_bytes(), &Fonts::system()).unwrap();
    assert_eq!(s.open.len(), 1);
    assert!(s.closed.is_empty());
}

#[test]
fn transforms_applied() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><g transform="translate(50 50) rotate(90)"><rect width="20" height="10"/></g></svg>"#;
    let b = import_svg(svg.as_bytes(), &Fonts::system()).unwrap().bbox().unwrap();
    assert!((b.x1 - b.x0 - 10.0).abs() < 1e-4 && (b.y1 - b.y0 - 20.0).abs() < 1e-4);
}

#[test]
fn y_is_up() {
    // Small square at the top of the document ends up with larger y than one at the bottom.
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><rect width="10" height="10"/><rect y="90" width="10" height="10"/><rect y="0" x="0" width="20" height="2"/></svg>"#;
    let s = import_svg(svg.as_bytes(), &Fonts::system()).unwrap();
    let top = &s.closed[0];
    let bot = &s.closed[1];
    assert!(top[0].1 > bot[0].1);
}

#[test]
fn text_makes_geometry() {
    let f = Fonts::system();
    let fam = f.families().into_iter().next().expect("a system font");
    let s = text_shape("Hi", &fam, 5.0, &f).unwrap();
    assert!(!s.is_empty());
    let b = s.bbox().unwrap();
    assert!(b.y1 - b.y0 > 2.0 && b.y1 - b.y0 < 6.0);
}

#[test]
fn multiline_text_is_taller() {
    let f = Fonts::system();
    let fam = f.families().into_iter().next().expect("a system font");
    let one = text_shape("HI", &fam, 5.0, &f).unwrap().bbox().unwrap();
    let two = text_shape("HI\nHI", &fam, 5.0, &f).unwrap().bbox().unwrap();
    assert!(two.y1 - two.y0 > (one.y1 - one.y0) * 1.8);
}

#[test]
fn bad_svg_errors() {
    assert!(import_svg(b"<svg", &Fonts::system()).is_err());
}
