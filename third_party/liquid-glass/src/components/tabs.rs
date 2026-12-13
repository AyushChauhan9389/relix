//! Travel: glass-tabs.tsx and glass-lens.tsx. A segmented control whose selection slides as a
//! liquid glass lens: it leaves the old highlight, swells into clear glass that bends and magnifies
//! the options it passes, then settles into the flat highlight again. A label reads in the selected
//! colour wherever the lens covers it, cut to the lens's shape. Press and hold opens the glass where
//! the press lands; drag it and release to select.
//!
//! The lens's motion (`Travel`) is glass-lens.tsx's `useEffect`, statement for statement, in the
//! track's own px. What the web paints into the lens's two pictures (`paintOptions`: the labels in
//! the colour they show through the clear lens, beneath it; in the selected colour, in front of it)
//! is drawn here as two copies of the labels cut to the lens's box, one under the glass and one over.

use std::rc::Rc;

use freya::prelude::*;

use super::shared::key_of;
use crate::engine::{
    DESIGN_HEIGHT, Flash, Lens, PressLight, Reflection, Refraction, Rgb, Spring, cubic_bezier, ease_out, lerp, springs, step, use_sim,
};

/// One option is designed 80 units tall; the optics are scaled to the slider's 120-unit lens.
const OPTION_UNITS: f32 = 80.;
const OPTICS: f32 = (OPTION_UNITS * 1.35) / DESIGN_HEIGHT;
/// The lens swells while it travels: width +12 %, height +35 %.
const TRAVEL_W: f32 = 0.12;
const TRAVEL_H: f32 = 0.35;
/// A press on another option is held this long (s) before glass appears under it; a quicker click sends the lens travelling.
const HOLD: f32 = 0.1;
/// The click that chooses comes right after the press is let go: this long (s) without one, and the glass that appeared goes out.
const GRACE: f32 = 0.08;
/// The selected highlight fades out while the glass is apart from it: `animate(…, { duration: 140, easing: 'ease-out' })`.
const FADE: f32 = 0.14;

/// A label's colour changes over this long (s): `transition-colors duration-200`, CSS `ease`
/// (none while the lens moves: `[[data-glass-moving]_&]:transition-none`).
const LABEL_FADE: f32 = 0.2;

/// A label's colour on its way from one to another (RGBA, 0–255), `t` seconds in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LabelFade {
    from: [f32; 4],
    to: [f32; 4],
    t: f32,
}

fn rgba(c: Color) -> [f32; 4] {
    [c.r() as f32, c.g() as f32, c.b() as f32, c.a() as f32]
}

impl LabelFade {
    fn now(&self) -> [f32; 4] {
        let k = cubic_bezier(0.25, 0.1, 0.25, 1., (self.t / LABEL_FADE).clamp(0., 1.));
        [0usize, 1, 2, 3].map(|i| lerp(self.from[i], self.to[i], k))
    }

    fn color(&self) -> Color {
        let [r, g, b, a] = self.now().map(|v| v.round().clamp(0., 255.) as u8);
        Color::from_argb(a, r, g, b)
    }

    /// Heads for `to`, from the colour it shows now; `still`: there at once.
    fn head(&mut self, to: Color, still: bool) {
        let to = rgba(to);
        self.from = if still { to } else { self.now() };
        self.to = to;
        self.t = if still { LABEL_FADE } else { 0. };
    }
}

/// An option's centre and size, in the track's px; `r` = its corner radius in px, `None` for a pill.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sp {
    x: f32,
    v: f32,
}

impl Sp {
    /// engine.ts `stepSpring`: true while it moves.
    fn to(&mut self, target: f32, s: Spring, dt: f32) -> bool {
        !step(&mut self.x, &mut self.v, target, s, dt)
    }
}

/// glass-lens.tsx's state: where the lens is, and what the pointer is doing with it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Travel {
    /// The options (measured), the selected one, and its box: where the lens is going.
    pub boxes: Vec<LBox>,
    pub selected: Option<usize>,
    pub target: Option<LBox>,
    pub active: bool,
    /// Stacked options: the lens is dragged up and down (`orientation="vertical"`).
    pub vertical: bool,
    pub pressed: bool,
    /// The selection last changed by a key: the lens is there at once then.
    pub by_key: bool,
    pub drag_x: Option<f32>,
    /// The row a press on another option landed in: glass that appears there is dragged along it.
    pub drag_y: Option<f32>,
    /// Glass that appeared under a press on another option, apart from the selection.
    pub apart: bool,
    /// That glass going out again: the press ended and chose nothing.
    pub leaving: bool,
    hold: Option<f32>,
    grace: Option<f32>,
    /// The highlight's fade (0 = shown, 1 = gone) and which way it plays (+1, −1, 0 = still).
    fade: f32,
    fade_dir: f32,
    mx: Sp,
    my: Sp,
    mw: Sp,
    mh: Sp,
    /// Corner radius (px) of a rounded-rectangle lens; it travels with the size.
    mr: Sp,
    press: Sp,
    /// The size of glass that appears apart from the selection: it grows out of the press, 0 to 1.
    bud: Sp,
    was_traveling: bool,
    /// `data-glass-moving` (hide the flat highlight) and `data-glass-traveling` (paint the selected
    /// label as unselected, so it reads under clear glass).
    pub moving: bool,
    pub traveling: bool,
    down: (f32, f32),
    pub moved: bool,
    /// The track's size: the engine measures a surface's light on its host.
    pub root: (f32, f32),
    /// Each label's colour, fading to the one it should have.
    pub labels: Vec<LabelFade>,
    /// The engine's light of a choice (`engine.light(view, { brief: true })`: the soft light a lens
    /// takes as it lands by itself) and its light of a press (LIGHT, `pointerLight: true`).
    flash: Flash,
    light: PressLight,
}

impl Default for Travel {
    fn default() -> Self {
        Self {
            boxes: vec![],
            selected: None,
            target: None,
            active: false,
            vertical: false,
            pressed: false,
            by_key: false,
            drag_x: None,
            drag_y: None,
            apart: false,
            leaving: false,
            hold: None,
            grace: None,
            fade: 0.,
            fade_dir: 0.,
            mx: Sp::default(),
            my: Sp::default(),
            mw: Sp::default(),
            mh: Sp::default(),
            mr: Sp::default(),
            press: Sp::default(),
            bud: Sp { x: 1., v: 0. },
            was_traveling: false,
            moving: false,
            traveling: false,
            down: (0., 0.),
            moved: false,
            root: (0., 0.),
            labels: vec![],
            flash: Flash::default(),
            light: PressLight::default(),
        }
    }
}

impl Travel {
    fn place(&mut self, b: LBox) {
        self.mx = Sp { x: b.x, v: 0. };
        self.my = Sp { x: b.y, v: 0. };
        self.mw = Sp { x: b.w, v: 0. };
        self.mh = Sp { x: b.h, v: 0. };
        self.mr = Sp { x: b.r.unwrap_or(b.w.min(b.h) / 2.), v: 0. };
    }

    /// `isColumn`: the options overlap across and sit at different heights.
    fn is_column(&self) -> bool {
        let b = &self.boxes;
        let fold = |f: &dyn Fn(&LBox) -> f32, max: bool| b.iter().map(f).fold(if max { f32::NEG_INFINITY } else { f32::INFINITY }, if max { f32::max } else { f32::min });
        b.len() >= 2 && fold(&|o| o.x + o.w / 2., false) > fold(&|o| o.x - o.w / 2., true) && fold(&|o| o.y, true) - fold(&|o| o.y, false) > 0.5
    }

    /// `clampGoal`: the lens follows the pointer along its axis, between the first and last option.
    fn clamp_goal(&self, x: f32, y: f32, near: LBox, r: Option<f32>) -> LBox {
        if self.vertical {
            let (lo, hi) = self.boxes.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), o| (a.min(o.y), b.max(o.y)));
            return LBox { x: near.x, y: y.clamp(lo, hi), w: near.w, h: near.h, r };
        }
        let (lo, hi) = self.span();
        LBox { x: x.clamp(lo, hi), y: near.y, w: near.w, h: near.h, r }
    }

    fn nearest(&self, x: f32, y: f32) -> Option<(usize, LBox)> {
        let col = self.vertical && self.is_column();
        let mut best = None;
        let mut d = f32::INFINITY;
        for (i, o) in self.boxes.iter().enumerate() {
            let dd = if self.vertical {
                (o.y - y).abs() + if col { 0. } else { ((o.x - x).abs() - o.w / 2.).max(0.) * 4. }
            } else {
                (o.x - x).abs() + (o.y - y).abs() * 4.
            };
            if dd < d {
                d = dd;
                best = Some((i, *o));
            }
        }
        best
    }

    fn span(&self) -> (f32, f32) {
        self.boxes.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), o| (a.min(o.x), b.max(o.x)))
    }

    fn stop(&mut self) {
        self.active = false;
        self.press = Sp::default();
        self.apart = false;
        self.leaving = false;
        self.bud = Sp { x: 1., v: 0. };
        self.fade = 0.;
        self.fade_dir = 0.;
        if let Some(t) = self.target {
            self.place(t);
        }
        self.moving = false;
        self.traveling = false;
    }

    fn start(&mut self) {
        let Some(t) = self.target.filter(|_| !self.active) else { return };
        self.place(t);
        self.active = true;
    }

    /// `sync`: the selection (or the options' boxes) changed. `slide`: travel to it.
    pub fn sync(&mut self, slide: bool) {
        let old = self.target;
        let next = self.selected.and_then(|i| self.boxes.get(i).copied()).filter(|b| b.w >= 2. && b.h >= 2.);
        let same = match (next, old) {
            (Some(n), Some(o)) => (n.x - o.x).abs() < 0.5 && (n.y - o.y).abs() < 0.5 && (n.w - o.w).abs() < 0.5 && (n.h - o.h).abs() < 0.5 && n.r == o.r,
            _ => false,
        };
        if same {
            return;
        }
        // Glass that appeared under the press is the selection's lens from here on: it settles.
        if self.apart {
            self.apart = false;
            self.leaving = false;
            self.grace = None;
            self.fade = 0.;
            self.fade_dir = 0.;
        }
        if !slide || self.by_key || next.is_none() || old.is_none() {
            self.target = next;
            if self.active && !self.pressed {
                self.stop();
            }
            return;
        }
        self.start();
        self.target = next;
    }

    /// Glass appears under a press held on another option: it grows out of the press, already
    /// clear, while the selected highlight fades. Nothing is chosen until the press is let go.
    fn appear(&mut self) {
        self.hold = None;
        let Some(t) = self.target.filter(|_| self.pressed && !self.active) else { return };
        let x = self.drag_x.unwrap_or(self.down.0);
        let y = self.drag_y.unwrap_or(self.down.1);
        let Some((_, near)) = self.nearest(x, y) else { return };
        self.place(self.clamp_goal(x, y, near, t.r));
        self.bud = Sp::default();
        self.press = Sp { x: 1., v: 0. };
        self.apart = true;
        self.active = true;
        self.drag_x = Some(x);
        self.drag_y = Some(y);
        // 140 ms: the highlight is gone, and on the way out back, before the glass has grown or gone.
        self.fade_dir = 1.;
    }

    /// The press chose nothing: the glass goes back into the point it grew from, and the highlight returns.
    fn leave(&mut self) {
        self.grace = None;
        if !self.apart || self.pressed {
            return;
        }
        self.leaving = true;
        self.fade_dir = -1.;
    }

    /// A press on option `on` at `x, y` (the track's px). `disabled`: that option is.
    pub fn down(&mut self, on: usize, x: f32, y: f32, disabled: bool) {
        self.by_key = false;
        if self.target.is_none() || self.pressed {
            return;
        }
        self.hold = None;
        self.grace = None;
        // A new press ends glass that was on its way out.
        if self.leaving {
            self.stop();
        }
        self.pressed = true;
        self.moved = false;
        self.down = (x, y);
        // On the selected option the lens opens in place, at once. On another, a quick click sends
        // the lens travelling as ever; held (HOLD) or dragged, the press has glass appear under it.
        let other = !self.active && Some(on) != self.selected && !disabled;
        if other {
            self.hold = Some(HOLD);
        } else {
            self.start();
        }
        // LIGHT: where the press lands on the glass, from its centre.
        self.light.x = x - self.mx.x;
        self.light.y = y - self.my.x;
    }

    pub fn moved_to(&mut self, x: f32, y: f32) {
        let along = if self.vertical { y - self.down.1 } else { x - self.down.0 };
        if !self.pressed || (!self.moved && along.abs() < 4.) {
            return;
        }
        self.moved = true;
        if self.vertical {
            self.drag_y = Some(y);
        } else {
            self.drag_x = Some(x);
        }
        // Dragged before it was held long enough: the glass appears now.
        if self.hold.is_some() {
            self.hold = None;
            self.appear();
        }
    }

    /// The press ends (`cancel`: it was cancelled). Returns the option a drag chose.
    pub fn up(&mut self, cancel: bool) -> Option<usize> {
        if !self.pressed {
            return None;
        }
        self.hold = None;
        self.pressed = false;
        let mut pick = None;
        if self.moved && (self.drag_x.is_some() || self.drag_y.is_some()) && !cancel {
            match self.nearest(self.drag_x.unwrap_or(self.mx.x), self.drag_y.unwrap_or(self.my.x)) {
                Some((i, _)) if Some(i) != self.selected => pick = Some(i),
                // Dragged back over the selected option, the glass settles on it like any dragged lens.
                _ => self.apart = false,
            }
        }
        // Let go where it appeared: the click that follows chooses the option. A press that is
        // cancelled, or one no click follows, chooses nothing.
        if self.apart {
            if cancel {
                self.leave();
            } else {
                self.grace = Some(GRACE);
            }
        }
        self.drag_x = None;
        self.drag_y = None;
        pick
    }

    /// The highlight's opacity under its fade.
    pub fn highlight(&self) -> f32 {
        if self.moving { 0. } else { 1. - ease_out(self.fade.clamp(0., 1.)) }
    }

    /// One frame (GlassView.step). True while anything moves.
    pub fn step(&mut self, dt: f32) -> bool {
        // The engine's lights, stepped before the view (engine.ts `stepLight`, `stepFlash`).
        self.light.press = self.pressed && self.active;
        let lights = self.light.step(dt, false) | self.flash.step(dt, false);
        if let Some(h) = self.hold.as_mut() {
            *h -= dt;
            if *h <= 0. {
                self.appear();
            }
        }
        if let Some(g) = self.grace.as_mut() {
            *g -= dt;
            if *g <= 0. {
                self.leave();
            }
        }
        if self.fade_dir != 0. {
            self.fade = (self.fade + self.fade_dir * dt / FADE).clamp(0., 1.);
            if self.fade == 0. || self.fade == 1. {
                self.fade_dir = 0.;
            }
        }
        let mut fading = false;
        for l in &mut self.labels {
            if l.t < LABEL_FADE {
                l.t = (l.t + dt).min(LABEL_FADE);
                fading = true;
            }
        }
        let waiting = self.hold.is_some() || self.grace.is_some() || self.fade_dir != 0. || lights || fading;
        let Some(target) = self.target.filter(|_| self.active) else { return waiting };
        // The flat highlight hides once the lens draws (`drawn`).
        if !self.moving {
            self.moving = true;
            self.traveling = true;
        }
        let mut goal = target;
        let dragging = self.drag_x.is_some() || self.drag_y.is_some();
        if dragging {
            let (px, py) = (self.drag_x.unwrap_or(self.mx.x), self.drag_y.unwrap_or(self.my.x));
            if let Some((_, near)) = self.nearest(px, py) {
                goal = self.clamp_goal(px, py, near, target.r);
            }
        } else if self.apart {
            // Let go, it stays where it appeared.
            goal = LBox { x: self.mx.x, y: self.my.x, w: self.mw.x, h: self.mh.x, r: target.r };
        }
        let spring = if dragging { springs::DRAG } else { springs::SLIDE };
        let a = self.mx.to(goal.x, spring, dt);
        let b = self.my.to(goal.y, spring, dt);
        let c = self.mw.to(goal.w, spring, dt);
        let d = self.mh.to(goal.h, spring, dt);
        let f = goal.r.is_some_and(|r| self.mr.to(r, spring, dt));
        // The lens stays clear until it is within 6 % of an option's size along its axis from its target.
        let traveling = !dragging && (self.mx.x - goal.x).hypot(self.my.x - goal.y) > if self.vertical { target.h } else { target.w } * 0.06;
        // A lens that arrives by itself is lit softly as it lands (the engine's rule, above GLOW).
        if self.was_traveling && !traveling && !self.pressed && !self.apart && !self.leaving {
            // (A surface: the light of a choice, measured on the host.)
            self.flash.flash(None, self.root, Some(self.root.1), None, false, true);
        }
        self.was_traveling = traveling;
        // Glass apart from the selection stays clear, on its way out too.
        let open = self.pressed || traveling || self.apart;
        if !open || self.leaving {
            self.traveling = false;
        } else if self.moving {
            self.traveling = true;
        }
        let e = self.press.to(if open { 1. } else { 0. }, springs::PRESS, dt);
        let g = self.bud.to(if self.leaving { 0. } else { 1. }, springs::PRESS, dt);
        if self.leaving && self.bud.x < 0.02 {
            self.stop();
            return false;
        }
        let moving = a || b || c || d || e || f || g;
        // The lens has landed, and stays for as long as its light does.
        let lit = self.flash.on() || self.light.on();
        if !moving && !self.pressed && !self.apart && !lit {
            self.stop();
        }
        moving || waiting || lit
    }
}

/// How a segmented control looks: the kit's (`size`, light or dark) or your own (glass-tabs-custom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassTabsLook {
    /// Option height, side padding, font size, gap between icon and label (px).
    pub height: f32,
    pub padding: f32,
    pub font_size: f32,
    pub gap: f32,
    /// Icon size (px).
    pub icon: f32,
    /// The track: its colour, corner radius and padding; the gap between options.
    pub track: Color,
    pub track_radius: f32,
    pub track_padding: f32,
    pub spacing: f32,
    /// The highlight's colour (the lens colour) and corners (`None`: a pill).
    pub highlight: Color,
    pub radius: Option<f32>,
    /// Label colours: selected, unselected, hovered.
    pub selected: Color,
    pub unselected: Color,
    pub hovered: Color,
    /// The page under the track (the lens's `surface`).
    pub surface: Color,
}

/// The kit's sizes: `sm`, `md`, `lg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassTabsSize {
    Sm,
    Md,
    Lg,
}

impl GlassTabsLook {
    /// glass-tabs.tsx: `rounded-full bg-black/[0.05] p-1 gap-1` (dark: `bg-white/[0.08]`), the
    /// highlight `bg-white` (dark: `bg-neutral-700`), labels `text-neutral-900` / `text-neutral-500`
    /// (dark: white / `text-neutral-400`). `surface`: the page it sits on.
    pub fn kit(size: GlassTabsSize, dark: bool) -> Self {
        let (height, padding, font_size, gap, icon) = match size {
            GlassTabsSize::Sm => (28., 12., 12., 6., 14.),
            GlassTabsSize::Md => (32., 14., 13., 6., 16.),
            GlassTabsSize::Lg => (40., 16., 14., 8., 16.),
        };
        Self {
            height,
            padding,
            font_size,
            gap,
            icon,
            track: if dark { Color::from_argb(20, 255, 255, 255) } else { Color::from_argb(13, 0, 0, 0) },
            track_radius: 999.,
            track_padding: 4.,
            spacing: 4.,
            highlight: if dark { Color::from_rgb(64, 64, 64) } else { Color::WHITE },
            radius: None,
            selected: if dark { Color::WHITE } else { Color::from_rgb(23, 23, 23) },
            unselected: if dark { Color::from_rgb(163, 163, 163) } else { Color::from_rgb(115, 115, 115) },
            hovered: if dark { Color::WHITE } else { Color::from_rgb(23, 23, 23) },
            surface: if dark { Color::from_rgb(23, 23, 26) } else { Color::WHITE },
        }
    }
}

fn rgb(c: Color) -> Rgb {
    [c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255.]
}

/// WCAG relative luminance of a 0–1 colour.
fn luminance(c: Rgb) -> f32 {
    let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2])
}

/// How well a colour reads on the track: its contrast with it, 1 to 21.
fn reads(track: Rgb, c: Color) -> f32 {
    let a = c.a() as f32 / 255.;
    let k = rgb(c);
    let a = luminance([lerp(track[0], k[0], a), lerp(track[1], k[1], a), lerp(track[2], k[2], a)]);
    let b = luminance(track);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// One option: its label, and an icon before it.
#[derive(Clone, PartialEq)]
pub struct GlassTab {
    label: String,
    icon: Option<Element>,
    disabled: bool,
}

impl GlassTab {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), icon: None, disabled: false }
    }

    pub fn icon(mut self, icon: impl Into<Element>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

impl<S: Into<String>> From<S> for GlassTab {
    fn from(label: S) -> Self {
        Self::new(label)
    }
}

/// A segmented control whose selection slides as a liquid glass lens.
#[derive(Clone, PartialEq)]
pub struct GlassTabs {
    items: Vec<GlassTab>,
    selected: Option<usize>,
    on_select: EventHandler<usize>,
    item_width: Option<f32>,
    look: GlassTabsLook,
    size: GlassTabsSize,
    dark: bool,
    custom: bool,
    vertical: bool,
    a11y_name: String,
    key: DiffKey,
}

impl GlassTabs {
    pub fn new(items: impl IntoIterator<Item = impl Into<GlassTab>>, on_select: impl Into<EventHandler<usize>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            selected: Some(0),
            on_select: on_select.into(),
            item_width: None,
            look: GlassTabsLook::kit(GlassTabsSize::Md, false),
            size: GlassTabsSize::Md,
            dark: false,
            custom: false,
            vertical: false,
            a11y_name: String::new(),
            key: DiffKey::None,
        }
    }

    pub fn selected(mut self, selected: usize) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Nothing selected (`value={null}`).
    pub fn none_selected(mut self) -> Self {
        self.selected = None;
        self
    }

    /// Every option this wide (px). Left out, each is as wide as its label (the kit's).
    pub fn item_width(mut self, width: f32) -> Self {
        self.item_width = Some(width);
        self
    }

    /// The kit's `size` (default `md`).
    pub fn size(mut self, size: GlassTabsSize) -> Self {
        self.size = size;
        self
    }

    /// The kit's dark theme (`dark:` classes), on the docs' dark tile.
    pub fn dark(mut self) -> Self {
        self.dark = true;
        self
    }

    /// Stacked options (`orientation="vertical"`): the lens is dragged up and down.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    /// Your own look (glass-tabs-custom's own segmented control, on GlassLens).
    pub fn look(mut self, look: GlassTabsLook) -> Self {
        self.look = look;
        self.custom = true;
        self
    }

    /// What the group is called (`aria-label`).
    pub fn a11y_name(mut self, name: impl Into<String>) -> Self {
        self.a11y_name = name.into();
        self
    }
}

impl KeyExt for GlassTabs {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

fn abs(l: f32, t: f32) -> Position {
    Position::new_absolute().left(l).top(t)
}

impl Component for GlassTabs {
    fn render(&self) -> impl IntoElement {
        let mut look = if self.custom { self.look } else { GlassTabsLook::kit(self.size, self.dark) };
        let vertical = self.vertical;
        // Stacked, the track's corners are concentric with the pill items (item half-height + `p-1`).
        if vertical && !self.custom {
            look.track_radius = look.height / 2. + look.track_padding;
        }
        let sim = use_sim(Travel::default, |t: &mut Travel, dt| t.step(dt));
        let mut hovered = use_state(|| None::<usize>);
        let origin = use_hook(|| Rc::new(std::cell::Cell::new((0f32, 0f32))));
        let count = self.items.len();

        // What the page tells the lens: the selection. A change of it slides the lens.
        if sim.state.peek().selected != self.selected || sim.state.peek().vertical != vertical {
            let mut st = sim.state;
            let mut t = st.write();
            t.vertical = vertical;
            t.selected = self.selected;
            t.sync(true);
            drop(t);
            sim.wake();
        }

        // Each label's colour: selected (or as unselected while the clear lens travels), hovered,
        // or its own; it fades there in 0.2 s, at once while the lens moves.
        {
            let t = sim.state.peek();
            let want: Vec<Color> = (0..count)
                .map(|i| {
                    if Some(i) == t.selected {
                        if t.traveling { look.unselected } else { look.selected }
                    } else if hovered() == Some(i) && !t.moving {
                        look.hovered
                    } else {
                        look.unselected
                    }
                })
                .collect();
            let still = t.moving || t.labels.len() != count;
            let stale = t.labels.len() != count || t.labels.iter().zip(&want).any(|(l, c)| l.to != rgba(*c));
            drop(t);
            if stale {
                let mut st = sim.state;
                let mut t = st.write();
                t.labels.resize(count, LabelFade::default());
                for (l, c) in t.labels.iter_mut().zip(want) {
                    if l.to != rgba(c) {
                        l.head(c, still);
                    }
                }
                drop(t);
                sim.wake();
            }
        }

        let t = sim.state.read();
        let p = t.press.x.clamp(-0.12, 1.15);
        let pc = t.press.x.clamp(0., 1.);
        let s = t.bud.x.clamp(0., 1.15);
        let lens_box = t.target.filter(|_| t.active && s >= 0.02).map(|target| {
            let swell = 1. + TRAVEL_H * p;
            let hx = (t.mw.x / 2.) * (1. + TRAVEL_W * p) * s;
            let hy = (t.mh.x / 2.) * swell * s;
            let radius = match target.r {
                None => hx.min(hy),
                Some(_) => (t.mr.x * swell * s).min(hx).min(hy),
            };
            (target, hx, hy, radius)
        });

        // The track, as the clear lens shows it, and the colour a label takes beneath the lens:
        // the selected colour, where that reads on the track at least as well as the label's own.
        let (surface, track) = (rgb(look.surface), look.track);
        let ta = track.a() as f32 / 255.;
        let tr = rgb(track);
        let on_track = [lerp(surface[0], tr[0], ta), lerp(surface[1], tr[1], ta), lerp(surface[2], tr[2], ta)];
        let through = |own: Color| if reads(on_track, look.selected) >= reads(on_track, own) { look.selected } else { own };

        let face = |item: &GlassTab, color: Color| -> Rect {
            rect()
                .horizontal()
                .height(Size::fill())
                .cross_align(Alignment::center())
                .spacing(look.gap)
                .color(color)
                .maybe_child(item.icon.clone())
                .maybe_child((!item.label.is_empty()).then(|| label().text(item.label.clone()).max_lines(1)))
        };
        let option = |i: usize, item: &GlassTab| -> Rect {
            rect()
                .horizontal()
                // (`items-stretch`: stacked, every option is as wide as the widest.)
                .width(self.item_width.map_or(if vertical { Size::fill_minimum() } else { Size::auto() }, Size::px))
                .height(Size::px(look.height))
                .padding((0., look.padding))
                .main_align(Alignment::Center)
                .cross_align(Alignment::center())
                .corner_radius(look.radius.unwrap_or(999.))
                .font_size(look.font_size)
                .font_weight(FontWeight::SEMI_BOLD)
                .opacity(if item.disabled { 0.5 } else { 1. })
                .a11y_role(AccessibilityRole::RadioButton)
                .a11y_alt(item.label.clone())
                .maybe(Some(i) == t.selected, |r| r.a11y_focusable(true))
        };

        let rows: Vec<Element> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let selected = Some(i) == t.selected;
                let color = t.labels.get(i).map_or(look.unselected, LabelFade::color);
                let (sim_d, sim_p, sim_s) = (sim.clone(), sim.clone(), sim.clone());
                let (origin_d, on_select) = (origin.clone(), self.on_select.clone());
                let disabled = item.disabled;
                option(i, item)
                    .cursor(if disabled { CursorIcon::Default } else { CursorIcon::Pointer })
                    .on_sized(move |e: Event<SizedEventData>| {
                        let (ox, oy) = origin_d.get();
                        let a = e.area;
                        let b = LBox { x: a.min_x() - ox + a.width() / 2., y: a.min_y() - oy + a.height() / 2., w: a.width(), h: a.height(), r: look.radius };
                        if sim_s.state.peek().boxes.get(i) != Some(&b) {
                            let mut st = sim_s.state;
                            let mut t = st.write();
                            if t.boxes.len() != count {
                                t.boxes = vec![LBox::default(); count];
                            }
                            t.boxes[i] = b;
                            // A resize places the lens at once (`ResizeObserver`: `sync(false)`).
                            if !t.active {
                                t.sync(false);
                            }
                            drop(t);
                            sim_s.wake();
                        }
                    })
                    .on_pointer_enter(move |_| hovered.set(Some(i)))
                    .on_pointer_leave(move |_| hovered.set_if_modified(None))
                    .on_pointer_down({
                        let origin = origin.clone();
                        move |e: Event<PointerEventData>| {
                            let (ox, oy) = origin.get();
                            let at = e.global_location();
                            let mut st = sim_d.state;
                            st.write().down(i, at.x as f32 - ox, at.y as f32 - oy, disabled);
                            sim_d.wake();
                        }
                    })
                    .on_press(move |_| {
                        // A drag chose on its own when it was let go.
                        if disabled || sim_p.state.peek().moved {
                            return;
                        }
                        on_select.call(i);
                    })
                    // The flat highlight, the option's own box (an absolute child sits inside the padding).
                    .maybe_child(t.boxes.get(i).filter(|_| selected).map(|b| {
                        rect()
                            .position(abs(-look.padding, 0.))
                            .width(Size::px(b.w))
                            .height(Size::px(b.h))
                            .corner_radius(look.radius.unwrap_or(999.))
                            .background(look.highlight)
                            .opacity(t.highlight())
                    }))
                    .child(face(item, color))
                    .into()
            })
            .collect();

        // The labels again, laid out as the options are, in one colour each: for the copies cut to the lens.
        let copy = |color: &dyn Fn(usize) -> Color, l: f32, top: f32| -> Rect {
            rect().position(abs(l, top)).maybe(!vertical, |r| r.horizontal()).spacing(look.spacing).padding(look.track_padding).children(
                self.items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| option(i, item).child(face(item, color(i))).into())
                    .collect::<Vec<Element>>(),
            )
        };
        // The lens and its two pictures of the labels: beneath it, the colour each shows through the
        // clear lens; in front of it, the selected colour, there while the lens is frosted (uFront × uFrost).
        let lens: Option<Vec<Element>> = lens_box.map(|(target, hx, hy, radius)| {
            let frost = 1. - pc;
            let (cx, cy) = (t.mx.x, t.my.x);
            let cut = |layer: i16, opacity: f32, color: &dyn Fn(usize) -> Color| -> Element {
                let (l, top) = (cx - hx, cy - hy);
                rect()
                    .position(abs(l - look.track_padding, top - look.track_padding))
                    .width(Size::px(2. * hx))
                    .height(Size::px(2. * hy))
                    .corner_radius(radius)
                    .overflow(Overflow::Clip)
                    .layer(layer)
                    .opacity(opacity)
                    .child(copy(color, -l, -top))
                    .into()
            };
            let unselected = |i: usize| if self.items[i].disabled { Color::TRANSPARENT } else { through(look.unselected) };
            let back = cut(1, 1., &|i| if Some(i) == t.selected { through(look.unselected) } else { unselected(i) });
            let front = cut(13, frost, &|_| look.selected);
            let (w, h) = (
                t.boxes.iter().fold(0f32, |a, b| a.max(b.x + b.w / 2.)) + look.track_padding,
                t.boxes.iter().fold(0f32, |a, b| a.max(b.y + b.h / 2.)) + look.track_padding,
            );
            let pad_x = 16.;
            // Room for the larger of the lens and its target: it may travel between sizes.
            let tall = target.h.max(t.mh.x);
            let pad_top = (tall * 0.3 + 6.).round();
            let pad_bottom = (tall * 1.1 + 8.).round();
            // The optics follow the lens's own height, so they scale as it changes size.
            let unit = (t.mh.x / OPTION_UNITS) * s;
            let bevel = lerp(OPTION_UNITS * 0.42, 62. * OPTICS, pc);
            let pill = target.r.is_none();
            let (ox, oy) = origin.get();
            let m = Lens {
                left: -pad_x,
                top: -pad_top,
                width: w + 2. * pad_x,
                height: h + pad_top + pad_bottom,
                unit,
                cx: pad_x + cx,
                cy: pad_top + cy,
                hx,
                hy,
                radius: if pill { 999. } else { radius },
                body_x: 0.,
                // Shading deeper than a square corner would meet in diagonal seams: the bevel stays
                // within the corner, and the bend keeps the depth it has on a pill.
                bevel: if pill { bevel } else { bevel.min((radius / unit) * 1.2) },
                band: (!pill).then_some(bevel * 0.35),
                shadow: 0.12 * lerp(0.55, 1., pc),
                shadow_softness: 34. * OPTICS * lerp(0.6, 1., pc),
                shadow_offset: 22. * OPTICS * lerp(0.5, 1., pc),
                strength: pc,
                color: rgb(look.highlight),
                surface,
                edge_clear: 0.,
                refraction: Some(Refraction {
                    refract: lerp(6., 37., pc) * OPTICS * lerp(0.06, 1., pc),
                    magnify: 0.12 * pc,
                    dispersion: 0.12 * pc,
                    blur_center: lerp(0.35, 4., frost),
                    blur_edge: lerp(2.2, 4., frost),
                    frost,
                    blur: None,
                    blur_mix: None,
                    radial: None,
                    bezel: None,
                }),
                cursor_light: true,
                pointer_light: Some(true),
                glow: t.flash.glow_of(1.),
                lit: t.light.lit(),
                // What the lens's rim mirrors while it travels (clear): the page around the options.
                reflection: Some(Reflection { height: tall }),
                screen_x: ox + cx,
                screen_y: oy + cy,
                ..Lens::default()
            };
            // (A box with nothing in it: the glass must not take the options' presses.)
            // (Freya paints a node at its parent's layer + its own + 1: the copy beneath is nested several
            // levels deep, so the glass is lifted past all of it, and the copy in front past the glass.)
            let glass = m.wrap(rect().position(abs(-look.track_padding, -look.track_padding)).layer(12));
            vec![back, glass, front]
        });
        drop(t);

        let (sim_m, sim_u, on_drag) = (sim.clone(), sim.clone(), self.on_select.clone());
        let origin_m = origin.clone();
        let origin_s = origin.clone();
        let (sim_k, on_key, selected, items) = (sim.clone(), self.on_select.clone(), self.selected, self.items.clone());
        rect()
            .maybe(!vertical, |r| r.horizontal())
            .padding(look.track_padding)
            .spacing(look.spacing)
            .corner_radius(look.track_radius)
            .background(look.track)
            .a11y_role(AccessibilityRole::RadioGroup)
            .a11y_alt(self.a11y_name.clone())
            .on_sized({
                let sim = sim.clone();
                move |e: Event<SizedEventData>| {
                    origin_s.set((e.area.min_x(), e.area.min_y()));
                    let root = (e.area.width(), e.area.height());
                    if sim.state.peek().root != root {
                        let mut st = sim.state;
                        st.write().root = root;
                    }
                }
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                if !sim_m.state.peek().pressed {
                    return;
                }
                let (at, (ox, oy)) = (e.global_location(), origin_m.get());
                let mut st = sim_m.state;
                st.write().moved_to(at.x as f32 - ox, at.y as f32 - oy);
                sim_m.wake();
            })
            .on_global_pointer_up(move |_| {
                if !sim_u.state.peek().pressed {
                    return;
                }
                let mut st = sim_u.state;
                let pick = st.write().up(false);
                sim_u.wake();
                if let Some(i) = pick {
                    on_drag.call(i);
                }
            })
            // Arrow keys move the selection; a key moves it at once.
            .on_key_down(move |e: Event<KeyboardEventData>| {
                let Some(at) = selected else { return };
                let next = match e.key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => (0..at).rev().find(|&i| !items[i].disabled),
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => (at + 1..items.len()).find(|&i| !items[i].disabled),
                    _ => None,
                };
                if let Some(i) = next {
                    let mut st = sim_k.state;
                    st.write().by_key = true;
                    on_key.call(i);
                }
            })
            .children(rows)
            .children(lens.unwrap_or_default())
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Travel {
        let mut t = Travel::default();
        t.boxes = (0..4).map(|i| LBox { x: 4. + 31. + i as f32 * 66., y: 20., w: 62., h: 32., r: None }).collect();
        t.selected = Some(1);
        t.sync(false);
        t
    }

    #[test]
    fn the_lens_travels_clear_and_lands() {
        let mut t = track();
        t.selected = Some(3);
        t.sync(true);
        assert!(t.active && t.target.unwrap().x > t.mx.x);
        let mut clear = 0f32;
        let mut frames = 0;
        while t.step(1. / 60.) {
            clear = clear.max(t.press.x);
            frames += 1;
            assert!(frames < 600);
        }
        assert!(clear > 0.5, "clear while it travels: {clear}");
        assert!(!t.active && !t.moving, "handed back to the highlight");
    }

    #[test]
    fn a_held_press_grows_glass_apart_and_a_drag_chooses() {
        let mut t = track();
        t.down(3, 233., 20., false);
        assert!(!t.active);
        for _ in 0..8 {
            t.step(1. / 60.);
        }
        assert!(t.apart && t.active, "the glass appears under the held press");
        t.moved_to(150., 20.);
        assert_eq!(t.up(false), Some(2), "dragged to the third option");
    }

    #[test]
    fn a_press_that_chooses_nothing_goes_out() {
        let mut t = track();
        t.down(3, 233., 20., false);
        for _ in 0..8 {
            t.step(1. / 60.);
        }
        assert_eq!(t.up(false), None);
        for _ in 0..120 {
            t.step(1. / 60.);
        }
        assert!(!t.active && !t.apart && t.highlight() == 1.);
    }
}
