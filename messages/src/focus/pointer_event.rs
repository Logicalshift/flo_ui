use super::control_id::*;
use super::event::*;

use flo_canvas_events::*;
use flo_scene_messages::prelude::*;

use serde::*;

///
/// An event relating to the mouse pointer for a focused control
///
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum FocusPointerEvent {
    /// A pointer device has changed its state
    Pointer(Option<ControlId>, PointerAction, PointerId, PointerState),

    /// The mouse was released over a control in the specified subprogram
    Drop(SubProgramId, Option<ControlId>),

    /// While being held down, the mouse has moved over a control in the specified subprogram
    Hover(SubProgramId, Option<ControlId>),
}

impl FocusPointerEvent {
    ///
    /// Returns this event with a new target
    ///
    pub fn with_target(self, new_target: Option<ControlId>) -> Self {
        match self {
            FocusPointerEvent::Pointer(_, pointer_action, pointer_id, pointer_state)    => FocusPointerEvent::Pointer(new_target, pointer_action, pointer_id, pointer_state),
            FocusPointerEvent::Drop(program_id, target_control)                         => FocusPointerEvent::Drop(program_id, target_control),
            FocusPointerEvent::Hover(program_id, target_control)                        => FocusPointerEvent::Hover(program_id, target_control),
        }
    }
}

impl SceneMessage for FocusPointerEvent {
    fn message_type_name() -> String { "flo_ui::FocusPointerEvent".into() }

    fn initialise(init_context: &mut impl InitialisationContext) {
        setup_events(init_context);
    }
}