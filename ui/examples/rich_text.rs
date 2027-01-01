use flo_ui::util::*;
use flo_ui::draw::*;
use flo_ui::canvas::*;
use flo_ui::scene::*;
use flo_ui::rich_text::*;
use flo_ui::messages::*;
use flo_ui::rope::RopeMut;

use futures::prelude::*;

use std::sync::*;

fn main() {
    with_2d_graphics(|| {
        // Create a window scene
        let window = create_window_scene(WindowProperties::new("Rich text"));

        // The font cache is shared between the layout caches, and the fonts it loads are placed in their own
        // namespace (so the text doesn't interfere with other programs drawing to the same window)
        let namespace  = NamespaceId::new();
        let fonts      = Arc::new(Mutex::new(RichTextFontCache::new(namespace)));

        // The fonts used by the demo text (the system UI font, in normal and bold weights)
        let base_font  = FontSpec::system_ui_font();
        let bold_font  = base_font.clone().with_bold_weight();

        // The attributes used by the demo text
        let base_attr      = RichTextAttribute { font: Arc::new(base_font.clone()), color: Arc::new(Color::Rgba(0.15, 0.15, 0.15, 1.0)), line_layout: Arc::new(LineLayout::default()), ..Default::default() };
        let bold_attr      = RichTextAttribute { font: Arc::new(bold_font),         color: Arc::new(Color::Rgba(0.0, 0.0, 0.6, 1.0)),    line_layout: Arc::new(LineLayout::default()), ..Default::default() };
        let accent_attr    = RichTextAttribute { font: Arc::new(base_font.clone()), color: Arc::new(Color::Rgba(0.6, 0.0, 0.0, 1.0)),    line_layout: Arc::new(LineLayout::default()), ..Default::default() };
        let center_attr    = RichTextAttribute { font: Arc::new(base_font),         color: Arc::new(Color::Rgba(0.0, 0.4, 0.0, 1.0)),    line_layout: Arc::new(LineLayout { text_alignment: TextAlignment::Center }), ..Default::default() };

        // Build the ropes for the heading and the body
        let heading = build_rope(vec![
            ("Rich text layout".to_string(), bold_attr.clone()),
        ]);

        let body = build_rope(vec![
            ("The layout cache stores the glyphs for an attributed rope, so the text doesn't need to be laid out again every frame. ".to_string(), base_attr.clone()),
            ("Bold".to_string(),             bold_attr.clone()),
            (" and ".to_string(),            base_attr.clone()),
            ("coloured".to_string(),         accent_attr.clone()),
            (" runs can appear anywhere in the rope, and the text wraps at the width we request. ".to_string(), base_attr.clone()),
            ("\n".to_string(),               base_attr.clone()),
            ("This paragraph is centre-aligned, using the line layout from the attributes at the start of the line.".to_string(), center_attr.clone()),
        ]);

        // Lay out the heading and the body (they share the font cache, so the fonts are only loaded once)
        let mut heading_layout = RichTextLayoutCache::new(Arc::clone(&fonts));
        heading_layout.layout(&heading, 800.0, 36.0);

        let mut body_layout = RichTextLayoutCache::new(Arc::clone(&fonts));
        body_layout.layout(&body, 500.0, 20.0);

        // Run a subprogram that renders the laid out text to the window
        window.add_subprogram(SubProgramId::new(), move |_input: InputStream<()>, context| async move {
            context.draw(|gc| async move {
                // Clear the canvas
                gc.clear_canvas(Color::Rgba(0.9, 1.0, 1.0, 1.0));

                // Define the coordinate scheme
                gc.canvas_height(1000.0);
                gc.center_region(0.0, 0.0, 1000.0, 1000.0);

                // The layout cache draws its text into the font cache's namespace, so select that namespace
                // before choosing a layer (layers are associated with namespaces)
                gc.namespace(namespace);

                // Usually subprograms render to their own layers/namespaces so they don't interfere with one another. We'll use layer 0 because we're the only program.
                gc.layer(LayerId(0));
                gc.clear_layer();

                // Apply the font setup before the text. This is kept separate from the glyph drawing so that
                // several sessions that share the same font cache can each make sure the fonts they need are
                // defined before their own text is rendered (taking the setup consumes it, so the caller is
                // responsible for rendering it next)
                let font_setup = fonts.lock().unwrap().take_pending_setup();
                gc.draw_list(font_setup);

                // Append the drawing instructions for the heading and the body, and draw them. The region is
                // given in the layout's own coordinates (the top of the layout is 0 and lines run downwards), and
                // only the vertical axis is used to cull the lines that fall outside it. Each layout is short
                // enough to fit on screen, so the regions cover the whole of each layout; for a long layout that
                // scrolls, the region would be the visible part of the layout. Following the UiRect convention,
                // the region's origin is its bottom edge (eg, UiPoint(0.0, -scroll_offset - viewport_height) with
                // the height of the viewport).
                let mut drawing = vec![];
                heading_layout.draw(&mut drawing, UiPoint(100.0, 920.0), Some(UiRect::new(UiPoint(0.0, -40.0), UiSize(1000.0, 40.0))));
                body_layout.draw(&mut drawing, UiPoint(100.0, 850.0), Some(UiRect::new(UiPoint(0.0, -200.0), UiSize(1000.0, 200.0))));
                gc.draw_list(drawing);
            }.boxed()).await;
        }, 1);
    });
}

///
/// Builds a rich text rope from a list of (text, attribute) segments
///
fn build_rope(segments: Vec<(String, RichTextAttribute)>) -> RichText {
    // Concatenate the text, working out the range of cells that each segment covers
    let mut text           = String::new();
    let segment_ranges = segments.into_iter()
        .map(|(segment, attr)| {
            let range  = text.len()..(text.len() + segment.len());
            text.push_str(&segment);
            (range, attr)
        })
        .collect::<Vec<_>>();

    // Create the rope and set the attributes for each segment
    let mut rope = RichText::from(text.into_bytes());
    for (range, attr) in segment_ranges {
        rope.set_attributes(range, attr);
    }

    rope
}