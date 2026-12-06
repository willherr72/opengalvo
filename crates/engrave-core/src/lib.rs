//! Pure geometry for OpenGalvo engraving (millimetres, +Y up).
pub mod fill;
pub mod geom;
pub mod raster;
pub mod vector;

pub use fill::{hatch, order_runs};
pub use geom::{rdp_closed, split_long, BBox, Pt, Shape, Transform};
pub use raster::{trace_image, TraceOpts};
pub use vector::{import_svg, text_shape, Fonts};
