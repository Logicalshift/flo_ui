use super::control_id::*;
use super::event::*;

use flo_canvas_events::*;
use flo_scene_messages::prelude::*;

use serde::*;

///
/// An event relating to the keyboard for a focused control
///
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum FocusKeyboardEvent {
    /// The user has pressed a key (parameters are scancode and the name of the key that was pressed, if known)
    KeyDown(Option<ControlId>, u64, Option<Key>),

    /// The user has released a key (parameters are scancode and the name of the key that was pressed, if known)
    KeyUp(Option<ControlId>, u64, Option<Key>),

    /// The specified control ID has received keyboard focus
    Focused(ControlId),

    /// The specified control ID has lost keyboard focus (when focus moves, we unfocus first)
    Unfocused(ControlId),
}

impl FocusKeyboardEvent {
    ///
    /// Returns this event with a new target
    ///
    pub fn with_target(self, new_target: Option<ControlId>) -> Self {
        match self {
            FocusKeyboardEvent::KeyDown(_, code, key)   => { FocusKeyboardEvent::KeyDown(new_target, code, key) },
            FocusKeyboardEvent::KeyUp(_, code, key)     => { FocusKeyboardEvent::KeyUp(new_target, code, key) },
            FocusKeyboardEvent::Focused(_)              => { FocusKeyboardEvent::Focused(new_target.unwrap()) },
            FocusKeyboardEvent::Unfocused(_)            => { FocusKeyboardEvent::Unfocused(new_target.unwrap()) },
        }
    }
}

impl SceneMessage for FocusKeyboardEvent {
    fn message_type_name() -> String { "flo_ui::FocusKeyboardEvent".into() }

    fn initialise(init_context: &mut impl InitialisationContext) {
        setup_events(init_context);
    }
}