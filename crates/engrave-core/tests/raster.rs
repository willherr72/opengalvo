use engrave_core::{hatch, trace_image, Shape, TraceOpts};
use image::{ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;

fn png(img: &RgbaImage) -> Vec<u8> {
    let mut v = Vec::new();
    img.write_to(&mut Cursor::new(&mut v), ImageFormat::Png).unwrap();
    v
}

fn canvas(w: u32, h: u32, bg: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(w, h, Rgba(bg))
}

fn disc(img: &mut RgbaImage, cx: f64, cy: f64, r: f64, col: [u8; 4]) {
    for (x, y, p) in img.enumerate_pixels_mut() {
        let d = ((x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2)).sqrt();
        if d <= r {
            *p = Rgba(col);
        }
    }
}

fn white_png(w: u32, h: u32) -> Vec<u8> {
    png(&canvas(w, h, [255, 255, 255, 255]))
}

const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn check_disc(s: &Shape) {
    assert_eq!(s.closed.len(), 1);
    assert!(s.open.is_empty());
    let b = s.bbox().unwrap();
    assert!(((b.x1 - b.x0) - 20.0).abs() < 0.2, "width {}", b.x1 - b.x0);
    assert!(((b.x0 + b.x1) / 2.0).abs() < 0.1);
    assert!(((b.y0 + b.y1) / 2.0).abs() < 0.1);
}

#[test]
fn black_disc_on_white() {
    let mut im = canvas(200, 120, WHITE);
    disc(&mut im, 100.0, 60.0, 40.0, BLACK);
    check_disc(&trace_image(&png(&im), &TraceOpts::default()).unwrap());
}

#[test]
fn white_disc_on_black() {
    let mut im = canvas(200, 120, BLACK);
    disc(&mut im, 100.0, 60.0, 40.0, WHITE);
    check_disc(&trace_image(&png(&im), &TraceOpts::default()).unwrap());
}

#[test]
fn ring_gives_two_contours() {
    let mut im = canvas(200, 120, WHITE);
    disc(&mut im, 100.0, 60.0, 40.0, BLACK);
    disc(&mut im, 100.0, 60.0, 25.0, WHITE);
    let s = trace_image(&png(&im), &TraceOpts::default()).unwrap();
    assert_eq!(s.closed.len(), 2);
    let segs = hatch(&s.closed, 0.05, 0.0);
    assert!(!segs.is_empty());
    for (a, b) in segs {
        let crosses = a.1.abs() < 1.0 && a.0.min(b.0) < -0.5 && a.0.max(b.0) > 0.5;
        assert!(!crosses, "segment crosses hole: {:?} {:?}", a, b);
    }
}

#[test]
fn transparent_background() {
    let mut im = canvas(200, 120, [0, 0, 0, 0]);
    disc(&mut im, 100.0, 60.0, 40.0, BLACK);
    check_disc(&trace_image(&png(&im), &TraceOpts::default()).unwrap());
}

#[test]
fn ink_touching_border_still_closed() {
    let mut im = canvas(200, 120, WHITE);
    for y in 0..120 {
        for x in 0..100 {
            im.put_pixel(x, y, Rgba(BLACK));
        }
    }
    // corners differ here, so the corner-colour background is not pure white
    let s = trace_image(&png(&im), &TraceOpts::default()).unwrap();
    assert!(!s.closed.is_empty());
    for r in &s.closed {
        assert_eq!(r.first(), r.last());
    }
}

#[test]
fn blank_image_errors() {
    assert!(trace_image(&white_png(50, 50), &TraceOpts::default()).unwrap_err().contains("no artwork"));
}

#[test]
fn y_is_up() {
    let mut top = canvas(200, 200, WHITE);
    disc(&mut top, 100.0, 40.0, 25.0, BLACK);
    disc(&mut top, 100.0, 160.0, 25.0, BLACK);
    // one-disc images: compare the two single-disc traces via a combined image
    let s = trace_image(&png(&top), &TraceOpts::default()).unwrap();
    assert_eq!(s.closed.len(), 2);
    let cy = |r: &Vec<(f64, f64)>| r.iter().map(|p| p.1).sum::<f64>() / r.len() as f64;
    let (a, b) = (cy(&s.closed[0]), cy(&s.closed[1]));
    // top-of-image disc must be the +Y one
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    assert!(hi > 5.0 && lo < -5.0);
    let mut one = canvas(200, 200, WHITE);
    disc(&mut one, 100.0, 40.0, 25.0, BLACK);
    disc(&mut one, 100.0, 160.0, 25.0, BLACK);
    // asymmetric check: make the top disc larger so its ring is distinguishable
    let mut asym = canvas(200, 200, WHITE);
    disc(&mut asym, 100.0, 40.0, 30.0, BLACK);
    disc(&mut asym, 100.0, 170.0, 15.0, BLACK);
    let s = trace_image(&png(&asym), &TraceOpts::default()).unwrap();
    let ext = |r: &Vec<(f64, f64)>| {
        let (lo, hi) = r.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.0), h.max(p.0)));
        hi - lo
    };
    let big = s.closed.iter().max_by(|a, b| ext(a).partial_cmp(&ext(b)).unwrap()).unwrap();
    assert!(cy(big) > 0.0);
}
