use super::keyboard_event::*;
use super::pointer_event::*;
use super::window_event::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages that the focus subprogram can send to focused subprograms
///
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum FocusEvent {
    /// Pointer event
    Pointer(FocusPointerEvent),

    /// Keyboard event
    Keyboard(FocusKeyboardEvent),

    /// Window event
    Window(FocusWindowEvent),
}

///
/// Sets up the connections that convert the specific event types to the 'general' event type
///
pub(super) fn setup_events(init_context: &mut impl InitialisationContext) {
    // Convert the specific events to the 'general' event type so programs can receive all the events if they need to
    init_context.connect_programs(StreamSource::Filtered(FilterHandle::conversion_filter::<FocusPointerEvent, FocusEvent>()), (), StreamId::with_message_type::<FocusPointerEvent>()).unwrap();
    init_context.connect_programs(StreamSource::Filtered(FilterHandle::conversion_filter::<FocusKeyboardEvent, FocusEvent>()), (), StreamId::with_message_type::<FocusKeyboardEvent>()).unwrap();
    init_context.connect_programs(StreamSource::Filtered(FilterHandle::conversion_filter::<FocusWindowEvent, FocusEvent>()), (), StreamId::with_message_type::<FocusWindowEvent>()).unwrap();
}

impl SceneMessage for FocusEvent {
    fn message_type_name() -> String { "flo_ui::FocusEvent".into() }

    fn initialise(init_context: &mut impl InitialisationContext) {
        setup_events(init_context);
    }
}

impl Into<FocusEvent> for FocusPointerEvent {
    #[inline]
    fn into(self) -> FocusEvent {
        FocusEvent::Pointer(self)
    }
}

impl Into<FocusEvent> for FocusKeyboardEvent {
    #[inline]
    fn into(self) -> FocusEvent {
        FocusEvent::Keyboard(self)
    }
}

impl Into<FocusEvent> for FocusWindowEvent {
    #[inline]
    fn into(self) -> FocusEvent {
        FocusEvent::Window(self)
    }
}