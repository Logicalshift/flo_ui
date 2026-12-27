use crate::control_definitions::*;

use flo_scene::*;

///
/// Control representing a basic container layout: this performs layout for a single control (and is itself a control that
/// receives layout instructions from another place)
///
pub struct Container {
    /// The control that this container will use
    control: BindingOrValue<SubProgramId>,

    /// The margin to inset the control by (left, top, right, bottom)
    border: BindingOrValue<(f64, f64, f64, f64)>
}

impl Container {
    ///
    /// Creates a definition for a basic layout container. This container will perform layout for the supplied control program.
    ///
    pub fn for_control(control_program: impl Into<BindingOrValue<SubProgramId>>) -> Self {
        Self {
            control:    control_program.into(),
            border:     (0.0, 0.0, 0.0, 0.0).into(),
        }
    }

    ///
    /// Adds a border binding to this container control
    ///
    #[inline]
    pub fn with_border(mut self, border: impl Into<BindingOrValue<(f64, f64, f64, f64)>>) -> Self {
        self.border = border.into();

        self
    }

    /// The control that this container will use
    #[inline] pub fn control(&self) -> &BindingOrValue<SubProgramId>            { &self.control }

    /// The margin to inset the control by (left, top, right, bottom)
    #[inline] pub fn border(&self)  -> &BindingOrValue<(f64, f64, f64, f64)>    { &self.border }
}
