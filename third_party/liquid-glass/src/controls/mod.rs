//! controls/: RangeSlider (slide), Switch (flip) and Checkbox (tick), with their own renderer
//! (controls/glass/*), ported line by line. They do not stand on the main glass engine: the web
//! keeps them on a WebGL2 renderer of their own, whose shader is kept statement for statement.

pub mod draw;
pub mod icon;
pub mod physics;
pub mod runtime;
pub mod tokens;
mod checkbox;
mod range_slider;
mod switch;

pub use checkbox::{
    Checkbox,
    CheckboxShape,
    CheckboxSize,
};
pub use icon::IconName;
pub use range_slider::{
    RangeSlider,
    SliderSize,
};
pub use switch::{
    LabelSide,
    Switch,
    SwitchSize,
};
pub use tokens::GlassTheme;

use std::{
    cell::Cell,
    rc::Rc,
};

use freya::prelude::*;

/// Tailwind's neutral-500 and neutral-900, the labels' colours.
pub(crate) const NEUTRAL_500: Color = Color::from_rgb(0x73, 0x73, 0x73);
pub(crate) const NEUTRAL_900: Color = Color::from_rgb(0x17, 0x17, 0x17);

/// A label's colour: `text-neutral-900 dark:text-white`.
pub(crate) fn text_color(theme: GlassTheme) -> Color {
    if theme == GlassTheme::Dark { Color::WHITE } else { NEUTRAL_900 }
}

/// shared.ts `useSyncedState`: local state that a control changes by itself, and that follows the
/// prop whenever the prop changes.
pub(crate) fn use_synced<T: Copy + PartialEq + 'static>(value: T) -> State<T> {
    let mut state = use_state(|| value);
    let seen = use_hook(|| Rc::new(Cell::new(value)));
    if seen.get() != value {
        seen.set(value);
        state.set(value);
    }
    state
}

/// `focus-visible:outline-2 outline-offset-{offset} outline-[#3291FF]` around a `w` × `h` box with
/// corner `radius`: an absolute ring drawn over it.
pub(crate) fn focus_ring(w: f32, h: f32, radius: f32, offset: f32) -> Rect {
    let o = offset + 2.;
    rect()
        .position(Position::new_absolute().left(-o).top(-o))
        .width(Size::px(w + o * 2.))
        .height(Size::px(h + o * 2.))
        .corner_radius(radius + o)
        .border(Border::new().width(2.).alignment(BorderAlignment::Inner).fill(Color::from_rgb(0x32, 0x91, 0xff)))
        .layer(2)
}
