use super::ui_point::*;
use super::ui_size::*;

use flo_curves::geo::*;

use serde::*;

///
/// Represents a rectangular region in UI coordinates
///
#[derive(Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiRect(pub UiPoint, pub UiSize);
