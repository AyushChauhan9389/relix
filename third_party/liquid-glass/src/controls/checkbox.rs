//! Tick: controls/Checkbox.tsx (with its `useGlassCap`), line by line.
//!
//! The web takes its role, keyboard and form input from UI SDK's checkbox: a click or Space
//! toggles it, and so does a press on its label.

use std::{
    cell::RefCell,
    rc::Rc,
};

use freya::prelude::*;

use super::{
    NEUTRAL_500,
    draw::{
        Backdrop,
        Cap,
        scale_optics,
    },
    focus_ring,
    physics::{
        GlassOptics,
        LensState,
        PRESS,
        SLIDER_OPTICS,
        Spring,
        pressed_lens,
        saturate,
        step_spring,
    },
    range_slider::is_press_key,
    runtime::{
        Frame,
        GlassCanvas,
        LensAt,
        Layers,
        Lights,
    },
    text_color,
    tokens::{
        GlassTheme,
        glass_tokens,
    },
    use_synced,
};
use crate::engine::{
    Sim,
    use_sim,
};

// A 100-unit glass cap over a recessed box.
const BOX: f32 = 100.;
const MARGIN_X: f32 = 40.;
const MARGIN_TOP: f32 = 40.;
const MARGIN_BOTTOM: f32 = 120.;
// The cap overhangs the box and bends it at rest too, so the glass always reads as glass.
const CAP: f32 = 1.2;
const REST_BEND: f32 = 0.55;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CheckboxSize {
    Sm,
    #[default]
    Md,
    Lg,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CheckboxShape {
    #[default]
    Rounded,
    Circle,
}

/// `Checkbox`: `Checkbox::new().label("Remember this device").checked(true).on_change(...)`.
#[derive(Clone, PartialEq)]
pub struct Checkbox {
    checked: bool,
    on_change: Option<EventHandler<bool>>,
    label: String,
    description: Option<String>,
    theme: GlassTheme,
    color: Option<Color>,
    shape: CheckboxShape,
    size: CheckboxSize,
    disabled: bool,
    /// Lens swell while pressed.
    swell: f32,
    surface: Option<Color>,
    key: DiffKey,
}

impl Default for Checkbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Checkbox {
    pub fn new() -> Self {
        Self {
            checked: true,
            on_change: None,
            label: "Remember this device".into(),
            description: None,
            theme: GlassTheme::default(),
            color: None,
            shape: CheckboxShape::Rounded,
            size: CheckboxSize::Md,
            disabled: false,
            swell: 1.18,
            surface: None,
            key: DiffKey::None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    pub fn on_change(mut self, on_change: impl Into<EventHandler<bool>>) -> Self {
        self.on_change = Some(on_change.into());
        self
    }
    /// Empty: the box alone.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    pub fn theme(mut self, theme: GlassTheme) -> Self {
        self.theme = theme;
        self
    }
    /// Colour of the box while checked. Defaults to the kit's blue.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn shape(mut self, shape: CheckboxShape) -> Self {
        self.shape = shape;
        self
    }
    pub fn size(mut self, size: CheckboxSize) -> Self {
        self.size = size;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn swell(mut self, v: f32) -> Self {
        self.swell = v;
        self
    }
    /// What the glass sits on, where nothing is drawn (`--glass-surface`). Defaults to the theme's.
    pub fn surface(mut self, color: impl Into<Color>) -> Self {
        self.surface = Some(color.into());
        self
    }
}

impl KeyExt for Checkbox {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Inputs {
    on: bool,
    unit: f32,
    /// The box's corner radius in design units (`radius`).
    radius: f32,
    swell: f32,
}

#[derive(Clone, Copy)]
struct CapSim {
    i: Inputs,
    fill: Spring,
    press: Spring,
    pressed: bool,
    lights: Lights,
    over: bool,
}

fn step_cap(s: &mut CapSim, dt: f32) -> bool {
    let a = step_spring(&mut s.fill, if s.i.on { 1. } else { 0. }, 18., 1., dt);
    let b = step_spring(&mut s.press, if s.pressed { 1. } else { 0. }, PRESS.omega, PRESS.zeta, dt);
    let at = LensAt::of(&lens_of(s), s.i.unit, (-MARGIN_X * s.i.unit, -MARGIN_TOP * s.i.unit));
    let lit = s.lights.step(dt, at, s.over);
    a || b || lit
}

fn lens_of(s: &CapSim) -> LensState {
    let (radius, swell) = (s.i.radius, s.i.swell);
    let scaled = scale_optics(&SLIDER_OPTICS, (BOX * CAP * swell) / 120.);
    let o = GlassOptics { rest_refraction: scaled.refraction * REST_BEND, corner_radius: radius * CAP * swell, ..scaled };
    let mut lens = pressed_lens(s.press.x, (BOX * CAP, BOX * CAP), (BOX * CAP * swell, BOX * CAP * swell), 0., &o);
    lens.radius = radius * (lens.hy / (BOX / 2.));
    LensState { x: MARGIN_X + BOX / 2., y: MARGIN_TOP + BOX / 2., ..lens }
}

impl Component for Checkbox {
    fn render(&self) -> impl IntoElement {
        let mut on = use_synced(self.checked);
        let mut host = use_state(Area::default);
        let layers = use_hook(|| Rc::new(RefCell::new(Layers::default())));
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);

        let size = match self.size {
            CheckboxSize::Sm => 18.,
            CheckboxSize::Md => 22.,
            CheckboxSize::Lg => 28.,
        };
        let unit = size / BOX;
        let radius = if self.shape == CheckboxShape::Circle { BOX / 2. } else { 30. };
        let disabled = self.disabled;
        let inputs = Inputs { on: on(), unit, radius, swell: self.swell };
        let sim: Sim<CapSim> = use_sim(
            || CapSim {
                i: inputs,
                fill: Spring::at(if inputs.on { 1. } else { 0. }),
                press: Spring::at(0.),
                pressed: false,
                lights: Lights::default(),
                over: false,
            },
            step_cap,
        );
        let mut state = sim.state;
        if state.peek().i != inputs {
            state.write().i = inputs;
            sim.wake();
        }

        let on_change = self.on_change.clone();
        let toggle = move || {
            if disabled {
                return;
            }
            let next = !*on.peek();
            on.set(next);
            if let Some(f) = &on_change {
                f.call(next);
            }
        };
        let local = move |e: &Event<PointerEventData>| {
            let g = e.global_location();
            let a = host.peek();
            ((g.x - a.min_x() as f64) as f32, (g.y - a.min_y() as f64) as f32)
        };
        let origin = (-MARGIN_X * unit, -MARGIN_TOP * unit);
        let mut release = {
            let sim = sim.clone();
            move || {
                let s = *state.peek();
                if s.pressed || s.lights.beam.is_some() {
                    let mut s = state.write();
                    s.pressed = false;
                    s.lights.lift();
                    drop(s);
                    sim.wake();
                }
            }
        };

        let s = *state.read();
        let tokens = glass_tokens(self.theme);
        let lens = lens_of(&s);
        let at = LensAt::of(&lens, unit, origin);
        let hex = |h: u32| Color::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
        let (well, well_a) = tokens.well;
        let frame = Frame {
            width: (BOX + MARGIN_X * 2.) * unit,
            height: (BOX + MARGIN_TOP + MARGIN_BOTTOM) * unit,
            unit,
            bg: Backdrop::Cap(Cap {
                x: MARGIN_X * unit,
                y: MARGIN_TOP * unit,
                size,
                radius: (radius / BOX) * size,
                well: hex(well).with_af32(well_a),
                fill: saturate(s.fill.x),
                accent: self.color.unwrap_or(hex(tokens.accent)),
            }),
            lens,
            theme: self.theme,
            surface: self.surface,
            light: s.lights.uniform(at, unit, self.theme),
            light_dir: s.lights.dir,
            light_mix: s.lights.mix,
        };

        let control = rect()
            .width(Size::px(size))
            .height(Size::px(size))
            .a11y_id(a11y_id)
            .a11y_focusable(!disabled)
            .a11y_role(AccessibilityRole::CheckBox)
            .a11y_builder({
                let toggled = on();
                move |b| b.set_toggled(toggled.into())
            })
            .cursor(if disabled { CursorIcon::NotAllowed } else { CursorIcon::Pointer })
            .maybe(disabled, |r| r.opacity(0.4))
            .on_sized(move |e: Event<SizedEventData>| host.set_if_modified(e.area))
            .on_pointer_down({
                let sim = sim.clone();
                move |e: Event<PointerEventData>| {
                    if disabled || !e.is_primary() {
                        return;
                    }
                    a11y_id.request_focus();
                    let (x, y) = local(&e);
                    let mut s = state.write();
                    s.pressed = true;
                    s.lights.beam = Some((x, y));
                    s.over = true;
                    drop(s);
                    sim.wake();
                }
            })
            .on_capture_global_pointer_move({
                let sim = sim.clone();
                move |e: Event<PointerEventData>| {
                    let (x, y) = local(&e);
                    let s = *state.peek();
                    let at = LensAt::of(&lens_of(&s), s.i.unit, (-MARGIN_X * s.i.unit, -MARGIN_TOP * s.i.unit));
                    let mut next = s;
                    let mut changed = next.lights.point(x, y, at);
                    if next.lights.beam.is_some() {
                        let (hw, hh) = (host.peek().width(), host.peek().height());
                        next.lights.beam = Some((x, y));
                        next.over = (0. ..=hw).contains(&x) && (0. ..=hh).contains(&y);
                        changed = true;
                    }
                    if changed {
                        *state.write() = next;
                        sim.wake();
                    }
                }
            })
            .on_pointer_leave({
                let sim = sim.clone();
                move |_| {
                    if state.peek().pressed {
                        state.write().pressed = false;
                        sim.wake();
                    }
                }
            })
            .on_global_pointer_up(move |_| release())
            .on_press({
                let mut toggle = toggle.clone();
                move |_| toggle()
            })
            .on_key_down({
                let sim = sim.clone();
                let mut toggle = toggle.clone();
                move |e: Event<KeyboardEventData>| {
                    if disabled || !is_press_key(&e.key) {
                        return;
                    }
                    state.write().lights.key(true);
                    sim.wake();
                    // UI SDK's checkbox toggles on Space; Enter only lights it.
                    if matches!(&e.key, Key::Character(c) if c == " ") {
                        toggle();
                    }
                }
            })
            .on_key_up({
                let sim = sim.clone();
                move |e: Event<KeyboardEventData>| {
                    if is_press_key(&e.key) {
                        state.write().lights.key(false);
                        sim.wake();
                    }
                }
            })
            .child(GlassCanvas::wrap(
                frame,
                layers.clone(),
                rect()
                    .position(Position::new_absolute().left(origin.0).top(origin.1))
                    .width(Size::px(frame.width))
                    .height(Size::px(frame.height)),
            ))
            .maybe_child((focus() == Focus::Keyboard).then(|| {
                focus_ring(size, size, if self.shape == CheckboxShape::Circle { size / 2. } else { size * 0.3 }, 2.)
            }));

        // `items-start`, the label `min-height: box` and centred: one line sits centred on the box,
        // a taller label (with its description) starts at its top.
        rect()
            .horizontal()
            .cross_align(if self.description.is_none() { Alignment::center() } else { Alignment::start() })
            .spacing(12.)
            .child(control)
            .maybe_child((!self.label.is_empty()).then(|| {
                rect()
                    .layer(1)
                    .cursor(if disabled { CursorIcon::NotAllowed } else { CursorIcon::Pointer })
                    .on_press({
                        let mut toggle = toggle.clone();
                        move |_| {
                            a11y_id.request_focus();
                            toggle()
                        }
                    })
                    .child(
                        label()
                            .text(self.label.clone())
                            .font_size(13.)
                            .font_weight(FontWeight::MEDIUM)
                            .color(text_color(self.theme)),
                    )
                    .maybe_child(self.description.clone().map(|d| rect().font_size(12.).color(NEUTRAL_500).child(d)))
            }))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cap_overhangs_the_box_and_swells_when_pressed() {
        let mut s = CapSim {
            i: Inputs { on: true, unit: 0.22, radius: 30., swell: 1.18 },
            fill: Spring::at(0.),
            press: Spring::at(0.),
            pressed: false,
            lights: Lights::default(),
            over: false,
        };
        let rest = lens_of(&s);
        assert_eq!((rest.x, rest.y, rest.frost), (90., 90., 0.));
        assert!((rest.hx - 60.).abs() < 1e-4 && (rest.hy - 60.).abs() < 1e-4);
        // radius 30 at a 50-unit half box, scaled to the cap's 60.
        assert!((rest.radius - 36.).abs() < 1e-4);
        // Bent at rest too: 55% of the scaled refraction, times lerp(0.06, 1, clear = 1).
        let k = BOX * CAP * 1.18 / 120.;
        assert!((rest.refract - 37. * k * REST_BEND).abs() < 1e-4);
        s.pressed = true;
        while step_cap(&mut s, 1. / 60.) {}
        let held = lens_of(&s);
        assert!((held.hx - 60. * 1.18).abs() < 1e-4);
        assert_eq!(s.fill.x, 1.);
    }
}
