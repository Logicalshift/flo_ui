use super::event::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// An event relating to the window a focused control is in
///
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum FocusWindowEvent {
    /// The window has a new scale
    Scale(f64),

    /// Window has a new size
    Resize(f64, f64),

    /// Window was closed
    Closed,
}

impl SceneMessage for FocusWindowEvent {
    fn message_type_name() -> String { "flo_ui::FocusWindowEvent".into() }

    fn initialise(init_context: &mut impl InitialisationContext) {
        setup_events(init_context);
    }
}