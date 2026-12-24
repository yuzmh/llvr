//! Optimization pipelines.

pub mod legacy;
mod opts;
mod pipeline;

pub use opts::PassOpts;
pub use pipeline::{Level, Pipeline};
