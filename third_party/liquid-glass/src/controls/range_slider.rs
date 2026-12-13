//! Slide: controls/RangeSlider.tsx, line by line.
//!
//! The web takes keyboard steps, the label and the hidden form input from UI SDK's slider and
//! keeps the drag as the glass's own; here the drag is the same code, and the keys are UI SDK's
//! (arrows one step, Shift or Page Up/Down a tenth, Home/End the ends).

use std::{
    cell::RefCell,
    rc::Rc,
};

use freya::prelude::*;

use super::{
    NEUTRAL_500,
    focus_ring,
    icon::IconName,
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
    draw::{
        Backdrop,
        Track,
    },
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

// The hero slider's design units (params.ts / engine.ts).
const TRACK: f32 = 32.;
const LENS: (f32, f32) = (245., 120.);
const REST: (f32, f32) = (132., 68.);
const PRESS_LEAD: f32 = 22.;
const MARGIN_X: f32 = 80.;
const MARGIN_TOP: f32 = 80.;
const MARGIN_BOTTOM: f32 = 220.;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SliderSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

impl SliderSize {
    fn track_height(self) -> f32 {
        match self {
            Self::Sm => 8.,
            Self::Md => 12.,
            Self::Lg => 18.,
            Self::Xl => 26.,
        }
    }
}

/// `RangeSlider`: `RangeSlider::new().label("Brightness").value(40.).on_change(...)`.
#[derive(Clone, PartialEq)]
pub struct RangeSlider {
    value: f64,
    on_change: Option<EventHandler<f64>>,
    min: f64,
    max: f64,
    step: f64,
    label: String,
    theme: GlassTheme,
    color: Option<Color>,
    size: SliderSize,
    start_icon: Option<IconName>,
    end_icon: Option<IconName>,
    show_value: bool,
    /// At rest: 1 (default) = a flat white pill, 0 = clear glass. Held, it is always clear glass.
    rest_frost: f32,
    /// Size of the lens while held: 1 (default) is the full lens, down to 0.57, where it is no taller than the thumb at rest. Its optics shrink with it.
    lens_scale: f32,
    refraction: f32,
    dispersion: f32,
    rim_intensity: f32,
    magnification: f32,
    motion_stretch: f32,
    motion_smoothing: f32,
    press_speed: f32,
    press_bounce: f32,
    surface: Option<Color>,
    width: Option<f32>,
    key: DiffKey,
}

impl Default for RangeSlider {
    fn default() -> Self {
        Self::new()
    }
}

impl RangeSlider {
    pub fn new() -> Self {
        Self {
            value: 50.,
            on_change: None,
            min: 0.,
            max: 100.,
            step: 1.,
            label: "Volume".into(),
            theme: GlassTheme::default(),
            color: None,
            size: SliderSize::Md,
            start_icon: None,
            end_icon: None,
            show_value: true,
            rest_frost: 1.,
            lens_scale: 1.,
            refraction: 37.,
            dispersion: 0.12,
            rim_intensity: 0.55,
            magnification: 0.,
            motion_stretch: 3.,
            motion_smoothing: 30.,
            press_speed: PRESS.omega,
            press_bounce: 1. - PRESS.zeta,
            surface: None,
            width: None,
            key: DiffKey::None,
        }
    }

    pub fn value(mut self, value: f64) -> Self {
        self.value = value;
        self
    }
    pub fn on_change(mut self, on_change: impl Into<EventHandler<f64>>) -> Self {
        self.on_change = Some(on_change.into());
        self
    }
    pub fn min(mut self, min: f64) -> Self {
        self.min = min;
        self
    }
    pub fn max(mut self, max: f64) -> Self {
        self.max = max;
        self
    }
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }
    /// Empty: no label.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    pub fn theme(mut self, theme: GlassTheme) -> Self {
        self.theme = theme;
        self
    }
    /// Colour of the filled part of the track. Defaults to the kit's blue.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn size(mut self, size: SliderSize) -> Self {
        self.size = size;
        self
    }
    pub fn start_icon(mut self, icon: IconName) -> Self {
        self.start_icon = Some(icon);
        self
    }
    pub fn end_icon(mut self, icon: IconName) -> Self {
        self.end_icon = Some(icon);
        self
    }
    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }
    pub fn rest_frost(mut self, v: f32) -> Self {
        self.rest_frost = v;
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
    pub fn dispersion(mut self, v: f32) -> Self {
        self.dispersion = v;
        self
    }
    pub fn rim_intensity(mut self, v: f32) -> Self {
        self.rim_intensity = v;
        self
    }
    pub fn magnification(mut self, v: f32) -> Self {
        self.magnification = v;
        self
    }
    pub fn motion_stretch(mut self, v: f32) -> Self {
        self.motion_stretch = v;
        self
    }
    pub fn motion_smoothing(mut self, v: f32) -> Self {
        self.motion_smoothing = v;
        self
    }
    pub fn press_speed(mut self, v: f32) -> Self {
        self.press_speed = v;
        self
    }
    pub fn press_bounce(mut self, v: f32) -> Self {
        self.press_bounce = v;
        self
    }
    /// What the glass sits on, where nothing is drawn (`--glass-surface`). Defaults to the theme's.
    pub fn surface(mut self, color: impl Into<Color>) -> Self {
        self.surface = Some(color.into());
        self
    }
    /// A fixed width in px, in place of `w-full max-w-md`.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

impl KeyExt for RangeSlider {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// What `step` and `draw` read: the props of this render, and the simulation (`sim`).
#[derive(Clone, Copy, PartialEq)]
struct Inputs {
    fraction: f32,
    unit: f32,
    area_w: f32,
    area_h: f32,
    rest_frost: f32,
    /// `lensScale`, clamped: MIN_LENS (the thumb's height at rest) to 1.
    scale: f32,
    optics: GlassOptics,
    motion_stretch: f32,
    motion_smoothing: f32,
    press_speed: f32,
    press_bounce: f32,
}

impl Inputs {
    fn length(&self) -> f32 {
        (self.area_w / self.unit).max(1.)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Drag {
    start_x: f32,
    start_fraction: f32,
}

#[derive(Clone, Copy)]
struct SliderSim {
    i: Inputs,
    value: Spring,
    press: Spring,
    stretch: f32,
    pressed: bool,
    lights: Lights,
    /// The held pointer is over the track.
    over: bool,
}

/// `glassCenter`: the lens and its centre along the track (design units).
fn glass_center(s: &SliderSim) -> (LensState, f32) {
    let length = s.i.length();
    let k = s.i.scale;
    let lens = pressed_lens(s.press.x, REST, (LENS.0 * k, LENS.1 * k), s.i.rest_frost, &s.i.optics);
    let pc = saturate(s.press.x);
    let inset = lens.hx * (1. - 0.44 * pc);
    (lens, (length - inset).min(inset.max(s.value.x * length - PRESS_LEAD * k * pc)))
}

/// The lens `draw` returns.
fn lens_of(s: &SliderSim) -> LensState {
    let (lens, x) = glass_center(s);
    LensState {
        x: MARGIN_X + x,
        y: MARGIN_TOP,
        stretch_x: 1. + s.stretch.abs(),
        stretch_y: 1. - s.stretch.abs() * 0.45,
        shift_x: s.stretch * -60.,
        // The resting thumb is a white pill in both themes; it turns to glass only while held.
        frost_center: Some(0xffffff),
        frost_edge: Some(0xe9ebef),
        ..lens
    }
}

/// Where the canvas's top left sits in the track box.
fn origin(i: &Inputs) -> (f32, f32) {
    (-MARGIN_X * i.unit, i.area_h / 2. - MARGIN_TOP * i.unit)
}

fn step_slider(s: &mut SliderSim, dt: f32) -> bool {
    let press_target = if s.pressed { 1. } else { 0. };
    let moving = step_spring(&mut s.value, s.i.fraction, s.i.motion_smoothing.max(0.01), 1., dt);
    // Velocity-driven squash & stretch
    let speed = s.value.v * s.i.length();
    let stretch = (speed * 3e-5 * s.i.motion_stretch).clamp(-0.04, 0.04);
    s.stretch += (stretch - s.stretch) * (dt * 18.).min(1.);
    let zeta = (1. - s.i.press_bounce).clamp(0.05, 1.);
    let pressing = step_spring(&mut s.press, press_target, s.i.press_speed.max(0.01), zeta, dt);
    let at = LensAt::of(&lens_of(s), s.i.unit, origin(&s.i));
    let lit = s.lights.step(dt, at, s.over);
    moving || pressing || s.stretch.abs() > 1e-4 || lit
}

impl Component for RangeSlider {
    fn render(&self) -> impl IntoElement {
        let mut current = use_synced(self.value);
        let mut area = use_state(Area::default);
        let mut drag = use_state(|| None::<Drag>);
        let layers = use_hook(|| Rc::new(RefCell::new(Layers::default())));
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);

        let (min, max, step) = (self.min, self.max, self.step);
        let track_h = self.size.track_height();
        let unit = track_h / TRACK;
        let area_w = area.read().width();
        let area_h = REST.1 * unit + 8.;
        let fraction = if max > min { saturate(((current() - min) / (max - min)) as f32) } else { 0. };
        // `scaleOptics`: the spatial optics (designed for a 120-unit lens) shrink with the lens.
        let scale = if self.lens_scale.is_nan() { 1. } else { self.lens_scale.clamp(REST.1 / LENS.1, 1.) };
        let inputs = Inputs {
            fraction,
            unit,
            area_w,
            area_h,
            rest_frost: self.rest_frost,
            scale,
            optics: GlassOptics {
                refraction: self.refraction * scale,
                rest_refraction: SLIDER_OPTICS.rest_refraction * scale,
                bevel_width: SLIDER_OPTICS.bevel_width * scale,
                shadow_softness: SLIDER_OPTICS.shadow_softness * scale,
                shadow_offset: SLIDER_OPTICS.shadow_offset * scale,
                dispersion: self.dispersion,
                rim_intensity: self.rim_intensity,
                magnification: self.magnification,
                ..SLIDER_OPTICS
            },
            motion_stretch: self.motion_stretch,
            motion_smoothing: self.motion_smoothing,
            press_speed: self.press_speed,
            press_bounce: self.press_bounce,
        };

        let sim: Sim<SliderSim> = use_sim(
            || SliderSim {
                i: inputs,
                value: Spring::at(fraction),
                press: Spring::at(0.),
                stretch: 0.,
                pressed: false,
                lights: Lights::default(),
                over: false,
            },
            step_slider,
        );
        let mut state = sim.state;
        if state.peek().i != inputs {
            state.write().i = inputs;
            sim.wake();
        }

        let on_change = self.on_change.clone();
        let set_current = move |next: f64| {
            if *current.peek() != next {
                current.set(next);
                if let Some(f) = &on_change {
                    f.call(next);
                }
            }
        };
        let set_fraction = move |f: f32| {
            let raw = min + saturate(f) as f64 * (max - min);
            (raw / step).round() * step
        };
        let local = move |e: &Event<PointerEventData>| {
            let g = e.global_location();
            let a = area.peek();
            ((g.x - a.min_x() as f64) as f32, (g.y - a.min_y() as f64) as f32)
        };

        // The frame drawn: the track, then the lens.
        let s = *state.read();
        let tokens = glass_tokens(self.theme);
        let lens = lens_of(&s);
        let at = LensAt::of(&lens, unit, origin(&inputs));
        let length = inputs.length();
        let hex = |h: u32| Color::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
        let frame = Frame {
            width: area_w + MARGIN_X * 2. * unit,
            height: (MARGIN_TOP + MARGIN_BOTTOM) * unit,
            unit,
            bg: Backdrop::Track(Track {
                x: MARGIN_X * unit,
                y: MARGIN_TOP * unit,
                length: area_w,
                height: TRACK * unit,
                fill_end: (MARGIN_X + s.value.x * length) * unit,
                track: hex(tokens.track),
                accent: self.color.unwrap_or(hex(tokens.accent)),
                fill_opacity: 1.,
            }),
            lens,
            theme: self.theme,
            surface: self.surface,
            light: s.lights.uniform(at, unit, self.theme),
            light_dir: s.lights.dir,
            light_mix: s.lights.mix,
        };
        let (ox, oy) = origin(&inputs);

        let track = rect()
            .width(Size::flex(1.))
            .height(Size::px(area_h))
            .a11y_id(a11y_id)
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::Slider)
            .a11y_builder({
                let v = current();
                move |b| {
                    b.set_numeric_value(v);
                    b.set_min_numeric_value(min);
                    b.set_max_numeric_value(max);
                    b.set_numeric_value_step(step);
                }
            })
            .cursor(if drag.read().is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab })
            .on_sized(move |e: Event<SizedEventData>| area.set_if_modified(e.area))
            .on_pointer_down({
                let sim = sim.clone();
                let mut set_current = set_current.clone();
                move |e: Event<PointerEventData>| {
                    if !e.is_primary() || drag.peek().is_some() {
                        return;
                    }
                    a11y_id.request_focus();
                    let (x, y) = local(&e);
                    let mut s = state.write();
                    s.pressed = true;
                    s.lights.beam = Some((x, y));
                    s.over = true;
                    let (lens, gx) = glass_center(&s);
                    let mut start = s.i.fraction;
                    let (unit, w) = (s.i.unit, s.i.area_w);
                    drop(s);
                    // Clicked the track rather than the glass: jump there, then drag relative to it.
                    if (x / unit - gx).abs() > lens.hx + 8. {
                        start = x / w;
                        set_current(set_fraction(start));
                    }
                    drag.set(Some(Drag { start_x: x, start_fraction: start }));
                    sim.wake();
                }
            })
            .on_capture_global_pointer_move({
                let sim = sim.clone();
                let mut set_current = set_current.clone();
                move |e: Event<PointerEventData>| {
                    let (x, y) = local(&e);
                    let (w, h) = (area.peek().width(), area.peek().height());
                    let s = *state.peek();
                    let at = LensAt::of(&lens_of(&s), s.i.unit, origin(&s.i));
                    let mut next = s;
                    let relit = next.lights.point(x, y, at);
                    if let Some(d) = *drag.peek() {
                        e.prevent_default();
                        next.lights.beam = Some((x, y));
                        next.over = (0. ..=w).contains(&x) && (0. ..=h).contains(&y);
                        set_current(set_fraction(d.start_fraction + (x - d.start_x) / w));
                    }
                    if relit || drag.peek().is_some() {
                        *state.write() = next;
                        sim.wake();
                    }
                }
            })
            .on_global_pointer_up({
                let sim = sim.clone();
                move |_| {
                    let held = drag.peek().is_some() || state.peek().lights.beam.is_some();
                    if held {
                        drag.set(None);
                        let mut s = state.write();
                        s.pressed = false;
                        s.lights.lift();
                        drop(s);
                        sim.wake();
                    }
                }
            })
            .on_key_down({
                let sim = sim.clone();
                let mut set_current = set_current.clone();
                move |e: Event<KeyboardEventData>| {
                    let large = (max - min) / 10.;
                    let by = |d: f64| (*current.peek() + d).clamp(min, max);
                    let shift = e.modifiers.contains(Modifiers::SHIFT);
                    let next = match &e.key {
                        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => by(if shift { -large } else { -step }),
                        Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => by(if shift { large } else { step }),
                        Key::Named(NamedKey::PageDown) => by(-large),
                        Key::Named(NamedKey::PageUp) => by(large),
                        Key::Named(NamedKey::Home) => min,
                        Key::Named(NamedKey::End) => max,
                        Key::Named(NamedKey::Enter) | Key::Character(_) if is_press_key(&e.key) => {
                            state.write().lights.key(true);
                            sim.wake();
                            return;
                        }
                        _ => return,
                    };
                    set_current(next);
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
                    .position(Position::new_absolute().left(ox).top(oy))
                    .width(Size::px(frame.width))
                    .height(Size::px(frame.height)),
            ))
            .maybe_child((focus() == Focus::Keyboard).then(|| focus_ring(area_w, area_h, 999., 4.)));

        let icon_size = 14f32.max(track_h + 4.);
        let icon = |name: Option<IconName>| name.map(|n| rect().layer(1).child(n.icon(icon_size).color(NEUTRAL_500)));

        rect()
            .width(self.width.map_or(Size::fill(), Size::px))
            .max_width(Size::px(448.))
            .spacing(8.)
            .maybe_child((!self.label.is_empty() || self.show_value).then(|| {
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .content(Content::flex())
                    .padding((0., 4.))
                    .font_size(13.)
                    .font_weight(FontWeight::MEDIUM)
                    .child(rect().width(Size::flex(1.)).color(text_color(self.theme)).child(self.label.clone()))
                    .maybe_child(self.show_value.then(|| rect().color(NEUTRAL_500).child(format!("{}", current().round()))))
            }))
            .child(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .content(Content::flex())
                    .cross_align(Alignment::center())
                    .spacing(16.)
                    .maybe_child(icon(self.start_icon))
                    .child(track)
                    .maybe_child(icon(self.end_icon)),
            )
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Space or Enter: the keys that light a focused control (runtime.ts `key`).
pub(crate) fn is_press_key(key: &Key) -> bool {
    matches!(key, Key::Named(NamedKey::Enter)) || matches!(key, Key::Character(c) if c == " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(fraction: f32, area_w: f32) -> SliderSim {
        let unit = 12. / TRACK;
        SliderSim {
            i: Inputs {
                fraction,
                unit,
                area_w,
                area_h: REST.1 * unit + 8.,
                rest_frost: 1.,
                scale: 1.,
                optics: SLIDER_OPTICS,
                motion_stretch: 3.,
                motion_smoothing: 30.,
                press_speed: 16.,
                press_bounce: 0.4,
            },
            value: Spring::at(fraction),
            press: Spring::at(0.),
            stretch: 0.,
            pressed: false,
            lights: Lights::default(),
            over: false,
        }
    }

    #[test]
    fn the_lens_stays_on_the_track() {
        // 300 px at md: 800 units. At rest the 132-unit pill's centre is kept 66 units in.
        let s = sim(0., 300.);
        assert_eq!(glass_center(&s).1, 66.);
        let s = sim(1., 300.);
        assert_eq!(glass_center(&s).1, 800. - 66.);
        let s = sim(0.5, 300.);
        assert_eq!(glass_center(&s).1, 400.);
        // Held: it leads the value by 22 units, and its inset is 122.5 × 0.56.
        let mut s = sim(0.5, 300.);
        s.press = Spring::at(1.);
        assert_eq!(glass_center(&s).1, 400. - 22.);
        s.i.fraction = 0.;
        s.value = Spring::at(0.);
        assert!((glass_center(&s).1 - 122.5 * 0.56).abs() < 1e-4);
    }

    #[test]
    fn a_fast_move_stretches_the_lens_then_lets_go() {
        let mut s = sim(0., 300.);
        s.i.fraction = 1.;
        let mut peak = 0f32;
        let mut frames = 0;
        while step_slider(&mut s, 1. / 60.) {
            peak = peak.max(s.stretch.abs());
            frames += 1;
            assert!(frames < 600);
        }
        assert!(peak > 0.01 && peak <= 0.04, "{peak}");
        assert_eq!(s.value.x, 1.);
        let l = lens_of(&s);
        assert!(l.stretch_x >= 1. && l.stretch_y <= 1.);
    }
}
