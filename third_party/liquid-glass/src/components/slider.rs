//! Slide: the gallery's `GlassSlider`, now a thin wrapper over the line-by-line port,
//! [`RangeSlider`](crate::controls::RangeSlider), without its label, value or icons.

use freya::prelude::*;

use crate::controls::RangeSlider;

/// Range slider (0..=100): its white pill opens into a wide clear lens that bends the track while
/// it is held. `width` is the track's.
#[derive(Clone, PartialEq)]
pub struct GlassSlider {
    value: f64,
    on_moved: EventHandler<f64>,
    width: f32,
    key: DiffKey,
}

impl GlassSlider {
    pub fn new(on_moved: impl Into<EventHandler<f64>>) -> Self {
        Self { value: 0., on_moved: on_moved.into(), width: 280., key: DiffKey::None }
    }

    pub fn value(mut self, value: f64) -> Self {
        self.value = value.clamp(0., 100.);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
}

impl KeyExt for GlassSlider {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassSlider {
    fn render(&self) -> impl IntoElement {
        RangeSlider::new()
            .label("")
            .show_value(false)
            .value(self.value)
            .on_change(self.on_moved.clone())
            .width(self.width)
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
