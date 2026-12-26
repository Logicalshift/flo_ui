use super::layout_area::*;
use super::control_state::*;

use crate::focus::*;
use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages sent to a UI control subprogram
///
/// A subprogram might manage multiple controls, so ControlIds are specified here. Typically this is
/// to simplify implementation (eg, a checkbox might re-use the implementation of a label): note that
/// UiControlState and UiControlValue messages do not specify the control ID they originate from so
/// externally subprograms generally indicate only represent a single element.
///
#[derive(Clone, Serialize, Deserialize)]
pub enum UiControl {
    /// Events indicating the user has interacted with the control
    Event(FocusEvent),

    /// Request that the control perform layout, with the given area as a hint
    ///
    /// Control is expected to send one UiControlLayout::MinimumSize message per 'StartLayout' request to
    /// indicate what size it wants. Controls can optionally use the LayoutArea argument to tune how they pick
    /// a minimum size (eg, a text control can pick a height according to the minimum width)
    ///
    /// Layout programs are generally told which controls they own when they start up (or sometimes dynamically)
    /// and which subprograms own them: this request is sent to these controls any time they need to perform
    /// layout.
    StartLayout(ControlId, LayoutArea),

    /// Indicates the final rectangle that has been allocated to the control (which may be larger or smaller
    /// than the requested minimum size)
    ///
    /// Layout program might send state updates before this is generated, in particular to indicate the
    /// UiControlVisibleArea when the control layout is itself clipped.
    ///
    /// Controls must have a final layout area before they will send drawing messages or request focus 
    /// areas. This is the area allocated to the control in the layout: they can choose to draw or create
    /// focus regions outside of this rectangle if they consider it necessary (in general controls should
    /// try to clip themselves to this region, though)
    FinishLayout(ControlId, UiRect),

    /// Updates the state of the control in this subprogram
    UpdateState(Vec<UiControlState>),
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
