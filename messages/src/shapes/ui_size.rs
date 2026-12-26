use serde::*;

///
/// Represents the size of a region in UI units
///
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct UiSize(pub f64, pub f64);
