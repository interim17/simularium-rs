//! Python: `filters/translate_filter.py`

use super::Filter;
use crate::data::TrajectoryData;
use crate::error::Result;
use crate::spatial::translate_agent_positions;
use indexmap::IndexMap;

/// Adds an XYZ translation to the position of every agent.
#[derive(Debug, Clone, Default)]
pub struct TranslateFilter {
    /// Translation for agents of each type name.
    pub translation_per_type: IndexMap<String, [f64; 3]>,
    /// Translation for agents of any type not in `translation_per_type`.
    pub default_translation: [f64; 3],
}

impl TranslateFilter {
    pub fn new(
        translation_per_type: IndexMap<String, [f64; 3]>,
        default_translation: [f64; 3],
    ) -> Self {
        Self {
            translation_per_type,
            default_translation,
        }
    }
}

impl Filter for TranslateFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        translate_agent_positions(
            &mut data.agent_data,
            self.default_translation,
            &self.translation_per_type,
        );
        Ok(data)
    }
}
