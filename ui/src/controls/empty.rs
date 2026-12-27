use crate::control_definitions::*;

use flo_binding::*;
use flo_ui_messages::prelude::*;
use flo_scene::*;
use flo_scene::programs::*;
use flo_scene_binding::*;

use futures::prelude::*;

use serde::*;

///
/// Messages for the empty control
///
#[derive(Clone, Serialize, Deserialize)]
pub enum Empty {
    /// Bounds have changed
    ChangeBounds(UiSize),

    /// General control message
    UiControl(UiControl),
}

///
/// An empty control: just has a size and renders nothing
///
/// The size can either be a constant value or a binding: when it's a binding, a binding program is
/// used to track updates to the size and notify the control whenever it changes.
///
pub async fn control_empty(input: InputStream<Empty>, context: SceneContext, size: impl Into<BindingOrValue<UiSize>>) {
    let size            = size.into();
    let our_program_id  = context.current_program_id().unwrap();

    // The current size of the control (updated whenever a ChangeBounds message arrives)
    let mut current_size    = size.get();

    // Whether the control is currently hidden (set via UiControlState updates)
    let mut hidden          = false;

    // We only tell the layout program about our state once it has introduced itself with StartLayout
    let mut layout_started  = false;

    // If the size is a binding, run a binding program to track updates to it
    if let BindingOrValue::Binding(binding) = &size {
        let binding     = binding.clone();
        let control_id  = our_program_id;

        // Start a child program that sends us a ChangeBounds message any time the binding changes.
        // The binding program waits for the scene to become idle before performing the action, so
        // we only get notified once the binding has stabilised.
        context.send_message(SceneControl::start_child_program(SubProgramId::new(), our_program_id, move |input: InputStream<BindingProgram>, context| async move {
            let action = BindingAction::new(move |new_size: UiSize, context| async move {
                if let Ok(mut control) = context.send(control_id) {
                    control.send(Empty::ChangeBounds(new_size)).await.ok();
                }
            });

            binding_program(input, context, binding, action).await;
        }, 1)).await.ok();
    }

    // Process messages from the layout program and the control's owner
    let mut input = input;
    while let Some(msg) = input.next().await {
        match msg {
            Empty::ChangeBounds(new_size) => {
                // Only update if the size has actually changed (the binding program may notify us of the
                // current value even if we already know about it)
                if new_size != current_size {
                    current_size = new_size;

                    // Tell the layout program about the new size if we've already started layout and aren't hidden
                    if layout_started && !hidden {
                        context.send_message(UiControlLayout::MinimumSize(our_program_id, current_size)).await.ok();
                    }
                }
            }

            Empty::UiControl(UiControl::StartLayout(_)) => {
                // The layout program has introduced itself: tell it our current state
                layout_started = true;

                if hidden {
                    // We're hidden, so keep telling the layout program that we want to be hidden
                    context.send_message(UiControlLayout::Hidden(our_program_id)).await.ok();
                } else {
                    context.send_message(UiControlLayout::MinimumSize(our_program_id, current_size)).await.ok();
                }
            }

            Empty::UiControl(UiControl::FinishLayout(_)) => {
                // The empty control doesn't render anything, so there's nothing to do when the layout is finalised
            }

            Empty::UiControl(UiControl::UpdateState(states)) => {
                // Check for updates to the visibility of the control
                for state in states {
                    if let UiControlState::Visibility(visibility) = state {
                        let was_hidden = hidden;
                        hidden = matches!(visibility, UiControlVisibility::Hidden);

                        if hidden {
                            // Tell the layout program that we want to be hidden
                            context.send_message(UiControlLayout::Hidden(our_program_id)).await.ok();
                        } else if was_hidden && layout_started {
                            // We've been unhidden: tell the layout program our size so it can lay us out again
                            context.send_message(UiControlLayout::MinimumSize(our_program_id, current_size)).await.ok();
                        }
                    }
                }
            }

            Empty::UiControl(UiControl::Event(_)) => {
                // The empty control doesn't respond to events
            }
        }
    }
}

impl SceneMessage for Empty {
    fn message_type_name() -> String {
        "flo_ui::controls::Empty".into()
    }

    fn initialise(context: &mut impl InitialisationContext) {
        // UiControl messages sent to the scene are converted into Empty messages for the control
        context.connect_programs(
            StreamSource::Filtered(FilterHandle::conversion_filter::<UiControl, Empty>()),
            (),
            StreamId::with_message_type::<UiControl>()).unwrap();
    }
}

impl From<UiControl> for Empty {
    #[inline]
    fn from(value: UiControl) -> Self {
        Empty::UiControl(value)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    ///
    /// Message used to change the size binding in tests
    ///
    #[derive(Clone, Serialize, Deserialize)]
    struct SetSize(UiSize);

    impl SceneMessage for SetSize { }

    ///
    /// Checks that a message is a MinimumSize message for the given program and size
    ///
    fn expect_minimum_size(program: SubProgramId, size: UiSize) -> impl Fn(UiControlLayout) -> Result<(), String> {
        move |msg| match msg {
            UiControlLayout::MinimumSize(actual_program, actual_size) if actual_program == program && actual_size == size => Ok(()),
            other => Err(format!("Expected MinimumSize({:?}, {:?}), got {:?}", program, size, other)),
        }
    }

    ///
    /// Checks that a message is a Hidden message for the given program
    ///
    fn expect_hidden(program: SubProgramId) -> impl Fn(UiControlLayout) -> Result<(), String> {
        move |msg| match msg {
            UiControlLayout::Hidden(actual_program) if actual_program == program => Ok(()),
            other => Err(format!("Expected Hidden({:?}), got {:?}", program, other)),
        }
    }

    #[test]
    fn empty_control_reports_its_size() {
        let control_program = SubProgramId::called("empty_control");
        let scene           = Scene::default();

        // Start an empty control with a constant size
        scene.add_subprogram(control_program, move |input, context| control_empty(input, context, UiSize(100.0, 50.0)), 10);

        TestBuilder::new()
            .send_message_to_target(control_program, UiControl::StartLayout(LayoutArea::Unbounded))
            .expect_message(expect_minimum_size(control_program, UiSize(100.0, 50.0)))
            .run_in_scene(&scene, SubProgramId::new());
    }

    #[test]
    fn empty_control_tracks_binding_updates() {
        let control_program = SubProgramId::called("empty_control");
        let setter_program  = SubProgramId::called("size_setter");
        let scene           = Scene::default();

        // Create a binding for the size, and a program that can change it
        let size_binding    = bind(UiSize(100.0, 50.0));
        let setter_binding  = size_binding.clone();
        scene.add_subprogram(setter_program, move |mut input: InputStream<SetSize>, _context| async move {
            while let Some(SetSize(new_size)) = input.next().await {
                setter_binding.set(new_size);
            }
        }, 10);

        scene.add_subprogram(control_program, move |input, context| control_empty(input, context, size_binding), 10);

        TestBuilder::new()
            .send_message_to_target(control_program, UiControl::StartLayout(LayoutArea::Unbounded))
            .expect_message(expect_minimum_size(control_program, UiSize(100.0, 50.0)))

            // Change the size: the control should report the new minimum size once the scene is idle
            .send_message_to_target(setter_program, SetSize(UiSize(200.0, 100.0)))
            .expect_message(expect_minimum_size(control_program, UiSize(200.0, 100.0)))
            .run_in_scene(&scene, SubProgramId::new());
    }

    #[test]
    fn empty_control_tracks_hidden_state() {
        let control_program = SubProgramId::called("empty_control");
        let scene           = Scene::default();

        scene.add_subprogram(control_program, move |input, context| control_empty(input, context, UiSize(100.0, 50.0)), 10);

        TestBuilder::new()
            // Hide the control before it has been laid out
            .send_message_to_target(control_program, UiControl::UpdateState(vec![UiControlState::Visibility(UiControlVisibility::Hidden)]))
            .expect_message(expect_hidden(control_program))

            // A new layout request should still report that the control is hidden
            .send_message_to_target(control_program, UiControl::StartLayout(LayoutArea::Unbounded))
            .expect_message(expect_hidden(control_program))

            // Unhiding the control should report its size to the layout program
            .send_message_to_target(control_program, UiControl::UpdateState(vec![UiControlState::Visibility(UiControlVisibility::Visible)]))
            .expect_message(expect_minimum_size(control_program, UiSize(100.0, 50.0)))
            .run_in_scene(&scene, SubProgramId::new());
    }
}