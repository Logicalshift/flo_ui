use flo_scene::*;
use flo_ui::ui_ext::*;
use flo_ui::util::*;
use flo_ui::draw::*;
use flo_ui::canvas::*;
use flo_ui::dialog::pie::*;
use flo_ui::subprograms::*;
use flo_ui::messages::*;

use futures::prelude::*;

use std::sync::*;

fn main() {
    with_2d_graphics(|| {
        // Create a window scene
        let window = create_window_scene(WindowProperties::new("Pie dialog"));

        // Start the UI subprograms (this starts the focus program that routes events to the dialog)
        window.start_ui();

        // Run a pie dialog subprogram
        let pie_program = SubProgramId::new();
        let pie         = PieDialogProgram::new(UiPoint(500.0, 500.0), 30.0, NamespaceId::new(), LayerId(0))
            .with_inner_radius(64.0)
            .with_outer_radius(300.0)
            .with_title("Pie dialog");

        let pie_w = pie.width();
        let pie_h = pie.height();

        window.add_subprogram(pie_program, move |input, context| { pie.run(input, context) }, 1);

        // Run a subprogram that renders 'Hello, world' to the pie dialog
        window.add_subprogram(SubProgramId::new(), |_input: InputStream<()>, context| async move {
            // Set up the canvas
            context.draw(|gc| async move {
                // Clear the canvas
                gc.clear_canvas(Color::Rgba(0.9, 1.0, 1.0, 1.0));

                // Define the coordinate scheme
                gc.canvas_height(1000.0);
                gc.center_region(0.0, 0.0, 1000.0, 1000.0);

                // Usually subprograms render to their own layers/namespaces so they don't interfere with one another. We'll use layer 0 because we're the only program.
                gc.layer(LayerId(0));
                gc.clear_layer();

                // Draw a center circle for the pie dialog program
                gc.new_path();
                gc.circle(500.0, 500.0, 18.0);
                gc.fill_color(Color::Rgba(0.5, 0.8, 1.0, 1.0));
                gc.fill();
            }.boxed()).await;

            // Draw to the pie
            let mut pie         = context.send(pie_program).unwrap();
            let mut pie_drawing = vec![];

            // Draw a rectangle inset into the dialog
            pie_drawing.new_path();
            pie_drawing.rect((-pie_w/2.0+4.0) as _, 16.0, (pie_w/2.0-4.0) as _, 236.0-4.0);
            pie_drawing.stroke_color(Color::Rgba(0.6, 0.6, 0.6, 1.0));
            pie_drawing.line_width_pixels(1.0);
            pie_drawing.stroke();

            // Write out 'hello world' in the pie diagram
            pie_drawing.declare_font(FontId(1), FontSpec::system_ui_font());
            pie_drawing.set_font_size(FontId(1), 18.0);

            // Draw some centered text
            let mut y = 120.0;

            while y < pie_h-18.0 {
                pie_drawing.fill_color(Color::Rgba(0.0, 0.0, 0.6, 1.0));
                pie_drawing.begin_line_layout(0.0, y as _, TextAlignment::Center);
                pie_drawing.layout_text(FontId(1), "Pie dialog".to_string());
                pie_drawing.draw_text_layout();

                y += 24.0;
            }

            pie_drawing.fill_color(Color::Rgba(0.0, 0.0, 0.6, 1.0));
            pie_drawing.begin_line_layout(0.0, 75.0, TextAlignment::Center);
            pie_drawing.layout_text(FontId(1), "This is some long text that should get clipped when it goes outside the slice".to_string());
            pie_drawing.draw_text_layout();

            pie.send(PieDialog::Draw(Arc::new(pie_drawing))).await.ok();
        }, 1);

        // Run a subprogram that closes the pie dialog if you right-click on the window
        window.connect_programs((),
            StreamTarget::Filtered(FilterHandle::for_filter(|draw_events| draw_events.map(|evt| Focus::Event(evt))), subprogram_focus()),
            StreamId::with_message_type::<DrawEvent>()).unwrap();

        window.add_subprogram(SubProgramId::new(), move |input, context| async move {
            // Set ourselves as the main canvas
            context.send_message(Focus::SetCanvas(context.current_program_id().unwrap())).await.unwrap();

            let mut input = input;
            while let Some(evt) = input.next().await {
                match evt {
                    FocusPointerEvent::Pointer(_, PointerAction::ButtonUp, _, state) => {
                        // If the user clicks the right mouse anywhere, close the pie dialog
                        if state.buttons.contains(&Button::Right) {
                            let mut pie = context.send(pie_program).unwrap();
                            pie.send(PieDialog::Close).await.ok();
                        }
                    }

                    _ => { }
                }
            }
        }, 20);
    });
}
