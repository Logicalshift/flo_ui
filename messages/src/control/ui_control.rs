use super::layout_area::*;
use super::control_state::*;

use crate::focus::*;
use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

///
/// Messages sent to a UI control subprogram
///
/// Each subprogram represents a single control from the layout programs perspective (so lays itself out
/// in a single rectangle). ControlIds may be used with the Focus program if a control consists of several
/// subcomponents (however, these are not visible from the perspective of the layout program)
///
#[derive(Clone, Serialize, Deserialize)]
pub enum UiControl {
    /// Events indicating the user has interacted with the control
    Event(FocusEvent),

    /// Request that the control perform layout, with the given area as a hint
    ///
    /// The control responds to thiswith at least one UiControlLayout message
    /// to indicate its requirements from the layout program, which will respond with a FinishLayout once the
    /// scene has become idle. Controls should send these requests as soon as possible using their current state
    /// (ie, they must not wait for the scene to become idle as they will generally do for state updates)
    ///
    /// Layout programs are generally told which controls they own when they start up (or sometimes dynamically)
    /// and which subprograms own them: this request is sent to these controls any time they need to perform
    /// layout.
    StartLayout(LayoutArea),

    /// Indicates the final rectangle that has been allocated to the control (which may be larger or smaller
    /// than the requested minimum size). The rectangle can be 'None' if the layout has entirely excluded
    /// the control. Can be resent when the layout for this control changes.
    ///
    /// Layout program might send state updates before this is generated, in particular to indicate the
    /// UiControlVisibleArea when the control layout is itself clipped.
    ///
    /// Controls must have a final layout area before they will send drawing messages or request focus 
    /// areas. This is the area allocated to the control in the layout: they can choose to draw or create
    /// focus regions outside of this rectangle if they consider it necessary (in general controls should
    /// try to clip themselves to this region, though)
    ///
    /// When 'None' is passed in here, the control must release any regions it has and should stop sending
    /// draw messages.
    FinishLayout(Option<UiRect>),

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
