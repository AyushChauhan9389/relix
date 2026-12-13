//! Flip: controls/Switch.tsx, line by line.
//!
//! The web takes its role, keyboard and form input from UI SDK's switch; pointer presses toggle on
//! pointer up through the glass's own code (a tap, a drag past half way, or a flick), and Space,
//! Enter and a press on the label toggle it the way UI SDK does.

use std::{
    cell::RefCell,
    rc::Rc,
    time::Instant,
};

use freya::prelude::*;

use super::{
    NEUTRAL_500,
    draw::{
        Backdrop,
        Track,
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

// Design units: a 60-unit-tall track with a 51-unit frosted knob (iOS proportions).
const TRACK: (f32, f32) = (137., 60.);
const KNOB: (f32, f32) = (81., 51.);
const PAD: f32 = (TRACK.1 - KNOB.1) / 2.;
const MARGIN_X: f32 = 60.;
const MARGIN_TOP: f32 = 50.;
const MARGIN_BOTTOM: f32 = 130.;
const TRAVEL: f32 = TRACK.0 - KNOB.0 - PAD * 2.;
/// A flick: let go while the knob still moves at least `speed` px per ms (over the last `window`
/// ms), and it goes the way it was flicked.
const FLICK_SPEED: f32 = 0.11;
const FLICK_WINDOW: f32 = 80.;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SwitchSize {
    Sm,
    #[default]
    Md,
    Lg,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LabelSide {
    Left,
    #[default]
    Right,
}

/// `Switch`: `Switch::new(on_state).label("Notifications").description("Banners and sounds")`.
#[derive(Clone, PartialEq)]
pub struct Switch {
    checked: bool,
    on_change: Option<EventHandler<bool>>,
    label: String,
    description: Option<String>,
    theme: GlassTheme,
    color: Option<Color>,
    size: SwitchSize,
    label_side: LabelSide,
    disabled: bool,
    /// Pressed lens size relative to the resting knob.
    lens_scale: f32,
    refraction: f32,
    knob_bounce: f32,
    surface: Option<Color>,
    key: DiffKey,
}

impl Default for Switch {
    fn default() -> Self {
        Self::new()
    }
}

impl Switch {
    pub fn new() -> Self {
        Self {
            checked: false,
            on_change: None,
            label: "Notifications".into(),
            description: None,
            theme: GlassTheme::default(),
            color: None,
            size: SwitchSize::Md,
            label_side: LabelSide::Right,
            disabled: false,
            lens_scale: 1.55,
            refraction: 26.,
            knob_bounce: 0.3,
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
    /// Empty: the switch alone.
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
    /// Colour of the track while on. Defaults to the kit's blue.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn size(mut self, size: SwitchSize) -> Self {
        self.size = size;
        self
    }
    pub fn label_side(mut self, side: LabelSide) -> Self {
        self.label_side = side;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn lens_scale(mut self, v: f32) -> Self {
        self.lens_scale = v;
        self
    }
    pub fn refraction(mut self, v: f32) -> Self {
        self.refraction = v;
        self
    }
    pub fn knob_bounce(mut self, v: f32) -> Self {
        self.knob_bounce = v;
        self
    }
    /// What the glass sits on, where nothing is drawn (`--glass-surface`). Defaults to the theme's.
    pub fn surface(mut self, color: impl Into<Color>) -> Self {
        self.surface = Some(color.into());
        self
    }
}

impl KeyExt for Switch {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Inputs {
    on: bool,
    unit: f32,
    lens_scale: f32,
    refraction: f32,
    knob_bounce: f32,
}

#[derive(Clone, Copy)]
struct SwitchSim {
    i: Inputs,
    pos: Spring,
    press: Spring,
    pressed: bool,
    drag_pos: Option<f32>,
    lights: Lights,
    over: bool,
}

/// One pointer at a time, and where it has been lately: a flick toggles whatever the knob's place.
#[derive(Clone)]
struct Drag {
    start_x: f32,
    start_pos: f32,
    moved: bool,
    trail: Vec<(f32, Instant)>,
}

fn step_switch(s: &mut SwitchSim, dt: f32) -> bool {
    let target = s.drag_pos.unwrap_or(if s.i.on { 1. } else { 0. });
    // The knob swells into the clear lens while it crosses the track, then settles.
    let travelling = s.drag_pos.is_none() && (s.pos.x - target).abs() > 0.08;
    let a = if s.drag_pos.is_some() {
        step_spring(&mut s.pos, target, 40., 1., dt)
    } else {
        step_spring(&mut s.pos, target, 15., 1. - s.i.knob_bounce, dt)
    };
    let b = step_spring(&mut s.press, if s.pressed || travelling { 1. } else { 0. }, PRESS.omega, PRESS.zeta, dt);
    let at = LensAt::of(&lens_of(s), s.i.unit, (-MARGIN_X * s.i.unit, -MARGIN_TOP * s.i.unit));
    let lit = s.lights.step(dt, at, s.over);
    a || b || lit
}

fn lens_of(s: &SwitchSim) -> LensState {
    let k = (KNOB.1 * s.i.lens_scale) / 120.;
    let o = GlassOptics { refraction: s.i.refraction, corner_radius: 999., ..scale_optics(&SLIDER_OPTICS, k) };
    let lens = pressed_lens(s.press.x, KNOB, (KNOB.0 * s.i.lens_scale, KNOB.1 * s.i.lens_scale), 1., &o);
    LensState {
        x: MARGIN_X + PAD + KNOB.0 / 2. + s.pos.x * TRAVEL,
        y: MARGIN_TOP + TRACK.1 / 2.,
        // The resting knob stays a white pill in both themes.
        frost_center: Some(0xffffff),
        frost_edge: Some(0xe9ebef),
        ..lens
    }
}

/// Where a let-go leaves the switch: a tap toggles, a flick goes the way it was flicked, a drag
/// goes to the nearer side. `speed` in px per ms.
fn released(on: bool, moved: bool, speed: f32, drag_pos: Option<f32>) -> bool {
    if !moved {
        !on
    } else if speed.abs() >= FLICK_SPEED {
        speed > 0.
    } else {
        drag_pos.unwrap_or(0.) > 0.5
    }
}

impl Component for Switch {
    fn render(&self) -> impl IntoElement {
        let mut on = use_synced(self.checked);
        let mut host = use_state(Area::default);
        let mut drag = use_state(|| None::<Drag>);
        let layers = use_hook(|| Rc::new(RefCell::new(Layers::default())));
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);

        let unit = match self.size {
            SwitchSize::Sm => 22.,
            SwitchSize::Md => 28.,
            SwitchSize::Lg => 36.,
        } / TRACK.1;
        let (w, h) = (TRACK.0 * unit, TRACK.1 * unit);
        let disabled = self.disabled;
        let inputs = Inputs { on: on(), unit, lens_scale: self.lens_scale, refraction: self.refraction, knob_bounce: self.knob_bounce };
        let sim: Sim<SwitchSim> = use_sim(
            || SwitchSim {
                i: inputs,
                pos: Spring::at(if inputs.on { 1. } else { 0. }),
                press: Spring::at(0.),
                pressed: false,
                drag_pos: None,
                lights: Lights::default(),
                over: false,
            },
            step_switch,
        );
        let mut state = sim.state;
        if state.peek().i != inputs {
            state.write().i = inputs;
            sim.wake();
        }

        let on_change = self.on_change.clone();
        let set_on = move |next: bool| {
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

        let s = state.read().clone();
        let tokens = glass_tokens(self.theme);
        let lens = lens_of(&s);
        let at = LensAt::of(&lens, unit, origin);
        let hex = |h: u32| Color::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
        let frame = Frame {
            width: (TRACK.0 + MARGIN_X * 2.) * unit,
            height: (TRACK.1 + MARGIN_TOP + MARGIN_BOTTOM) * unit,
            unit,
            bg: Backdrop::Track(Track {
                x: MARGIN_X * unit,
                y: (MARGIN_TOP + TRACK.1 / 2.) * unit,
                length: w,
                height: h,
                fill_end: (MARGIN_X + TRACK.0) * unit,
                track: hex(tokens.track),
                accent: self.color.unwrap_or(hex(tokens.accent)),
                fill_opacity: saturate(s.pos.x),
            }),
            lens,
            theme: self.theme,
            surface: self.surface,
            light: s.lights.uniform(at, unit, self.theme),
            light_dir: s.lights.dir,
            light_mix: s.lights.mix,
        };

        let toggle_by_key = {
            let sim = sim.clone();
            let mut set_on = set_on.clone();
            move |e: Event<KeyboardEventData>| {
                if disabled || !is_press_key(&e.key) {
                    return;
                }
                state.write().lights.key(true);
                sim.wake();
                set_on(!*on.peek());
            }
        };

        let control = rect()
            .width(Size::px(w))
            .height(Size::px(h))
            .a11y_id(a11y_id)
            .a11y_focusable(!disabled)
            .a11y_role(AccessibilityRole::Switch)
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
                    if disabled || !e.is_primary() || drag.peek().is_some() {
                        return;
                    }
                    a11y_id.request_focus();
                    let (x, y) = local(&e);
                    let mut s = state.write();
                    s.pressed = true;
                    s.lights.beam = Some((x, y));
                    s.over = true;
                    drop(s);
                    drag.set(Some(Drag { start_x: x, start_pos: if *on.peek() { 1. } else { 0. }, moved: false, trail: vec![(x, Instant::now())] }));
                    sim.wake();
                }
            })
            .on_capture_global_pointer_move({
                let sim = sim.clone();
                move |e: Event<PointerEventData>| {
                    let (x, y) = local(&e);
                    let s = state.peek().clone();
                    let at = LensAt::of(&lens_of(&s), s.i.unit, (-MARGIN_X * s.i.unit, -MARGIN_TOP * s.i.unit));
                    let mut next = s;
                    let mut changed = next.lights.point(x, y, at);
                    if drag.peek().is_some() {
                        let now = Instant::now();
                        let mut dw = drag.write();
                        let d = dw.as_mut().unwrap();
                        d.trail.push((x, now));
                        while d.trail.len() > 2 && (now - d.trail[0].1).as_secs_f32() * 1000. > FLICK_WINDOW {
                            d.trail.remove(0);
                        }
                        let (hw, hh) = (host.peek().width(), host.peek().height());
                        next.lights.beam = Some((x, y));
                        next.over = (0. ..=hw).contains(&x) && (0. ..=hh).contains(&y);
                        changed = true;
                        let dx = x - d.start_x;
                        if d.moved || dx.abs() >= 3. {
                            d.moved = true;
                            next.drag_pos = Some(saturate(d.start_pos + dx / (TRAVEL * next.i.unit)));
                        }
                    }
                    if changed {
                        *state.write() = next;
                        sim.wake();
                    }
                }
            })
            .on_global_pointer_up({
                let sim = sim.clone();
                let mut set_on = set_on.clone();
                move |e: Event<PointerEventData>| {
                    let Some(d) = drag.peek().clone() else {
                        if state.peek().lights.beam.is_some() {
                            state.write().lights.lift();
                            sim.wake();
                        }
                        return;
                    };
                    drag.set(None);
                    let (x, _) = local(&e);
                    let mut s = state.write();
                    s.pressed = false;
                    s.lights.lift();
                    let (fx, ft) = d.trail[0];
                    let span = (Instant::now() - ft).as_secs_f32() * 1000.;
                    let speed = if span > 0. && span <= FLICK_WINDOW * 2. { (x - fx) / span } else { 0. };
                    let next = released(s.i.on, d.moved, speed, s.drag_pos);
                    s.drag_pos = None;
                    drop(s);
                    sim.wake();
                    set_on(next);
                }
            })
            .on_key_down(toggle_by_key)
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
            .maybe_child((focus() == Focus::Keyboard).then(|| focus_ring(w, h, 999., 2.)));

        if self.label.is_empty() {
            return control;
        }

        let label = rect()
            .layer(1)
            .cursor(if disabled { CursorIcon::NotAllowed } else { CursorIcon::Pointer })
            .on_press({
                let mut set_on = set_on.clone();
                move |_| {
                    if !disabled {
                        a11y_id.request_focus();
                        set_on(!*on.peek());
                    }
                }
            })
            .child(rect().font_size(13.).font_weight(FontWeight::MEDIUM).color(text_color(self.theme)).child(self.label.clone()))
            .maybe_child(self.description.clone().map(|d| rect().font_size(12.).color(NEUTRAL_500).child(d)));

        let row = rect().horizontal().cross_align(Alignment::center()).spacing(12.);
        match self.label_side {
            LabelSide::Right => row.child(control).child(label),
            LabelSide::Left => row.child(label).child(control),
        }
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flip_swells_the_knob_while_it_crosses() {
        let mut s = SwitchSim {
            i: Inputs { on: true, unit: 28. / 60., lens_scale: 1.55, refraction: 26., knob_bounce: 0.3 },
            pos: Spring::at(0.),
            press: Spring::at(0.),
            pressed: false,
            drag_pos: None,
            lights: Lights::default(),
            over: false,
        };
        let mut swell = 0f32;
        let mut frames = 0;
        while step_switch(&mut s, 1. / 60.) {
            swell = swell.max(s.press.x);
            frames += 1;
            assert!(frames < 600);
        }
        assert!(swell > 0.5, "{swell}");
        assert_eq!((s.pos.x, s.press.x), (1., 0.));
        let l = lens_of(&s);
        // At rest on the right: knob centre 60 + 4.5 + 40.5 + 47 units, frosted 81 × 51 pill.
        assert_eq!((l.x, l.y, l.hx, l.hy, l.frost), (152., 80., 40.5, 25.5, 1.));
    }

    #[test]
    fn a_let_go_goes_where_it_was_flicked_or_dragged() {
        assert!(released(false, false, 0., None));
        assert!(!released(true, false, 0., None));
        assert!(released(false, true, 0.2, Some(0.1)));
        assert!(!released(true, true, -0.2, Some(0.9)));
        assert!(released(false, true, 0.05, Some(0.6)));
        assert!(!released(true, true, 0.05, Some(0.4)));
    }
}
