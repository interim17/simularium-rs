//! The data objects (Python: the `simulariumio.data_objects` package).
//!
//! `mod.rs` is a directory's index file: it declares which files in this
//! folder are modules and re-exports their public types, so the rest of the
//! crate writes `crate::data::AgentData` without caring which file it is in.

mod agent_data;
mod camera_data;
mod dimension_data;
mod display_data;
mod input_file_data;
mod meta_data;
mod model_meta_data;
mod plots;
mod trajectory_data;
mod unit_data;

pub use agent_data::AgentData;
pub use camera_data::CameraData;
pub use dimension_data::{Axis, DimensionData};
pub use display_data::{DisplayData, DisplayType, unpack_display_data};
pub use input_file_data::InputFileData;
pub use meta_data::MetaData;
pub use model_meta_data::ModelMetaData;
pub use plots::{HistogramPlotData, PlotData, ScatterPlotData, check_plot_type};
pub use trajectory_data::TrajectoryData;
pub use unit_data::UnitData;
