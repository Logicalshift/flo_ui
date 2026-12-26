use serde::*;

use std::borrow::*;

///
/// Values that can be used to represent the various parts of the state of a control
///
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiControlState {
    /// Whether or not the control is rendered
    Visibility(UiControlVisibility),

    /// Whether or not the control is interactable
    Interactability(UiControlInteractablity),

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
