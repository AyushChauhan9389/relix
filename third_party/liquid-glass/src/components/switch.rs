//! Flip: the gallery's `GlassSwitch`, now a thin wrapper over the line-by-line port,
//! [`Switch`](crate::controls::Switch), without its label.

use freya::prelude::*;

use crate::controls::Switch;

/// On/off switch: the white knob swells into a clear lens 1.55× its size as it crosses the track,
/// then settles back into a pill on the other side.
#[derive(Clone, PartialEq)]
pub struct GlassSwitch {
    value: WritableSetter<bool>,
    key: DiffKey,
}

impl GlassSwitch {
    pub fn new(value: impl Into<WritableSetter<bool>>) -> Self {
        Self { value: value.into(), key: DiffKey::None }
    }
}

impl KeyExt for GlassSwitch {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassSwitch {
    fn render(&self) -> impl IntoElement {
        let mut value = self.value.clone();
        Switch::new().label("").checked(*self.value.read()).on_change(move |on| value.set(on))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
