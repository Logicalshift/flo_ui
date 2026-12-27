/// Describes the messages that can be sent to the UI subprograms
pub mod subprograms;

/// Common utilties, like a way to describe paths used by the user interface
pub mod util;

/// Provides rendering support for rich text ropes
pub mod rich_text;

/// The Focus subprogram handles directing mouse and keyboard input to the appropriate owning subprogram
pub mod focus;

/// The Dialog subprogram displays dialogs that the user can interact with in various ways
pub mod dialog;

/// Provides structures that define the common controls
pub mod control_definitions;

/// Implementations of the controls for the main focus program/flo_draw
pub mod controls;

/// The UiExt trait starts up the UI subprograms in a scene
pub mod ui_ext;

pub use ui_ext::*;

/// The messages that can be sent to the scene
pub use flo_ui_messages::prelude as messages;

/// flo_draw provides basic window rendering and event handling
pub use flo_draw            as draw;

/// flo_canvas provides 2D rendering instructions and transformations (including things like text layout)
///
/// It provides layering and namespaces, which can be used to share a single 2D canvas amongst many
/// subprograms with minimal coupling.
pub use flo_draw::canvas    as canvas;

/// flo_scene is a runtime that divides software into 'subprograms' which communicate via messages
///
/// This is a way to build large programs out of small programs, and is used by this crate to 
/// route events and run things like dialogs 'in the background'. As well as providing a messaging
/// layer, it separates the connections between subprograms from the subprograms themselves, so
/// a subprogram can send, for instance, a drawing request without needing to know what precisely
/// will be handling it.
///
/// It's similar to the concepts of actors, or processes in a language like Erlang. It's not quite
/// either: it's core conceit is about isolating subprograms from the larger system, so they can be
/// focused on a single problem without needing to 'know' anything else about the environment they
/// find themselves in.
pub use flo_scene           as scene;

/// flo_binding is a reactive data binding library
pub use flo_binding         as binding;

/// flo_scene_binding provides flo_scene subprograms that react to changes to flo_binding bindings
pub use flo_scene_binding   as scene_binding;

/// flo_render_software can be used to render flo_canvas instructions offscreen
pub use flo_render_software as render2d;

/// flo_curves is a comprehensive bezier curve and path handling library
pub use flo_curves          as curves;

/// flo_rope provides the rope data structure used by the rich text system
///
/// The rich text messages and layout are built on top of flo_rope's attributed ropes, so this
/// re-export provides the `Rope`/`RopeMut` traits and `RopeAction` type for working with them.
pub use flo_rope            as rope;
