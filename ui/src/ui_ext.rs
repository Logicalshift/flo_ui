use crate::focus::*;

use flo_ui_messages::focus::*;
use flo_scene::*;

use std::sync::*;

///
/// Extension trait that provides a way to start up the standard flo_ui subprograms in a scene
///
pub trait UiExt {
    ///
    /// Creates a new scene with the standard UI subprograms already running
    ///
    fn with_ui() -> Arc<Scene>;

    ///
    /// Starts the UI subprograms running in this scene
    ///
    /// This is currently just the Focus subprogram, which handles routing pointer and keyboard
    /// events to the various controls in the scene.
    ///
    fn start_ui(&self);
}

impl UiExt for Scene {
    fn with_ui() -> Arc<Scene> {
        let scene = Arc::new(Scene::default());
        scene.start_ui();
        scene
    }

    fn start_ui(&self) {
        // Start the focus subprogram (the Focus messages declare how it's connected, but the
        // implementation of the subprogram has to be started here)
        self.add_subprogram(subprogram_focus(), focus, 20);
    }
}
