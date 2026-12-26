use crate::focus::*;
use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages sent by a control relating to their layout
///
/// Control subprograms send these messages to the 'Any' target: layout subprograms will tell SceneControl where
/// each control subprogram's messages should be delivered.
///
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlLayout {
    /// The minimum size that the control wants to lay itself out in
    ///
    /// This is normally sent as a response to a `StartLayout` request, but can be also be sent at any time
    /// if the control needs to change its size (layouts wait for the scene to become idle before they act,
    /// so controls can send multiple sizing events)
    MinimumSize(SubProgramId, UiSize),

    /// The control is hidden. Indicates to the layout program that this control has a minimum size of 0,
    /// and that the control itself doesn't care what its bounding box is.
    Hidden(SubProgramId),
}

impl SceneMessage for UiControlLayout {
    #[inline]
    fn message_type_name() -> String {
        "flo_ui::UiControlLayout".into()
    }
}
