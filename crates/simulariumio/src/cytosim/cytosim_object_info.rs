//! Python: `cytosim/cytosim_object_info.py`

use crate::data::{DisplayData, InputFileData};
use indexmap::IndexMap;

/// What is needed to read one kind of Cytosim object (fibers, solids,
/// singles or couples): its report file and how to display its types.
///
/// ```
/// use simulariumio::InputFileData;
/// use simulariumio::cytosim::CytosimObjectInfo;
///
/// let file = InputFileData::new("% frame 0\n 1 1 +0.5 +0.5 +0.5\n").unwrap();
/// let info = CytosimObjectInfo::new(file).with_position_indices([2, 3, 4]);
/// assert!(info.display_data.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CytosimObjectInfo {
    /// The contents of a Cytosim report text file, e.g. `fiber_points.txt`.
    pub cytosim_file: InputFileData,
    /// The type ID ("class") in the Cytosim data mapped to display names and
    /// rendering info. Default: the name "[object type][type ID]" such as
    /// "fiber1", radius 1.0, default representations and colors.
    pub display_data: IndexMap<i64, DisplayData>,
    /// Which columns hold X, Y and Z, counting from 0. Cytosim's reports do
    /// not all have the same columns; override this if yours differ.
    /// Not used for fibers. Default: `[2, 3, 4]`.
    pub position_indices: [usize; 3],
}

impl CytosimObjectInfo {
    /// The columns Cytosim's `single:position`, `couple:state` and `solid`
    /// reports use for X, Y and Z.
    pub const DEFAULT_POSITION_INDICES: [usize; 3] = [2, 3, 4];

    /// Info with the Python defaults: no display data, positions in columns
    /// 2, 3 and 4.
    pub fn new(cytosim_file: InputFileData) -> Self {
        Self {
            cytosim_file,
            display_data: IndexMap::new(),
            position_indices: Self::DEFAULT_POSITION_INDICES,
        }
    }

    /// Sets the display data, by Cytosim type ID.
    pub fn with_display_data(mut self, display_data: IndexMap<i64, DisplayData>) -> Self {
        self.display_data = display_data;
        self
    }

    /// Sets the columns that hold X, Y and Z.
    pub fn with_position_indices(mut self, position_indices: [usize; 3]) -> Self {
        self.position_indices = position_indices;
        self
    }
}
