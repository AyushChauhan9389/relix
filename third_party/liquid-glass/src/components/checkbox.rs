//! Tick: the gallery's `GlassCheckbox`, now a thin wrapper over the line-by-line port,
//! [`Checkbox`](crate::controls::Checkbox).

use freya::prelude::*;

use super::shared::key_of;
use crate::controls::{
    Checkbox,
    CheckboxShape,
};

/// Checkbox under a cap of clear glass that swells when pressed.
#[derive(Clone, PartialEq)]
pub struct GlassCheckbox {
    value: WritableSetter<bool>,
    label: String,
    circle: bool,
    key: DiffKey,
}

impl GlassCheckbox {
    pub fn new(value: impl Into<WritableSetter<bool>>, label: impl Into<String>) -> Self {
        Self { value: value.into(), label: label.into(), circle: false, key: DiffKey::None }
    }

    pub fn circle(mut self) -> Self {
        self.circle = true;
        self
    }
}

impl KeyExt for GlassCheckbox {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassCheckbox {
    fn render(&self) -> impl IntoElement {
        let mut value = self.value.clone();
        Checkbox::new()
            .label(self.label.clone())
            .shape(if self.circle { CheckboxShape::Circle } else { CheckboxShape::Rounded })
            .checked(*self.value.read())
            .on_change(move |on| value.set(on))
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
