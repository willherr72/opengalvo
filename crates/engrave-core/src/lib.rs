//! Pure geometry for OpenGalvo engraving (millimetres, +Y up).
pub mod fill;
pub mod geom;

pub use fill::{hatch, order_runs};
pub use geom::{rdp_closed, split_long, BBox, Pt, Shape, Transform};
