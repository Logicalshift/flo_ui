use crate::control_definitions::*;

use flo_ui_messages::prelude::*;
use flo_scene::*;

use serde::*;

///
/// Messages for the empty control
///
#[derive(Clone, Serialize, Deserialize)]
enum Empty {
    /// Bounds have changed
    ChangeBounds((f64, f64, f64, f64)),

    /// General control message
    UiControl(UiControl),
}

///
/// An empty control: just has a size and renders nothing
///
pub async fn control_empty(input: InputStream<Empty>, context: SceneContext, size: impl Into<BindingOrValue<UiSize>>) {

}

impl SceneMessage for Empty {
    fn message_type_name() -> String {
        "flo_ui::controls::Empty".into()
    }

    fn initialise(context: &mut impl InitialisationContext) {
        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<UiControl, Empty>()),
            (),
            StreamId::with_message_type::<Empty>());
    }
}

impl From<UiControl> for Empty {
    #[inline]
    fn from(value: UiControl) -> Self {
        Empty::UiControl(value)
    }
}