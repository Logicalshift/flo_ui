use crate::shapes::*;

use flo_scene_messages::prelude::*;

use serde::*;

use std::borrow::*;

///
/// Values that can be used to represent the various parts of the state of a control
///
/// This is sent as a message when a control's state changes to enable other programs to track a control's current status.
/// Value changes are sent as UiControlValue messages only, but will convert to UiControlState messages via a filter that's
/// installed by default.
///
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlState {
    /// Whether or not the control is rendered
    Visibility(UiControlVisibility),

    /// Whether or not the control is interactable
    Interactability(UiControlInteractablity),

    /// The visible area of the control
    VisibleArea(UiControlVisibleArea),

    /// The value assigned to the control
    Value(UiControlValue),
}

///
/// The visibility of a control
///
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlVisibility {
    /// Control is displayed as normal
    Visible,

    /// Control is displayed in a disabled state
    Disabled,

    /// Control retains its size but does not display any content
    Invisible,

    /// Control sets its size to 0 and does not display any content
    Hidden,
}

///
/// The visible area of the control, used for controls that might be scrolled or clipped
///
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlVisibleArea {
    /// The control should render everything (this is the default)
    All,

    /// The control doesn't need to render anything as it's not visible any more
    None,

    /// Only the specified portion of the control is visible
    ///
    /// Coordinate scheme is the same as supplied to UiControl::FinishLayout
    Clipped(UiRect),
}

///
/// The interactability of a control
///
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlInteractablity {
    /// The user can see the value, select anything selectable and change the value
    Editable,

    /// The user can interact with the control provided they don't change the value (eg, select text)
    Interactive,

    /// The user cannot interact with the control
    Disabled,
}

///
/// The value assigned to a control
///
/// Controls generally have a specific type of data they can display (eg, text boxes can display strings). When they're
/// assigned a value that they can't display, they use a default value instead.
///
/// Sent as a message when a control's value changes
///
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlValue {
    /// Control has no value
    Nothing,

    /// Value is unknown for the given reason
    Unknown(Cow<'static, str>),

    /// A checkbox control has some of its
    PartiallyChecked,

    /// Control is checked or unchecked
    Checked(bool),

    /// Control has a text value
    Text(Cow<'static, str>),

    /// Control has an integer numeric value
    Integer(i64),

    /// Control has a floating-point numeric value
    Float(f64),
}

impl SceneMessage for UiControlState {
    fn message_type_name() -> String { "flo_ui::UiControlState".into() }

    fn initialise(context: &mut impl InitialisationContext) {
        // Control state updates are ignored by default unless connected
        context.connect_programs((), StreamTarget::None, StreamId::with_message_type::<UiControlState>()).unwrap();

        // Convert values to the state type so programs that only deal with state can receive value updates
        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<UiControlValue, UiControlState>()),
            (),
            StreamId::with_message_type::<UiControlValue>(),
        ).unwrap();
    }
}

impl SceneMessage for UiControlValue {
    fn message_type_name() -> String { "flo_ui::UiControlValue".into() }
}

impl From<UiControlValue> for UiControlState {
    #[inline]
    fn from(value: UiControlValue) -> Self {
        UiControlState::Value(value)
    }
}
