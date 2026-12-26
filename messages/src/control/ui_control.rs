use super::layout_area::*;
use super::control_state::*;

use crate::focus::*;
use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages sent to a UI control
///
#[derive(Clone, Serialize, Deserialize)]
pub enum UiControl {
    /// Events indicating the user has interacted with the control
    Event(FocusEvent),

    /// Request that the control perform layout, with the given area as a hint
    StartLayout(ControlId, LayoutArea),

    /// Indicates the final rectangle that has been allocated to the control
    FinishLayout(ControlId, UiRect),

    /// Updates the state of the control
    UpdateState(ControlId, Vec<UiControlState>),
}

impl SceneMessage for UiControl {
    fn message_type_name() -> String {
        "flo_ui::UiControl".into()
    }

    fn initialise(context: &mut impl InitialisationContext) {
        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<FocusEvent, UiControl>()),
            (),
            StreamId::with_message_type::<FocusEvent>(),
        ).unwrap();

        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<FocusPointerEvent, UiControl>()),
            (),
            StreamId::with_message_type::<FocusPointerEvent>(),
        ).unwrap();

        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<FocusKeyboardEvent, UiControl>()),
            (),
            StreamId::with_message_type::<FocusKeyboardEvent>(),
        ).unwrap();

        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<FocusWindowEvent, UiControl>()),
            (),
            StreamId::with_message_type::<FocusWindowEvent>(),
        ).unwrap();
    }
}

impl Into<UiControl> for FocusEvent {
    #[inline]
    fn into(self) -> UiControl {
        UiControl::Event(self)
    }
}

impl Into<UiControl> for FocusPointerEvent {
    #[inline]
    fn into(self) -> UiControl {
        UiControl::Event(FocusEvent::Pointer(self))
    }
}

impl Into<UiControl> for FocusKeyboardEvent {
    #[inline]
    fn into(self) -> UiControl {
        UiControl::Event(FocusEvent::Keyboard(self))
    }
}

impl Into<UiControl> for FocusWindowEvent {
    #[inline]
    fn into(self) -> UiControl {
        UiControl::Event(FocusEvent::Window(self))
    }
}
