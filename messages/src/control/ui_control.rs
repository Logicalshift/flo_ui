use super::layout_area::*;

use crate::focus::*;
use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages sent to a UI control
///
#[derive(Clone, Serialize, Deserialize)]
pub enum UiControl {
    // /// Events indicating the user has interacted with the control
    // Event(FocusEvent),

    /// Request that the control perform layout, with the given area as a hint
    StartLayout(LayoutArea),

    /// Indicates the final rectangle that has been allocated to the control
    FinishLayout(UiRect),
}

impl SceneMessage for UiControl {
    fn message_type_name() -> String {
        "flo_ui::UiControl".into()
    }

    fn initialise(context: &mut impl InitialisationContext) {
        
    }
}
