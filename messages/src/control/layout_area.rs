use crate::shapes::*;

use serde::*;

///
/// Indications of the area that a control can lay itself out in
///
#[derive(Clone, Serialize, Deserialize)]
pub enum LayoutArea {
    /// Control has no limits
    Unbounded,

    /// Control should try to limit itself to the specified maximum width
    MaximumWidth(f64),

    /// Control should try to limit itself to the specified maximum height
    MaximumHeight(f64),

    /// Control should try to fit itself into a specific region
    Maximum(UiSize),
}
