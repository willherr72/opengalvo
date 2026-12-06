//! Pure geometry for OpenGalvo engraving (millimetres, +Y up).
pub mod fill;
pub mod geom;
pub mod grid;
pub mod job;
pub mod raster;
pub mod vector;

pub use fill::{hatch, order_runs};
pub use job::{compile, frame_loops, CompiledJob, FrameMode, Item, Limits, MarkSettings, Pass};
pub use grid::{test_grid, GridCell, GridSpec};
pub use geom::{rdp_closed, split_long, BBox, Pt, Shape, Transform};
pub use raster::{trace_image, TraceOpts};
pub use vector::{import_svg, text_shape, Fonts};
