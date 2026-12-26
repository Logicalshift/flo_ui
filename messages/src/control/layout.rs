use crate::focus::*;
use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages sent by a control relating to their layout
///
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlLayout {
    /// A new control has been introduced and wants to be part of the layout
    RequestLayout(SubProgramId, ControlId),

    /// The minimum size that the control wants to lay itself out in
    MinimumSize(ControlId, UiSize),
}