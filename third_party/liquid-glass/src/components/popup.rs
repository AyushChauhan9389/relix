//! Stretch / Open: the gooey popup (glass-popup.tsx), the building block of Select, Dropdown Menu,
//! Popover and Menu. A surface and the control that opens it are one body of liquid glass: the
//! surface swells out of the whole control, a neck gathers between them, thins and snaps, both
//! halves take the jolt, and the options come in one after another. Closing is the same motion
//! played backwards. `Morph`: the control itself becomes the surface. `Grow`: the control's
//! outline grows into the surface's.
//!
//! The motion (`Popup`) is the web kit's `createMorph`, statement for statement, in the trigger's
//! own px (its top left is 0, 0). What the web writes as CSS on every frame is computed here and
//! drawn by the component below: the shape goes to the glass, the rest to the content.

use std::{
    cell::Cell,
    f32::consts::PI,
    rc::Rc,
    sync::OnceLock,
};

use freya::prelude::*;

use crate::engine::{
    Blob as LensBlob, BlobMaterial, DESIGN_HEIGHT, Fade, Halo, HaloAround, Lens, LensGlow, Neck, Reflection, Refraction, Rgb, Sim,
    Spring, Tune, ease_out, lerp, smooth, springs, step, use_sim,
};

// ---------------------------------------------------------------- engine.ts constants
// shortcut: GOOEY, MORPH, MENU and the GLOW sets belong in engine/constants.rs; kept here until
// that module exists (engine/ is not this port's to edit).

/// engine.ts GOOEY: the stretching popup. These values are the look: do not tune them casually.
pub(crate) mod gooey {
    pub const WEIGHT: f32 = 6.;
    pub const OPEN_SPEED: f32 = 11.;
    pub const OPEN_DAMPING: f32 = 1.;
    pub const CLOSE_SPEED: f32 = 26.;
    pub const DETACH_AT: f32 = 0.1;
    pub const SNAP_SPEED: f32 = 5.6;
    pub const NECK_SOFTNESS: f32 = 50.;
    pub const NECK_PULL: f32 = 11.;
    pub const KICK: f32 = 6.;
    pub const RECOIL_SPEED: f32 = 4.;
    pub const RECOIL_DAMPING: f32 = 1.;
    pub const TRIGGER_JOLT: f32 = 0.;
    pub const PANEL_JOLT: f32 = 0.;
    pub const TRIGGER_SAG: f32 = 6.;
    pub const ITEMS_AT: f32 = 0.85;
    pub const ITEMS_GAP: f32 = 0.06;
    pub const ITEMS_FADE: f32 = 0.22;
    pub const SMALL_NECK_SOFTNESS: f32 = 14.;
    pub const SMALL_EDGE_FADE: f32 = 1.;
    pub const SMALL_EDGE_REACH: f32 = 0.5;
    pub const SMALL_NECK: f32 = 0.6;
    pub const SMALL_NECK_WIDE: f32 = 1.2;
}

/// engine.ts MORPH: the control that becomes its surface.
pub(crate) mod morph {
    pub const OPEN_SPEED: f32 = 30.;
    pub const OPEN_DAMPING: f32 = 1.;
    pub const CROSS_SPEED: f32 = 16.;
    pub const CROSS_DAMPING: f32 = 0.58;
    pub const PINCH: f32 = 0.;
    pub const CALM_SPEED: f32 = 12.;
    pub const CLOSE_PACE: f32 = 1.7;
    pub const LABEL_OUT: f32 = 0.02;
    pub const CONTENT_FADE: f32 = 0.75;
    // LABEL_BLUR 0 and CONTENT_BLUR 5.5: Freya has no blur on content (not ported).
    pub const ZOOM: f32 = 1.;
    pub const GOOEY: f32 = 0.;
    pub const SOFTNESS: f32 = 40.;
    pub const SEED: f32 = 1.;
    pub const CORNERS_FROM: f32 = 0.3;
    pub const WEIGHT: f32 = 8.;
    pub const KICK: f32 = 8.;
    pub const SWING_SPEED: f32 = 17.5;
    pub const SWING_DAMPING: f32 = 0.6;
    pub const THROW: f32 = 80.;
    pub const OPEN_DELAY: f32 = 0.1;
    pub const DROP: f32 = 60.;
    pub const DROP_DELAY: f32 = 0.2;
    pub const DROP_SPEED: f32 = 9.;
    pub const DROP_DAMPING: f32 = 1.;
    pub const CLOSE_DELAY: f32 = 0.;
    pub const CLOSE_SOFT: f32 = 1.;
    pub const CLOSE_SPEED: f32 = 14.;
    pub const CLOSE_FADE: f32 = 0.12;
    pub const CLOSE_GLOW_REACH: f32 = 1.;
    pub const CLOSE_KICK: f32 = 1.;
    pub const FROST_FROM: f32 = 0.;
    pub const FROST_TO: f32 = 0.05;
}

/// engine.ts MENU: the control whose glass grows into its menu.
pub(crate) mod menu {
    pub const OPEN: f32 = 0.94;
    pub const OPEN_BOUNCE: f32 = 0.18;
    pub const CLOSE: f32 = 0.56;
    pub const CLOSE_BOUNCE: f32 = 0.1;
    pub const LEAD: f32 = 1.6;
    pub const FOLLOW: f32 = 1.4;
    pub const ROUND: f32 = 0.34;
    pub const ROUND_FROM: f32 = 0.35;
    pub const ROUND_UNTIL: f32 = 0.8;
    pub const LABEL_FROM: f32 = 0.02;
    pub const LABEL_TO: f32 = 0.3;
    // LABEL_BLUR 3: Freya has no blur on content (not ported).
    pub const CONTENT_FROM: f32 = 0.4;
    pub const CONTENT_TO: f32 = 0.9;
    pub const CLOSE_FADE: f32 = 0.12;
    // CONTENT_BLUR 6: not ported, as above.
    pub const FROST_FROM: f32 = 0.;
    pub const FROST_TO: f32 = 0.3;
}

/// engine.ts GLOW: the light a press lets into a button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlowTune {
    pub amount: f32,
    pub stack: f32,
    pub select: f32,
    pub select_reach: f32,
    pub select_spread: f32,
    pub select_leave: f32,
    pub reach: f32,
    pub spread: f32,
    pub hold: f32,
    pub rise_speed: f32,
    pub fade_speed: f32,
    pub spread_speed: f32,
    pub cover: f32,
    pub cover_until: f32,
    pub cover_fade_speed: f32,
    pub halo: f32,
}

pub(crate) const GLOW: GlowTune = GlowTune {
    amount: 3.55,
    stack: 3.,
    select: 0.45,
    select_reach: 1.6,
    select_spread: 1.2,
    select_leave: 0.5,
    reach: 1.65,
    spread: 3.,
    hold: 0.2,
    rise_speed: 60.,
    fade_speed: 5.5,
    spread_speed: 5.,
    cover: 0.9,
    cover_until: 0.1,
    cover_fade_speed: 10.,
    halo: 0.35,
};
pub(crate) const GLOW_SMALL: GlowTune = GlowTune { reach: 0.7, spread: 0.7, rise_speed: 24., cover_until: 0.5, ..GLOW };
pub(crate) const MORPH_GLOW: GlowTune = GlowTune { stack: 3.5, hold: 0.5, ..GLOW };
pub(crate) const MORPH_GLOW_SMALL: GlowTune = GlowTune { stack: MORPH_GLOW.stack, hold: MORPH_GLOW.hold, ..GLOW_SMALL };

impl GlowTune {
    fn mix(a: Self, b: Self, t: f32) -> Self {
        let l = |x: f32, y: f32| lerp(x, y, t);
        Self {
            amount: l(a.amount, b.amount),
            stack: l(a.stack, b.stack),
            select: l(a.select, b.select),
            select_reach: l(a.select_reach, b.select_reach),
            select_spread: l(a.select_spread, b.select_spread),
            select_leave: l(a.select_leave, b.select_leave),
            reach: l(a.reach, b.reach),
            spread: l(a.spread, b.spread),
            hold: l(a.hold, b.hold),
            rise_speed: l(a.rise_speed, b.rise_speed),
            fade_speed: l(a.fade_speed, b.fade_speed),
            spread_speed: l(a.spread_speed, b.spread_speed),
            cover: l(a.cover, b.cover),
            cover_until: l(a.cover_until, b.cover_until),
            cover_fade_speed: l(a.cover_fade_speed, b.cover_fade_speed),
            halo: l(a.halo, b.halo),
        }
    }
}

// ---------------------------------------------------------------- glass-popup.tsx constants

/// The control is GlassButton's glass: its tint, no frost.
const TINT: f32 = 0.6;
/// The surface wears the glass of everything that opens over the page (glass-dialog.tsx too): a
/// 60% tint, white on a light page and black on a dark one, a 10.25 px frost that lets 11% of the
/// sharp page through and is a little heavier at the rim, 1.5 times as vivid, a bend close to the edge.
struct Card {
    tint: f32,
    dark_tint: f32,
    dark: Rgb,
    blur: f32,
    frost_mix: f32,
    frost_edge: f32,
    saturation: f32,
    bend_curve: f32,
    bend_depth: f32,
}
const CARD: Card = Card {
    tint: 0.6,
    dark_tint: 0.6,
    dark: [0., 0., 0.],
    blur: 10.25,
    frost_mix: 0.89,
    frost_edge: 1.15,
    saturation: 1.5,
    bend_curve: 12.,
    bend_depth: 0.7,
};
/// The surface has no light of its own: this 0.3 px line draws its edge (black at 8% on light
/// glass, white at 79% on dark).
struct Line {
    alpha: f32,
    dark_alpha: f32,
    width: f32,
}
const LINE: Line = Line { alpha: 0.08, dark_alpha: 0.79, width: 0.3 };
/// Room around the trigger's own canvas.
const TRIGGER_PAD: f32 = 16.;
/// Room around the popup's canvas.
const PAD: f32 = 28.;
const PAD_BOTTOM: f32 = 56.;
/// Closing, a stretching surface's list is gone this long (seconds) after the close begins.
const LIST_OUT: f32 = 0.07;
/// The bridge forms fast; once the thread has broken, what is left of the tension lets go at once.
const ATTACH: Spring = Spring { omega: 28., zeta: 1. };
const LET_GO: Spring = Spring { omega: 16., zeta: 1. };
/// How far through the opening the near edge has crossed the gap, and the list shows.
const NEAR_EDGE: f32 = 0.3;
/// Closed, the control answers the pointer as GlassButton does.
const PRESS_SCALE: f32 = 1.08;
const HOVER_SCALE: f32 = 1.04;
const HOVER_GROW: f32 = 0.08;
const MAX_GROW_PX: f32 = 6.;
/// Once the popup is back inside it, the control swells as if hovered for this long (seconds).
const SETTLE: f32 = 0.16;
/// A morphing control lights up as it takes its surface back: this much of a press.
const SETTLE_GLOW: f32 = 0.7;
/// Each letter of a returning label: how long it takes (seconds), how long after the one before it starts.
const LETTER: (f32, f32) = (0.4, 0.01);
/// A morphing surface's content follows each side of the glass, at most this much off its even size.
const MAX_STRETCH: f32 = 1.06;

// ---------------------------------------------------------------- maths

pub(crate) fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

/// A spring as the web kit keeps it: position and velocity.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Sp {
    pub x: f32,
    pub v: f32,
}

impl Sp {
    /// engine.ts `stepSpring`: true while it moves.
    fn to(&mut self, target: f32, s: Spring, dt: f32) -> bool {
        !step(&mut self.x, &mut self.v, target, s, dt)
    }
    fn zero(&mut self) {
        *self = Self::default();
    }
}

fn spring(omega: f32, zeta: f32) -> Spring {
    Spring { omega, zeta }
}

/// How much (0–1) a box `ox, oy` off the glass's middle, `w × h` half its size, must shrink to lie
/// inside the rounded glass (half sizes `hx, hy`, corner radius `r`).
pub(crate) fn fit_in(hx: f32, hy: f32, r: f32, ox: f32, oy: f32, w: f32, h: f32) -> f32 {
    let r = r.min(hx).min(hy);
    let inside = |k: f32| {
        let dx = (ox * k).abs() + w * k;
        let dy = (oy * k).abs() + h * k;
        if dx > hx + 0.5 || dy > hy + 0.5 {
            return false;
        }
        let qx = dx - (hx - r);
        let qy = dy - (hy - r);
        qx <= 0. || qy <= 0. || qx * qx + qy * qy <= (r + 0.5) * (r + 0.5)
    };
    if inside(1.) {
        return 1.;
    }
    let (mut lo, mut hi) = (0.2f32, 1f32);
    for _ in 0..12 {
        let mid = (lo + hi) / 2.;
        if inside(mid) { lo = mid } else { hi = mid }
    }
    lo
}

/// Debugging aid: `LIQUID_GLASS_SLOWMO=4` plays every popup four times slower.
fn slowmo() -> f32 {
    static S: OnceLock<f32> = OnceLock::new();
    *S.get_or_init(|| std::env::var("LIQUID_GLASS_SLOWMO").ok().and_then(|v| v.parse().ok()).filter(|v: &f32| *v > 0.).unwrap_or(1.))
}

// ---------------------------------------------------------------- the motion

/// How the surface comes out. `Stretch`: it swells out of the control and holds on by a neck that
/// thins and snaps. `Morph`: the control itself becomes the surface, which lies over it. `Grow`:
/// the control's glass grows into the surface and shrinks back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlassPopupOpening {
    Stretch,
    Morph,
    Grow,
}

/// With `Morph`, which way the surface comes into place: `Top`, the control is thrown down and
/// the surface comes down from above; `Bottom`, the other way up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlassPopupFrom {
    Top,
    Bottom,
}

/// A box in the trigger's px: left, top, width, height.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Area {
    pub l: f32,
    pub t: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    fn r(&self) -> f32 {
        self.l + self.w
    }
    fn b(&self) -> f32 {
        self.t + self.h
    }
    fn cx(&self) -> f32 {
        self.l + self.w / 2.
    }
    fn cy(&self) -> f32 {
        self.t + self.h / 2.
    }
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    t: f32,
    open: f32,
    bridge: f32,
    rc: f32,
    reveal: f32,
    snapped: bool,
    cross: f32,
    calm: f32,
    drop: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Body {
    pub cx: f32,
    pub cy: f32,
    pub hx: f32,
    pub hy: f32,
}

/// The second box melted into the body (GlassLens `blob`), from the body's centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Blob {
    pub x: f32,
    pub y: f32,
    pub hx: f32,
    pub hy: f32,
    pub r: f32,
    pub k: f32,
    pub neck: (f32, f32),
    pub fade: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MorphBox {
    pub cx: f32,
    pub cy: f32,
    pub hx: f32,
    pub hy: f32,
    pub r: f32,
    pub zoom_x: f32,
    pub zoom_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GrowBox {
    pub cx: f32,
    pub cy: f32,
    pub hx: f32,
    pub hy: f32,
    pub r: f32,
}

/// The light of a press, from the control's centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lit {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub amount: f32,
    pub blob: bool,
    pub spill: f32,
}

/// Everything a frame draws (glass-popup.tsx `measure`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    pub c: Option<Area>,
    pub list: Option<Area>,
    pub sc: f32,
    pub body: Body,
    pub blob: Option<Blob>,
    pub t: f32,
    pub card: f32,
    pub out: f32,
    pub sway: (f32, f32, f32),
    pub ride: f32,
    pub lit: Option<Lit>,
    pub morph: Option<MorphBox>,
    pub grow: Option<GrowBox>,
    pub parted: bool,
}

/// The shared physics and shape of one popup (glass-popup.tsx `createMorph`).
pub(crate) struct Popup {
    morphs: bool,
    grows: bool,
    way: f32,

    // What the page tells it.
    pub goal: bool,
    pub size: (f32, f32),
    pub panel: Option<Area>,
    pub list: Option<Area>,
    pub count: usize,
    pub panel_radius: f32,
    pub hovered: bool,
    pub pressed: bool,
    /// The content is on the page (UI SDK keeps it mounted until the glass is back in).
    pub mounted: bool,
    /// Where the surface lies, and its padding: the panel's box follows from the list's size.
    pub placement: Option<(GlassPopupPlacement, f32)>,

    open: Sp,
    bridge: Sp,
    recoil: Sp,
    cross: Sp,
    calm: Sp,
    drop: Sp,
    waited: f32,
    lingered: f32,
    landed: bool,
    sw_press: Sp,
    sw_x: Sp,
    sw_y: Sp,
    sw_scale: Sp,
    glow: Sp,
    glow_spread: Sp,
    glow_at: (f32, f32),
    glow_hold: f32,
    glow_wide: bool,
    glow_list: bool,
    glow_small: f32,
    glow_level: f32,
    settle: f32,
    was_shut: bool,
    moving: bool,
    joined: bool,
    was_joined: bool,
    pushed: bool,
    snapped: bool,
    rec: Vec<Frame>,
    rec_t: f32,
    rewind: Option<f32>,
    dir: f32,
    rebounding: bool,

    /// The list's reveal (seconds since the first option started) and how much of it shows.
    pub reveal: f32,
    pub out: f32,
    /// `--glass-items`: how far the queue of options has got.
    pub items: f32,
    /// A morphing control's label is coming back letter by letter: seconds since it started.
    pub letters: Option<f32>,
    pub shape: Option<Shape>,
}

impl Popup {
    pub fn new(opening: GlassPopupOpening, from: GlassPopupFrom) -> Self {
        Self {
            morphs: opening == GlassPopupOpening::Morph,
            grows: opening == GlassPopupOpening::Grow,
            way: if from == GlassPopupFrom::Bottom { -1. } else { 1. },
            goal: false,
            size: (0., 0.),
            panel: None,
            list: None,
            count: 0,
            panel_radius: 24.,
            hovered: false,
            pressed: false,
            mounted: false,
            placement: None,
            open: Sp::default(),
            bridge: Sp::default(),
            recoil: Sp::default(),
            cross: Sp::default(),
            calm: Sp::default(),
            drop: Sp::default(),
            waited: 0.,
            lingered: 0.,
            landed: false,
            sw_press: Sp::default(),
            sw_x: Sp::default(),
            sw_y: Sp::default(),
            sw_scale: Sp { x: 1., v: 0. },
            glow: Sp::default(),
            glow_spread: Sp::default(),
            glow_at: (0., 0.),
            glow_hold: 0.,
            glow_wide: false,
            glow_list: false,
            glow_small: 0.,
            glow_level: 0.,
            settle: 0.,
            was_shut: true,
            moving: false,
            joined: false,
            was_joined: false,
            pushed: false,
            snapped: false,
            rec: vec![],
            rec_t: 0.,
            rewind: None,
            dir: 1.,
            rebounding: false,
            reveal: 0.,
            out: 0.,
            items: 0.,
            letters: None,
            shape: None,
        }
    }

    fn panel_rect(&self) -> Option<Area> {
        self.panel.filter(|c| self.mounted && c.w > 2. && c.h > 2.)
    }

    /// The closing popup leaves the moment the glass is back inside the trigger.
    fn release(&mut self) {
        self.mounted = false;
    }

    /// One frame: the springs, then the shape both canvases draw. True while anything moves.
    pub fn frame(&mut self, dt: f32) -> bool {
        self.place();
        if self.goal {
            self.mounted = true;
        }
        let morphing = self.advance(dt);
        let swell = self.step_swell(dt);
        let letters = self.step_letters(dt);
        self.shape = self.measure();
        swell || morphing || letters
    }

    /// The surface's box, from the list's size and where it lies against the control.
    fn place(&mut self) {
        let Some((placement, pad)) = self.placement else { return };
        let (w, h) = self.size;
        self.panel = self.list.map(|l| {
            let (cw, ch) = (l.w + 2. * pad, l.h + 2. * pad);
            let (cl, ct) = match placement {
                GlassPopupPlacement::Below(gap) => ((w - cw) / 2., h + gap),
                GlassPopupPlacement::Over => ((w - cw) / 2., (h - ch) / 2.),
            };
            Area { l: cl, t: ct, w: cw, h: ch }
        });
        if let (Some(c), Some(l)) = (self.panel, self.list.as_mut()) {
            l.l = c.l + pad;
            l.t = c.t + pad;
        }
    }

    fn step_letters(&mut self, dt: f32) -> bool {
        let Some(at) = self.letters.as_mut() else { return false };
        *at += dt;
        *at < LETTER.0 + LETTER.1 * 64.
    }

    fn smallness(width: f32, height: f32) -> f32 {
        1. - smooth(2., 2.4, width / height.max(1.))
    }

    /// The light's values for this control: the wide set, the small set, a blend in between.
    fn glow_tune(&self) -> GlowTune {
        let (wide, small) = if self.morphs { (MORPH_GLOW, MORPH_GLOW_SMALL) } else { (GLOW, GLOW_SMALL) };
        if self.glow_small <= 0. {
            return wide;
        }
        if self.glow_small >= 1. {
            return small;
        }
        GlowTune::mix(wide, small, self.glow_small)
    }

    /// Light at `at` (from the control's centre, px), or at its centre. `gain` dims it; a point in
    /// the list is not held to the control's box. `wide`: the press that opens the surface.
    pub fn light(&mut self, at: Option<(f32, f32)>, gain: f32, in_list: bool, wide: Option<bool>) {
        let mut wide = wide.unwrap_or(!in_list && !self.goal);
        if self.grows && in_list {
            return;
        }
        if self.grows {
            wide = false;
        }
        let (w, h) = self.size;
        if self.glow.x < 0.08 {
            self.glow_spread.zero();
        }
        let reach = if in_list { f32::INFINITY } else { 0.5 };
        self.glow_at = match at {
            None => (0., 0.),
            Some((x, y)) => (x.clamp(-w * reach, w * reach), y.clamp(-h * reach, h * reach)),
        };
        self.glow_small = Self::smallness(w, h);
        let tune = self.glow_tune();
        self.glow_level = (self.glow.x.max(0.) + gain * if in_list { tune.select } else { 1. }).min(tune.stack);
        self.glow_wide = wide;
        self.glow_list = in_list;
        self.glow_hold = tune.hold;
    }

    fn step_glow(&mut self, dt: f32) -> bool {
        let opening = self.glow_wide && self.goal;
        let tune = self.glow_tune();
        let on = if opening { self.open.x < tune.cover_until } else { self.pressed || self.glow_hold > 0. };
        self.glow_hold = (self.glow_hold - dt).max(0.);
        let omega = if on { tune.rise_speed } else if opening { tune.cover_fade_speed } else { tune.fade_speed };
        let a = self.glow.to(if on { self.glow_level } else { 0. }, spring(omega, 1.), dt);
        let b = self.glow_spread.to(if on || self.glow.x > 0.004 { 1. } else { 0. }, spring(tune.spread_speed, 1.), dt);
        self.glow_hold > 0. || a || (b && self.glow.x > 0.004)
    }

    fn max_scale(&self) -> f32 {
        1. + (2. * MAX_GROW_PX) / self.size.0.max(1.)
    }

    /// Hover swells the control and press grows it, as GlassLayer does; an open popup holds it still.
    fn step_swell(&mut self, dt: f32) -> bool {
        let shut = !self.goal && self.open.x < 0.004;
        if shut && !self.was_shut {
            if !(self.morphs && morph::CLOSE_SOFT > 0.5) {
                self.settle = SETTLE;
            }
            if self.morphs && morph::CLOSE_SOFT <= 0.5 && self.glow.x < SETTLE_GLOW {
                self.light(None, SETTLE_GLOW - self.glow.x.max(0.), false, Some(false));
            }
            if self.morphs {
                self.letters = Some(0.);
            }
        }
        if !shut {
            self.letters = None;
        }
        self.was_shut = shut;
        let greeting = self.settle > 0.;
        self.settle = (self.settle - dt).max(0.);
        let hov = if (self.hovered || greeting) && shut { 1. } else { 0. };
        let down = self.pressed && shut;
        let target = if down {
            PRESS_SCALE.min(self.max_scale())
        } else if hov > 0. {
            HOVER_SCALE.min(self.max_scale())
        } else {
            1.
        };
        let a = self.sw_press.to(if down { 1. } else { 0. }, springs::PRESS, dt);
        let b = self.sw_x.to(hov, springs::HOVER_X, dt);
        let c = self.sw_y.to(hov, springs::HOVER_Y, dt);
        let d = self.sw_scale.to(target, springs::PRESS, dt);
        let e = self.step_glow(dt);
        a || b || c || d || e || greeting
    }

    /// The list comes in once the panel is open, one option after another; closing fades them out together.
    fn step_items(&mut self, goal: f32, dt: f32, still: bool, fixed: Option<f32>) -> bool {
        if self.grows {
            let follows = if still { goal } else { smooth(menu::CONTENT_FROM, menu::CONTENT_TO.max(menu::CONTENT_FROM + 0.01), clamp01(self.open.x)) };
            self.out = if !still && goal == 0. { follows.min((self.out - dt / menu::CLOSE_FADE.max(0.01)).max(0.)) } else { follows };
            self.reveal = if self.out > 0. { 99. } else { 0. };
        } else if self.morphs {
            let follows = if still { goal } else { smooth(0., morph::CONTENT_FADE.max(0.01), clamp01(self.calm.x)) };
            self.out = if !still && goal == 0. && morph::CLOSE_SOFT > 0.5 { follows.min((self.out - dt / morph::CLOSE_FADE.max(0.01)).max(0.)) } else { follows };
            self.reveal = if self.out > 0. { 99. } else { 0. };
        } else if let Some(fixed) = fixed {
            self.reveal = fixed;
            self.out = (self.out - dt / LIST_OUT).max(0.);
        } else if still {
            self.reveal = if goal > 0. { 99. } else { 0. };
            self.out = goal;
        } else if goal > 0. {
            self.out = 1.;
            if self.open.x > gooey::ITEMS_AT {
                self.reveal = (self.reveal + dt).min(99.);
            }
        } else {
            self.out = (self.out - dt / LIST_OUT).max(0.);
            if self.out == 0. {
                self.reveal = 0.;
            }
        }
        // The last place in the queue is count − 1 (`--glass-i`), so max(lastPlace, count) = count.
        let fade = gooey::ITEMS_FADE.max(0.01);
        let all = self.count as f32 * gooey::ITEMS_GAP;
        self.items = if self.reveal == 0. { 0. } else { self.reveal.min(all + fade) };
        let arriving = !self.morphs && !self.grows && (goal > 0. || fixed.is_some()) && self.reveal < all + gooey::ITEMS_FADE;
        if self.morphs || self.grows {
            false
        } else if goal > 0. {
            arriving
        } else {
            self.out > 0.
        }
    }

    /// How far (0–1) option `i` has come in: `--glass-in`.
    pub fn item_in(&self, i: usize) -> f32 {
        clamp01((self.items - i as f32 * gooey::ITEMS_GAP) / gooey::ITEMS_FADE.max(0.01))
    }

    /// A morphing surface has just gone back in, and its way in carries the control on.
    fn rebound(&mut self) {
        if !self.morphs || morph::CLOSE_SOFT > 0.5 {
            return;
        }
        let from = self.panel_rect().map_or(0., |c| c.cy() - self.size.1 / 2.);
        self.recoil.x = 0.;
        self.recoil.v = (if from < -4. { 1. } else { -1. }) * morph::KICK * morph::CLOSE_KICK / morph::WEIGHT.max(0.1);
        self.rebounding = self.recoil.v != 0.;
    }

    fn advance(&mut self, dt: f32) -> bool {
        let goal = if self.goal { 1. } else { 0. };
        let live = self.panel_rect().is_some();
        if goal > 0. && self.open.x == 0. && !self.pushed {
            // Opened without a press (the keyboard): the light starts at the control's centre.
            if !self.pressed && self.glow_hold == 0. && self.glow.x < 0.08 {
                self.light(None, 1., false, Some(true));
            }
            self.rec.clear();
            self.rec_t = 0.;
        }
        if self.grows {
            self.pushed = goal > 0.;
            if goal > 0. && !live {
                self.moving = true;
                return true;
            }
            // One spring, both ways: turned round half way, it carries on from where it is.
            let s = if goal > 0. {
                spring(2. * PI / menu::OPEN.max(0.05), 1. - menu::OPEN_BOUNCE.clamp(0., 0.95))
            } else {
                spring(2. * PI / menu::CLOSE.max(0.05), 1. - menu::CLOSE_BOUNCE.clamp(0., 0.95))
            };
            self.moving = self.open.to(goal, s, dt);
            self.step_items(goal, dt, false, None);
            if goal == 0. && self.open.x <= 0.012 && self.open.v.abs() <= 0.15 {
                self.open.zero();
                if !self.landed {
                    self.landed = true;
                    self.step_items(0., dt, true, None);
                    self.release();
                }
                self.moving = false;
            } else {
                self.landed = false;
            }
            return self.moving;
        }
        if goal > 0. {
            self.lingered = 0.;
            self.rebounding = false;
        } else if self.morphs && self.rewind.is_none() && self.open.x > 0.004 && self.lingered < morph::CLOSE_DELAY {
            self.lingered += dt;
            self.moving = true;
            return true;
        }
        // Closing is the opening played backwards: the same frames, in reverse.
        let soft = self.morphs && morph::CLOSE_SOFT > 0.5;
        if goal == 0. && self.rewind.is_none() && self.rec.len() > 1 && self.open.x > 0.004 && !soft {
            // Skip the settled tail, where nothing visible is left to undo.
            let shown = self.count as f32 * gooey::ITEMS_GAP + gooey::ITEMS_FADE;
            let morphs = self.morphs;
            let rested = |f: &Frame| {
                if morphs {
                    (f.open - 1.).abs() < 0.012 && (f.cross - 1.).abs() < 0.012 && f.calm > 0.95 && f.rc.abs() < 0.01 && f.drop > 0.995
                } else {
                    f.open >= 0.995 && f.bridge <= 0.02 && f.reveal >= shown
                }
            };
            let mut i = self.rec.len() - 1;
            while i > 0 && rested(&self.rec[i]) {
                i -= 1;
            }
            self.rewind = Some(self.rec[(i + 1).min(self.rec.len() - 1)].t);
        }
        if goal > 0. && let Some(at) = self.rewind {
            // Reopened on the way back: the opening carries on from this very frame.
            self.rec.retain(|f| f.t <= at);
            self.rec_t = at;
            self.rewind = None;
            self.open.v = 0.;
            self.cross.v = 0.;
            self.calm.v = 0.;
            self.bridge.v = 0.;
            self.recoil.v = 0.;
            self.pushed = self.open.x > 0.02;
        }
        if let Some(rewind) = self.rewind {
            let rewind = rewind - dt * if self.morphs { morph::CLOSE_PACE } else { gooey::CLOSE_SPEED / gooey::OPEN_SPEED.max(0.1) };
            if rewind <= 0. {
                self.rewind = None;
                self.rec.clear();
                for s in [&mut self.open, &mut self.cross, &mut self.calm, &mut self.drop, &mut self.bridge, &mut self.recoil] {
                    s.zero();
                }
                self.pushed = false;
                self.snapped = false;
                self.was_joined = false;
                self.step_items(0., dt, true, None);
                self.rebound();
                self.release();
                self.moving = self.rebounding;
                return self.moving;
            }
            self.rewind = Some(rewind);
            let mut j = self.rec.len() - 2;
            while j > 0 && self.rec[j].t > rewind {
                j -= 1;
            }
            let (f0, f1) = (self.rec[j], self.rec[j + 1]);
            let u = clamp01((rewind - f0.t) / (f1.t - f0.t).max(1e-4));
            self.open.x = lerp(f0.open, f1.open, u);
            self.bridge.x = lerp(f0.bridge, f1.bridge, u);
            self.recoil.x = lerp(f0.rc, f1.rc, u);
            self.cross.x = lerp(f0.cross, f1.cross, u);
            self.calm.x = lerp(f0.calm, f1.calm, u);
            self.drop.x = lerp(f0.drop, f1.drop, u);
            self.drop.v = 0.;
            self.open.v = 0.;
            self.cross.v = 0.;
            self.calm.v = 0.;
            self.bridge.v = 0.;
            self.recoil.v = 0.;
            self.snapped = f0.snapped;
            self.was_joined = self.joined;
            self.step_items(0., dt, false, Some(lerp(f0.reveal, f1.reveal, u)));
            self.moving = true;
            return true;
        }
        if self.morphs {
            return self.advance_morph(goal, soft, dt);
        }
        let weight = gooey::WEIGHT.max(0.1);
        let kick = gooey::KICK / weight;
        let m1 = self.open.to(
            goal,
            if goal > 0. { spring(gooey::OPEN_SPEED, gooey::OPEN_DAMPING) } else { spring(gooey::CLOSE_SPEED, 0.7) },
            dt,
        );
        let attached = live && (goal == 0. || self.open.x < gooey::DETACH_AT);
        let m2 = self.bridge.to(
            if attached { 1. } else { 0. },
            if attached || goal == 0. {
                ATTACH
            } else if self.snapped {
                LET_GO
            } else {
                spring(gooey::SNAP_SPEED, 1.)
            },
            dt,
        );
        // Jolts: the panel pushing out, the neck snapping, the panel bumping back in.
        if goal > 0. && !self.pushed && self.open.x > 0.02 {
            self.pushed = true;
            self.recoil.v += kick * 0.5;
        }
        if goal == 0. {
            self.pushed = false;
            self.snapped = false;
        }
        if self.was_joined && !self.joined && goal > 0. && !self.snapped {
            self.snapped = true;
            self.recoil.v += kick;
        }
        if !self.was_joined && self.joined && goal == 0. {
            self.recoil.v += kick * 0.5;
        }
        self.was_joined = self.joined;
        let mut m3 = self.recoil.to(0., spring(gooey::RECOIL_SPEED / weight.sqrt(), gooey::RECOIL_DAMPING.min(0.999)), dt);
        // The jolt dies out slowly: under a fiftieth of a pixel, that is rest.
        if m3 && self.recoil.x.abs() < 0.006 && self.recoil.v.abs() < 0.02 {
            self.recoil.zero();
            m3 = false;
        }
        let m4 = self.step_items(goal, dt, false, None);
        if goal == 0. && self.open.x < 0.004 {
            self.release();
        }
        self.moving = m1 || m2 || m3 || m4;
        self.record(goal, dt);
        self.moving
    }

    fn advance_morph(&mut self, goal: f32, soft: bool, dt: f32) -> bool {
        // The control becomes the surface: two sides on two springs, and what follows calmly.
        let back = spring(if soft { morph::CLOSE_SPEED } else { morph::OPEN_SPEED * 1.5 }, 1.);
        // Its weight: the press throws the control down and it swings back.
        let heavy = morph::WEIGHT.max(0.1);
        if goal > 0. && !self.pushed {
            self.pushed = true;
            if self.open.x > 0.02 {
                self.waited = morph::OPEN_DELAY.max(morph::DROP_DELAY);
            } else {
                self.waited = 0.;
                self.recoil.v += morph::KICK / heavy;
            }
        }
        if goal == 0. {
            self.pushed = false;
        }
        // The surface waits for the throw, then opens out of the control.
        let held = goal > 0. && self.waited < morph::OPEN_DELAY;
        if goal > 0. {
            self.waited += dt;
        }
        let m1 = held || self.open.to(goal, if goal > 0. { spring(morph::OPEN_SPEED, morph::OPEN_DAMPING) } else { back }, dt);
        let m2 = held || self.cross.to(goal, if goal > 0. { spring(morph::CROSS_SPEED, morph::CROSS_DAMPING) } else { back }, dt);
        let m3 = held || self.calm.to(goal, if goal > 0. { spring(morph::CALM_SPEED, 1.) } else { back }, dt);
        // The surface comes down into place on a soft spring of its own, DROP_DELAY after the press.
        let falls = goal > 0. && self.waited >= morph::DROP_DELAY;
        let m5 = (goal > 0. && !falls)
            || self.drop.to(
                if falls { 1. } else { goal },
                if goal > 0. { spring(morph::DROP_SPEED, morph::DROP_DAMPING.min(1.)) } else { back },
                dt,
            );
        let swing = if goal > 0. || self.rebounding {
            spring(morph::SWING_SPEED / heavy.sqrt(), morph::SWING_DAMPING.min(0.999))
        } else {
            back
        };
        let mut m4 = self.recoil.to(0., swing, dt);
        if m4 && self.recoil.x.abs() < 0.006 && self.recoil.v.abs() < 0.02 {
            self.recoil.zero();
            m4 = false;
        }
        self.step_items(goal, dt, false, None);
        if goal == 0. && self.open.x.max(self.cross.x).max(self.calm.x) < 0.004 {
            // Gone in on its spring, with no opening to play back: the same reaction.
            if self.open.x != 0. || self.cross.x != 0. || self.calm.x != 0. {
                self.rebound();
                m4 = self.rebounding;
            }
            for s in [&mut self.open, &mut self.cross, &mut self.calm, &mut self.drop] {
                s.zero();
            }
            if !m4 {
                self.recoil.zero();
                self.rebounding = false;
            }
            if self.rebounding || !self.landed {
                self.release();
            }
            self.landed = !self.rebounding;
            self.moving = self.rebounding;
            return self.moving;
        }
        self.landed = false;
        self.moving = m1 || m2 || m3 || m4 || m5;
        self.record(goal, dt);
        self.moving
    }

    /// The opening as it plays, frame by frame: closing plays it back.
    fn record(&mut self, goal: f32, dt: f32) {
        if goal > 0. && self.moving && self.rec.len() < 1500 {
            self.rec_t += dt;
            self.rec.push(Frame {
                t: self.rec_t,
                open: self.open.x,
                bridge: if self.morphs { 0. } else { self.bridge.x },
                rc: self.recoil.x,
                reveal: self.reveal,
                snapped: self.snapped && !self.morphs,
                cross: if self.morphs { self.cross.x } else { 0. },
                calm: if self.morphs { self.calm.x } else { 0. },
                drop: if self.morphs { self.drop.x } else { 0. },
            });
        }
    }

    /// Everything the glass and the content need this frame, in the trigger's px.
    fn measure(&mut self) -> Option<Shape> {
        let (w, h) = self.size;
        if w < 2. || h < 2. {
            return None;
        }
        let a = Area { l: 0., t: 0., w, h };
        let sc = self.sw_scale.x.max(0.5);
        self.glow_small = Self::smallness(w, h);
        let sk = lerp(1., PRESS_SCALE.min(self.max_scale()), self.sw_press.x.clamp(-0.12, 1.15));
        let grow = h * HOVER_GROW;
        let c = self.panel_rect();
        let b = self.bridge.x.clamp(0., 1.1);
        // The jolt in steps of 1/128: its long, slow tail gives the same frame many times over.
        let thrown = (self.recoil.x * 128.).round() / 128.;
        let rc = if self.morphs { 0. } else { thrown };
        if let Some(c) = c {
            self.dir = if c.t < a.t { -1. } else { 1. };
        }
        let dir = self.dir;
        // The trigger sags towards the panel while they hold on, and jolts away when they part.
        let hold = if c.is_some() { b * smooth(0., 0.6, clamp01(self.open.x)) } else { 0. };
        let body = Body {
            cx: a.cx(),
            cy: a.cy() + dir * (gooey::TRIGGER_SAG * hold - gooey::TRIGGER_JOLT * rc) + if self.morphs { self.way * morph::THROW * thrown } else { 0. },
            hx: (a.w / 2. * sk + grow * self.sw_x.x) - 1.5 * hold + 3.2 * rc,
            hy: (a.h / 2. * sk + grow * self.sw_y.x) + hold - 2. * rc,
        };
        let mut blob = None;
        let mut out = 0.;
        self.joined = false;
        if let Some(c) = c.filter(|_| !self.morphs && !self.grows) {
            let y = self.open.x.clamp(-0.04, 1.08);
            let t = clamp01(y);
            let edge = if dir < 0. { a.t } else { a.b() };
            let panel_near = if dir < 0. { c.b() } else { c.t };
            let panel_far = if dir < 0. { c.t } else { c.b() };
            // The panel starts inside the trigger. Its near edge crosses the gap first and leans
            // back towards the trigger while the bridge holds; a jolt throws it the other way.
            let jolt = dir * gooey::PANEL_JOLT * rc * smooth(0., 0.35, t);
            let near = lerp(edge - dir * 6., panel_near - dir * gooey::NECK_PULL * b, smooth(0., NEAR_EDGE, t)) + jolt;
            let far = lerp(edge - dir, panel_far, y) + jolt * 0.5;
            let hx = lerp(a.w * 0.3, c.w / 2., y) * (1. - 0.012 * rc);
            let hy = ((far - near).abs() / 2.).max(0.5);
            out = smooth(0., 48., dir * (far - edge));
            // How small the control is: 1 for a single icon or about five letters, 0 from 2.4 times as wide as tall.
            let small = 1. - smooth(2., 2.4, a.w / a.h);
            let k = (lerp(gooey::NECK_SOFTNESS, gooey::SMALL_NECK_SOFTNESS, small) * b * smooth(0., 90., dir * (far - edge))).max(0.05);
            // Two facing edges stay bridged while the softness is over twice the gap between them.
            self.joined = k > 2. * (dir * (near - (body.cy + dir * body.hy))).max(0.);
            blob = Some(Blob {
                x: lerp(body.cx, c.cx(), t) - body.cx,
                y: (near + far) / 2. - body.cy,
                hx,
                hy,
                // Still attached, the panel is rounder: surface tension lets go as the neck does.
                r: lerp(self.panel_radius, self.panel_radius * 1.8, b).min(hx).min(hy),
                k,
                // The bridge spans the whole trigger at first and gathers into a neck at its middle.
                neck: (0., (a.w * lerp(0.2, 0.6, clamp01(b))).max(small * a.h * lerp(gooey::SMALL_NECK, gooey::SMALL_NECK_WIDE, clamp01(b)))),
                fade: (clamp01(gooey::SMALL_EDGE_FADE) * small, gooey::SMALL_EDGE_REACH),
            });
        }
        let mut morph_box = None;
        if let (Some(c), true) = (c, self.morphs) {
            // The side that has further to go leads, on `open`; the other follows on `cross`.
            let tall = (c.h - a.h).abs() >= (c.w - a.w).abs();
            let (lead, follow) = (self.open.x, self.cross.x);
            let lean = (1. - morph::PINCH * (lead - follow)).clamp(0.5, 1.3);
            let hx = (lerp(lerp(body.hx.min(body.hy), body.hx, clamp01(morph::SEED)), c.w / 2., if tall { follow } else { lead }) * if tall { lean } else { 1. }).max(1.);
            let hy = (lerp(body.hy, c.h / 2., if tall { lead } else { follow }) * if tall { 1. } else { lean }).max(1.);
            let cx = lerp(body.cx, c.cx(), if tall { follow } else { lead });
            // As it grows it is carried DROP px above its place, and comes into it on a soft spring.
            let cy = lerp(body.cy, c.cy(), if tall { lead } else { follow }) - self.way * morph::DROP * (clamp01(lead) - self.drop.x.min(clamp01(lead)));
            // Round all the way while it grows; the surface's own corners as it settles.
            let r = lerp(hx.min(hy), self.panel_radius, smooth(morph::CORNERS_FROM.min(0.99), 1., clamp01(self.calm.x))).min(hx).min(hy);
            out = smooth(0., 48., 2. * (hx - body.hx).max(hy - body.hy));
            blob = Some(Blob {
                x: cx - body.cx,
                y: cy - body.cy,
                hx,
                hy,
                r,
                k: if morph::GOOEY > 0.5 { morph::SOFTNESS.max(0.05) } else { 0.05 },
                neck: (0., 0.),
                fade: (0., 0.),
            });
            let (fx, fy) = (hx / (c.w / 2.), hy / (c.h / 2.));
            let even = (fx * fy).sqrt();
            let zoom = |f: f32| lerp(1., (even * (f / even).clamp(1. / MAX_STRETCH, MAX_STRETCH)).clamp(0.1, 1.5), clamp01(morph::ZOOM));
            morph_box = Some(MorphBox { cx, cy, hx, hy, r, zoom_x: zoom(fx), zoom_y: zoom(fy) });
        }
        let mut grown = None;
        if let (Some(c), true) = (c, self.grows) {
            let p = self.open.x;
            // Which side leads: the one the surface lies on.
            let apart_y = c.t >= a.b() - 0.5 || c.b() <= a.t + 0.5;
            let apart_x = c.l >= a.r() - 0.5 || c.r() <= a.l + 0.5;
            let off_x = (c.cx() - body.cx).abs() / c.w.max(1.);
            let off_y = (c.cy() - body.cy).abs() / c.h.max(1.);
            let along_y = if apart_y == apart_x { off_y >= off_x } else { apart_y };
            // (Past the end the spring is followed as it is: the shape lands a little past its box.)
            let ease = |leads: bool| {
                if p >= 1. {
                    p
                } else if leads {
                    1. - (1. - p.max(0.)).powf(menu::LEAD)
                } else {
                    p.max(0.).powf(menu::FOLLOW)
                }
            };
            let (px, py) = (ease(!along_y), ease(along_y));
            let hx = lerp(body.hx, c.w / 2., px).max(0.5);
            let hy = lerp(body.hy, c.h / 2., py).max(0.5);
            let cx = lerp(body.cx, c.cx(), px);
            let cy = lerp(body.cy, c.cy(), py);
            // Corners: from the control's (a pill) to the surface's own, no tighter than ROUND of the shorter side on the way.
            let half = hx.min(hy);
            let far = clamp01(p);
            let own = lerp(body.hx.min(body.hy), self.panel_radius.min(half), far);
            let round = half.min(own.max(2. * menu::ROUND * half));
            let r = half.min(lerp(own, round, 1. - smooth(menu::ROUND_FROM, menu::ROUND_UNTIL.max(menu::ROUND_FROM + 0.01), far)));
            out = smooth(0., 48., 2. * (hx - body.hx).max(hy - body.hy));
            blob = Some(Blob { x: cx - body.cx, y: cy - body.cy, hx, hy, r, k: 0.05, neck: (0., 0.), fade: (0., 0.) });
            grown = Some(GrowBox { cx, cy, hx, hy, r });
        }
        let t = clamp01(self.open.x);
        // The surface turns into the card as the neck lets go, and back before it forms again.
        let card = match c {
            None => 0.,
            Some(_) if self.grows => smooth(menu::FROST_FROM, menu::FROST_TO.max(menu::FROST_FROM + 0.01), t),
            Some(_) if self.morphs => smooth(morph::FROST_FROM, morph::FROST_TO.max(morph::FROST_FROM + 0.01), clamp01(self.calm.x)),
            Some(_) => (1. - smooth(0., 0.35, clamp01(b))) * smooth(0.35, 0.8, t),
        };
        let sway = (body.cy - a.cy(), 1. + (3.2 * rc - 1.5 * hold) / (a.w / 2.), 1. + (hold - 2. * rc) / (a.h / 2.));
        let ride = if c.is_some() { 0.75 * dir * gooey::PANEL_JOLT * rc * smooth(0., 0.35, clamp01(self.open.x)) } else { 0. };
        // The light: around where the press landed, a little wider as it fades. The light that
        // opens the surface moves to the surface's middle and widens with it.
        let tune = self.glow_tune();
        let wide = if self.glow_wide && blob.is_some() && tune.cover > 0. { smooth(0., 1., t) } else { 0. };
        let spreading = clamp01(self.glow_spread.x);
        let carried = self.morphs && self.glow_list && morph::CLOSE_SOFT > 0.5 && !self.goal;
        let home = if carried { 1. - smooth(0., 1., t) } else { 0. };
        let reach = a.h * sc * if self.glow_list { tune.select_reach + tune.select_spread * spreading } else { tune.reach + tune.spread * spreading };
        let (bx, by, bhx, bhy) = blob.map_or((0., 0., 0., 0.), |b| (b.x, b.y, b.hx, b.hy));
        let lit = (self.glow.x > 0.004).then(|| Lit {
            x: lerp(lerp(self.glow_at.0, 0., home), bx, wide),
            y: lerp(lerp(self.glow_at.1 - sway.0, 0., home), by, wide),
            r: lerp(lerp(reach, reach.min(a.h * sc * morph::CLOSE_GLOW_REACH), home), reach.max(2. * tune.cover * bhx.hypot(bhy)), wide),
            amount: self.glow.x.max(0.) * tune.amount * if self.glow_list && !carried { smooth(tune.select_leave.min(0.99), 1., t) } else { 1. },
            blob: self.glow_wide || self.glow_list,
            spill: tune.halo,
        });
        let whole = grown.is_some() && card >= 0.999 && t >= menu::LABEL_TO;
        let parted = if self.grows {
            whole
        } else if self.morphs {
            blob.is_some() && card >= 0.999
        } else {
            card > 0. && !self.joined
        };
        Some(Shape {
            c,
            list: self.list.filter(|_| c.is_some()),
            sc,
            body,
            blob,
            t,
            card,
            out,
            sway,
            ride,
            lit,
            morph: morph_box,
            grow: grown,
            parted,
        })
    }
}

// ---------------------------------------------------------------- the component

/// Where the surface lies against its control.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum GlassPopupPlacement {
    /// Below the control, `gap` px clear of it, centred on it.
    Below(f32),
    /// Centred over the control (the kit's `OVER_CENTER`).
    Over,
}

/// What a row, a close button or a letter inside a popup reaches its popup by.
#[derive(Clone)]
pub(crate) struct PopupCtx {
    pub sim: Sim<Popup>,
    pub open: State<bool>,
    /// The trigger's top left, in window px (to turn a press into the popup's own px).
    pub origin: Rc<Cell<(f32, f32)>>,
    /// The row the pointer is on (a submenu stays open while it is its own).
    pub hovered: State<Option<usize>>,
}

impl PopupCtx {
    pub fn close(&self) {
        let mut open = self.open;
        open.set(false);
    }

    /// A choice in the list lights the surface where it lands (`light(x, y, 1, true)`).
    pub fn pick(&self, at: CursorPoint) {
        let (ox, oy) = self.origin.get();
        edit(&self.sim, |p| {
            let (w, h) = p.size;
            p.light(Some((at.x as f32 - ox - w / 2., at.y as f32 - oy - h / 2.)), 1., true, None);
        });
    }
}

/// Changes what the motion is told, and runs it.
fn edit(sim: &Sim<Popup>, f: impl FnOnce(&mut Popup)) {
    let mut state = sim.state;
    f(&mut state.write());
    sim.wake();
}

/// One gooey popup: a control and the surface it opens, as one body of glass.
///
/// The control's face is `leading`, `text` and `trailing` (with `spell`, its text comes back letter
/// by letter once a morphing surface is back in: GlassPopupText). The surface's content is
/// `items`, each one a place in the queue they arrive in.
#[derive(Clone, PartialEq)]
pub struct GlassPopup {
    pub opening: GlassPopupOpening,
    pub from: GlassPopupFrom,
    pub open: Option<State<bool>>,
    pub leading: Option<Element>,
    pub text: String,
    pub trailing: Option<Element>,
    pub spell: bool,
    /// The control's width (`None`: as wide as its face) and height, px.
    pub width: Option<f32>,
    pub height: f32,
    /// Its padding, left and right, px; `between`: face at both ends (a select) or centred.
    pub padding: (f32, f32),
    pub between: bool,
    pub font_size: f32,
    pub font_weight: FontWeight,
    pub a11y_name: String,
    pub items: Vec<Element>,
    pub placement: GlassPopupPlacement,
    /// The list's width (`None`: the control's, less the surface's padding: `matchWidth`).
    pub list_width: Option<f32>,
    pub list_gap: f32,
    /// The surface's padding and corner radius, px.
    pub surface_padding: f32,
    pub radius: f32,
    pub(crate) key: DiffKey,
}

impl GlassPopup {
    pub fn new(opening: GlassPopupOpening) -> Self {
        Self {
            opening,
            from: GlassPopupFrom::Top,
            open: None,
            leading: None,
            text: String::new(),
            trailing: None,
            spell: false,
            width: None,
            height: 48.,
            padding: (20., 20.),
            between: false,
            font_size: 15.,
            font_weight: FontWeight::MEDIUM,
            a11y_name: String::new(),
            items: vec![],
            placement: GlassPopupPlacement::Below(12.),
            list_width: None,
            list_gap: 0.,
            surface_padding: 6.,
            radius: 24.,
            key: DiffKey::None,
        }
    }
}

impl KeyExt for GlassPopup {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// shortcut: the page under every popup is the docs' dark tile; the web reads it (`readColours`,
/// `surfaceColorOf`). Pass the real one in when a light page is ported.
const SURFACE: Rgb = [23. / 255., 23. / 255., 26. / 255.];

/// `readColours`: the control's tint and how much of it covers, the card's, and whether the glass
/// reads as light (dark text on it, a black hairline). (A control painted in its own colour,
/// `data-glass-fill`, is not ported.)
struct Colours {
    tint: Rgb,
    cover: f32,
    card_cover: f32,
    card_tint: Rgb,
    light: bool,
}

fn colours() -> Colours {
    let s = SURFACE;
    let light = 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2] > 0.5;
    Colours {
        tint: if light { [1.; 3] } else { [0.; 3] },
        cover: TINT,
        card_cover: if light { CARD.tint } else { CARD.dark_tint },
        card_tint: if light { [1.; 3] } else { CARD.dark },
        light,
    }
}

/// `surfaceGlass()`: the surface's glass, whichever way it comes out: Card's tint, frost, colour
/// and bend, and the hairline at its edge.
fn surface_material(k: &Colours) -> BlobMaterial {
    BlobMaterial {
        frost: k.card_cover,
        blur: CARD.blur,
        bend_curve: CARD.bend_curve,
        bend_depth: CARD.bend_depth,
        border_alpha: if k.light { LINE.alpha } else { LINE.dark_alpha },
        border_width: LINE.width,
        color: Some(k.card_tint),
        saturation: Some(CARD.saturation),
        border_shade: Some(if k.light { 0. } else { 1. }),
    }
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

/// The light, seen from `from` (px from the body's centre), with its halo if it has one.
fn glow_of(l: Lit, from: (f32, f32), halo: Option<Halo>) -> LensGlow {
    LensGlow { x: l.x - from.0, y: l.y - from.1, r: l.r, amount: l.amount, blob: Some(if l.blob { 1. } else { 0. }), halo }
}

/// `lensFor`: the lens of the canvas `bx` (popup px), placed against the element whose top left is
/// at `at`. `card`: 0 draws the control's glass (the surface melted into it wears its own), 1 the
/// surface alone. `screen`: the trigger's top left on screen.
fn lens_for(s: &Shape, h: f32, bx: Area, at: (f32, f32), card: f32, screen: (f32, f32)) -> Lens {
    let k = colours();
    // A swollen control's bevel and shadow swell with it, on both canvases alike.
    let unit = h * s.sc / DESIGN_HEIGHT;
    let material = surface_material(&k);
    Lens {
        left: bx.l - at.0,
        top: bx.t - at.1,
        width: bx.w,
        height: bx.h,
        unit,
        cx: s.body.cx - bx.l,
        cy: s.body.cy - bx.t,
        hx: s.body.hx,
        hy: s.body.hy,
        radius: 999.,
        body_x: 0.,
        blob: s.blob.map(|b| LensBlob {
            x: b.x,
            y: b.y,
            hx: b.hx,
            hy: b.hy,
            r: b.r,
            k: b.k,
            neck: (b.neck.1 > 0.).then_some(Neck { x: b.neck.0, w: b.neck.1 }),
            fade: (b.fade.0 > 0.).then_some(Fade { amount: b.fade.0, reach: b.fade.1 }),
            material: Some(material),
        }),
        bevel: DESIGN_HEIGHT * 0.42,
        // The engine scales the shadow with `strength`, so both leave together as the card arrives.
        shadow: 0.12 * lerp(0.55, 1., s.t),
        shadow_softness: 34. * lerp(0.6, 1., s.t),
        shadow_offset: 22. * lerp(0.5, 1., s.t),
        strength: 1. - card,
        // (Only the surface is frosted, so its rim's frost can be set for the whole lens.)
        tune: Some(Tune {
            bend_curve: Some(lerp(1.6, CARD.bend_curve, card)),
            bend_depth: Some(lerp(1., CARD.bend_depth, card)),
            saturation: Some(lerp(1., CARD.saturation, card)),
            frost_edge: Some(CARD.frost_edge),
            fresnel: Some(1. - card),
            ..Tune::default()
        }),
        color: if card > 0. { mix_rgb(k.tint, k.card_tint, card) } else { k.tint },
        border: (card > 0.).then_some(if k.light { [0.; 3] } else { [1.; 3] }),
        border_alpha: (card > 0.).then_some(card * if k.light { LINE.alpha } else { LINE.dark_alpha }),
        border_width: (card > 0.).then_some(LINE.width),
        surface: SURFACE,
        edge_clear: 0.2,
        cursor_light: card < 0.5,
        // The light may spill past the surface's edge, never past the control's.
        glow: s.lit.map(|l| {
            let halo = (s.blob.is_some() && !s.parted && l.blob).then_some(Halo { around: HaloAround::Blob, amount: s.out * l.spill });
            glow_of(l, (0., 0.), halo)
        }),
        refraction: Some(Refraction {
            refract: 44.,
            magnify: 0.,
            dispersion: lerp(0.12, 0., card),
            blur_center: 0.35,
            blur_edge: 2.2,
            frost: lerp(k.cover, k.card_cover, card),
            blur: Some(CARD.blur * card),
            blur_mix: Some(CARD.frost_mix),
            radial: None,
            bezel: None,
        }),
        screen_x: screen.0 + s.body.cx,
        screen_y: screen.1 + s.body.cy,
        ..Lens::default()
    }
}

/// `single`: a growing shape is the whole lens, with no control beside it and the light seen from
/// its own centre.
fn single(m: &mut Lens, s: &Shape, g: GrowBox, bx: Area, screen: (f32, f32)) {
    let (ox, oy) = s.blob.map_or((0., 0.), |b| (b.x, b.y));
    m.cx = g.cx - bx.l;
    m.cy = g.cy - bx.t;
    m.hx = g.hx;
    m.hy = g.hy;
    m.radius = g.r;
    m.blob = None;
    // (Kept inside the glass: a growing surface has no halo.)
    m.glow = s.lit.map(|l| glow_of(l, (ox, oy), None));
    m.screen_x = screen.0 + g.cx;
    m.screen_y = screen.1 + g.cy;
}

/// `alone`: parted, the surface's canvas draws the card alone, the light seen from its own centre.
fn alone(m: &mut Lens, s: &Shape, b: Blob, bx: Area, screen: (f32, f32)) {
    m.cx = s.body.cx + b.x - bx.l;
    m.cy = s.body.cy + b.y - bx.t;
    m.hx = b.hx;
    m.hy = b.hy;
    m.radius = b.r;
    m.blob = None;
    // (A light kept to the control never reaches it.)
    m.glow = s.lit.filter(|l| l.blob).map(|l| glow_of(l, (b.x, b.y), Some(Halo { around: HaloAround::Body, amount: s.out * l.spill })));
    m.screen_x = screen.0 + s.body.cx + b.x;
    m.screen_y = screen.1 + s.body.cy + b.y;
}

/// The trigger's own canvas: its box with room around, more below for the shadow (and, for a
/// morphing control, above for the furthest its throw can carry it).
fn trigger_box(w: f32, h: f32, morphs: bool) -> Area {
    let up = if morphs { (morph::THROW.abs() * morph::KICK / (morph::WEIGHT.max(0.1).sqrt() * morph::SWING_SPEED.max(1.))).ceil() } else { 0. };
    Area {
        l: (-TRIGGER_PAD).floor(),
        t: (-TRIGGER_PAD - up).floor(),
        w: (w + 2. * TRIGGER_PAD).ceil() + 1.,
        h: (h * 1.8 + 2. * TRIGGER_PAD + up).ceil() + 1.,
    }
}

/// The popup's canvas: the trigger and the surface with room around (more below, and the way a
/// morphing surface is carried).
fn panel_box(w: f32, h: f32, c: Area, carried: f32) -> Area {
    let l = (c.l.min(0.) - PAD).floor();
    let t = (c.t.min(0.) - PAD - carried.max(0.)).floor();
    Area { l, t, w: (c.r().max(w) + PAD - l).ceil(), h: (c.b().max(h) + PAD_BOTTOM + (-carried).max(0.) - t).ceil() }
}

/// `SURFACE_CARD`: the same glass as a GlassCard's, for a card that belongs to a surface and lies
/// beside it (a menu's submenu), `w × h` with corners of `radius`.
pub(crate) fn surface_card(w: f32, h: f32, radius: f32) -> Lens {
    let k = colours();
    let mut m = Lens::card(w, h, radius, CARD.tint, CARD.blur, SURFACE);
    m.color = k.card_tint;
    m.border = Some(if k.light { [0.; 3] } else { [1.; 3] });
    m.border_alpha = Some(if k.light { LINE.alpha } else { LINE.dark_alpha });
    m.border_width = Some(LINE.width);
    if let Some(r) = m.refraction.as_mut() {
        r.blur_mix = Some(CARD.frost_mix);
    }
    m.tune = Some(Tune {
        bend_curve: Some(CARD.bend_curve),
        bend_depth: Some(CARD.bend_depth),
        saturation: Some(CARD.saturation),
        frost_edge: Some(CARD.frost_edge),
        ..m.tune.unwrap_or_default()
    });
    m
}

fn abs(l: f32, t: f32) -> Position {
    Position::new_absolute().left(l).top(t)
}

impl Component for GlassPopup {
    fn render(&self) -> impl IntoElement {
        let own_open = use_state(|| false);
        let mut open = self.open.unwrap_or(own_open);
        let (opening, from) = (self.opening, self.from);
        let (placement, pad) = (self.placement, self.surface_padding);
        let sim = use_sim(
            move || Popup { placement: Some((placement, pad)), ..Popup::new(opening, from) },
            |p: &mut Popup, dt| p.frame(dt / slowmo()),
        );
        let hovered_row = use_state(|| None::<usize>);
        let origin = use_hook(|| Rc::new(Cell::new((0f32, 0f32))));
        let ctx = use_provide_context(|| PopupCtx { sim: sim.clone(), open, origin: origin.clone(), hovered: hovered_row });
        let is_open = open();

        // What the page tells the motion: open or not, how many options, its corners.
        let (count, radius) = (self.items.len(), self.radius);
        let stale = {
            let p = sim.state.peek();
            p.goal != is_open || p.count != count || p.panel_radius != radius || p.placement != Some((placement, pad))
        };
        if stale {
            edit(&sim, |p| {
                if is_open && !p.goal {
                    p.mounted = true;
                }
                p.goal = is_open;
                p.count = count;
                p.panel_radius = radius;
                p.placement = Some((placement, pad));
            });
        }

        let p = sim.state.read();
        let s = p.shape;
        let (w, h) = p.size;
        let shown = s.is_some_and(|s| s.c.is_some() && (s.t >= 0.004 || is_open));
        let active = is_open || s.is_some_and(|s| s.c.is_some() || s.t > 0.);
        let morphs = self.opening == GlassPopupOpening::Morph;
        let grows = self.opening == GlassPopupOpening::Grow;
        let stretches = self.opening == GlassPopupOpening::Stretch;

        // The control's glass: Button's, and (stretching, joined) the surface melted into it.
        let screen = origin.get();
        let rest = Shape::rest(w, h);
        let mut trigger = lens_for(s.as_ref().unwrap_or(&rest), h, trigger_box(w, h, morphs), (0., 0.), 0., screen);
        // What the control's rim mirrors while it is clear glass: the page around it.
        trigger.reflection = Some(Reflection { height: h });
        let mut clip_trigger = false;
        let mut label_opacity = 1.;
        let mut morphing = false;
        let mut label_scale = (1., 1.);
        let mut label_y = 0.;
        if let Some(s) = s {
            label_scale = (s.sc * s.sway.1, s.sc * s.sway.2);
            label_y = s.sway.0;
            match (s.grow, s.morph) {
                (Some(g), _) => {
                    // One shape, the control's outline grown into the surface's. (The web draws it on
                    // both canvases, each on its side of the control's box, in the same lens; one
                    // canvas draws it whole here, beneath the label as the web's is.)
                    let bx = panel_box(w, h, s.c.unwrap_or_default(), 0.);
                    trigger = lens_for(&s, h, bx, (0., 0.), s.card, screen);
                    single(&mut trigger, &s, g, bx, screen);
                    trigger.reflection = (!s.parted).then_some(Reflection { height: h });
                    let away = smooth(menu::LABEL_FROM, menu::LABEL_TO.max(menu::LABEL_FROM + 0.01), s.t);
                    label_opacity = 1. - away;
                }
                (_, Some(_)) => {
                    // Once the surface's canvas draws, it carries the whole body: the control's rests.
                    if shown {
                        trigger.width = 0.;
                    }
                    let gone = smooth(0., morph::LABEL_OUT, s.t);
                    morphing = gone > 0.;
                    label_opacity = 1. - gone;
                }
                _ => {
                    // Parted, the control draws itself alone.
                    if s.parted {
                        trigger.blob = None;
                    }
                    // While the popup's canvas draws the rest, this one keeps to the trigger's own
                    // box and a hair past it (SEAM_OVERLAP): the wrapper below clips it.
                    clip_trigger = stretches && shown && !s.parted;
                }
            }
        }

        // The face: the letters of a label coming back, one after another, out of the dark.
        let letters = p.letters;
        let fade_of = |i: usize| -> f32 {
            if morphing {
                0.
            } else if let Some(at) = letters {
                ease_out(clamp01((at - i as f32 * LETTER.1) / LETTER.0))
            } else {
                1.
            }
        };
        let text: Element = if self.spell {
            paragraph()
                .spans_iter(self.text.chars().enumerate().map(|(i, ch)| {
                    let e = fade_of(i);
                    let v = (255. * e) as u8;
                    Span::new(ch.to_string()).color(Color::from_argb((255. * e) as u8, v, v, v))
                }))
                .into()
        } else {
            label().text(self.text.clone()).into()
        };
        let icon_opacity = if self.spell { fade_of(0) } else { 1. };
        let face = rect()
            .horizontal()
            .width(Size::fill())
            .height(Size::fill())
            .cross_align(Alignment::center())
            .main_align(if self.between { Alignment::SpaceBetween } else { Alignment::Center })
            .spacing(8.)
            .opacity(label_opacity)
            .scale(label_scale)
            .maybe_child(self.leading.clone().map(|e| rect().opacity(icon_opacity).child(e)))
            // (No text, no gap for it: a single icon sits in the middle.)
            .maybe_child((!self.text.is_empty()).then_some(text))
            .maybe_child(self.trailing.clone().map(|e| rect().opacity(icon_opacity).child(e)));

        let (p_down, p_enter, p_leave, p_up) = (sim.clone(), sim.clone(), sim.clone(), sim.clone());
        let waiting = use_hook(|| Rc::new(Cell::new(false)));
        let (wait_down, wait_press) = (waiting.clone(), waiting.clone());
        let control = trigger.wrap(
            rect()
                .position(abs(1., 1.))
                .width(Size::px(w.max(0.)))
                .height(Size::px(h))
                .padding((0., self.padding.1, 0., self.padding.0))
                .offset_y(label_y)
                .font_size(self.font_size)
                .font_weight(self.font_weight)
                .color(Color::WHITE)
                .cursor(CursorIcon::Pointer)
                .a11y_role(AccessibilityRole::Button)
                .a11y_focusable(true)
                .a11y_alt(self.a11y_name.clone())
                .on_pointer_enter(move |_| edit(&p_enter, |p| p.hovered = true))
                .on_pointer_leave(move |_| {
                    edit(&p_leave, |p| {
                        p.hovered = false;
                        p.pressed = false;
                    })
                })
                .on_pointer_down({
                    let origin = origin.clone();
                    move |e: Event<PointerEventData>| {
                        let at = e.global_location();
                        let (ox, oy) = origin.get();
                        edit(&p_down, |p| {
                            let (w, h) = p.size;
                            p.pressed = true;
                            p.light(Some((at.x as f32 - ox - w / 2., at.y as f32 - oy - h / 2.)), 1., false, None);
                        });
                        // A press on an open control closes it; shut, it opens when let go on it.
                        if open() {
                            open.set(false);
                        } else {
                            wait_down.set(true);
                        }
                    }
                })
                .on_global_pointer_up(move |_| {
                    if p_up.state.peek().pressed {
                        edit(&p_up, |p| p.pressed = false);
                    }
                })
                .on_press(move |_| {
                    if wait_press.replace(false) && !open() {
                        open.set(true);
                    }
                })
                .child(face),
        );
        let control = rect()
            .position(abs(-1., -1.))
            .width(Size::px(w + 2.))
            .height(Size::px(h + 2.))
            .overflow(if clip_trigger { Overflow::Clip } else { Overflow::None })
            .child(control);

        // The surface's glass: while joined, the same lens as the control's with the control's box
        // cut out; parted, the card alone. Its drop shadow is the card's CSS one, following it.
        let way = if self.from == GlassPopupFrom::Bottom { -1. } else { 1. };
        let surface: Option<Element> = s.filter(|_| shown && !grows).and_then(|s| {
            let c = s.c?;
            let bx = panel_box(w, h, c, if morphs { way * morph::DROP } else { 0. });
            let card = if s.parted { 1. } else if morphs { s.card } else { 0. };
            let mut m = lens_for(&s, h, bx, (c.l, c.t), card, screen);
            if s.parted && let Some(b) = s.blob {
                alone(&mut m, &s, b, bx, screen);
            }
            // (A morphing surface lies over the control and draws it too: nothing is cut out.)
            if !s.parted && !morphs {
                m.cut = Some([-bx.l, -bx.t, w, h]);
            }
            let glass = m.wrap(rect().position(abs(c.l, c.t)).width(Size::px(c.w)).height(Size::px(c.h)));
            // `0 22px 55px oklch(0 0 0 / .34)` on dark glass, `opacity: out`. Freya draws it outside
            // the box only, as CSS does, and after the glass, which does not see it.
            let shadow = s.blob.map(|b| {
                rect()
                    .position(abs(s.body.cx + b.x - b.hx, s.body.cy + b.y - b.hy))
                    .width(Size::px(2. * b.hx))
                    .height(Size::px(2. * b.hy))
                    .corner_radius(b.r)
                    .opacity(s.out)
                    .shadow(Shadow::new().y(22.).blur(55.).color(Color::from_argb(87, 0, 0, 0)))
            });
            Some(rect().position(abs(0., 0.)).child(glass).maybe_child(shadow).into())
        });

        // The content: where the list is, how large, its cut, and each option's place in the queue.
        let list_w = self.list_width.unwrap_or((w - 2. * pad).max(0.));
        let rows = self.items.iter().enumerate().map(|(i, item)| {
            let (base_in, dy) = if stretches { (p.item_in(i), (1. - p.item_in(i)) * 6.) } else { (1., 0.) };
            // (No layer once it is in: a glass inside an opacity layer would bend an empty backdrop.)
            rect().width(Size::fill()).maybe(base_in < 1., |r| r.opacity(base_in)).offset_y(dy).child(item.clone()).into()
        });
        let c = s.and_then(|s| s.c).or(p.panel).unwrap_or_default();
        let mut cut: Option<(Area, f32)> = None;
        let (mut lx, mut ly, mut zoom) = (c.l + pad, c.t + pad, (1., 1.));
        if let Some(s) = s {
            if let (Some(g), Some(l)) = (s.grow, s.list) {
                let inset = [g.cy - g.hy - l.t, l.r() - (g.cx + g.hx), l.b() - (g.cy + g.hy), g.cx - g.hx - l.l];
                if p.out > 0. && inset.iter().any(|v| *v > 0.5) {
                    cut = Some((Area { l: g.cx - g.hx, t: g.cy - g.hy, w: 2. * g.hx, h: 2. * g.hy }, g.r));
                }
            } else if let (Some(m), Some(l), Some(c), true) = (s.morph, s.list, s.c, morphs) {
                let settled = (p.open.x - 1.).abs() < 1e-3 && (p.cross.x - 1.).abs() < 1e-3 && p.calm.x > 0.999 && p.drop.x > 0.9995;
                if !settled {
                    // While the glass is still round, the list shrinks a little more, to lie inside it.
                    let fit = fit_in(m.hx, m.hy, m.r, (l.cx() - c.cx()) * m.zoom_x, (l.cy() - c.cy()) * m.zoom_y, l.w / 2. * m.zoom_x, l.h / 2. * m.zoom_y);
                    let (kx, ky) = (m.zoom_x * fit, m.zoom_y * fit);
                    let x = m.cx + (l.cx() - c.cx()) * kx;
                    let y = m.cy + (l.cy() - c.cy()) * ky;
                    lx = x - l.w / 2.;
                    ly = y - l.h / 2.;
                    zoom = (kx, ky);
                    cut = Some((Area { l: m.cx - m.hx, t: m.cy - m.hy, w: 2. * m.hx, h: 2. * m.hy }, m.r));
                }
            } else {
                ly += s.ride;
            }
        }
        let (clip, radius) = cut.unwrap_or((c, 0.));
        let p_sized = sim.clone();
        let list = rect()
            .position(abs(lx - clip.l, ly - clip.t))
            .width(Size::px(list_w))
            .spacing(self.list_gap)
            .maybe(p.out < 1., |r| r.opacity(p.out))
            .maybe(zoom != (1., 1.), |r| r.scale(zoom))
            .color(Color::WHITE)
            .font_size(15.)
            .on_sized(move |e: Event<SizedEventData>| {
                let (w, h) = (e.area.width(), e.area.height());
                if p_sized.state.peek().list.is_none_or(|l| (l.w - w).abs() > 0.1 || (l.h - h).abs() > 0.1) {
                    edit(&p_sized, |p| p.list = Some(Area { l: 0., t: 0., w, h }));
                }
            })
            .children(rows.collect::<Vec<Element>>());
        let content = rect()
            .position(abs(clip.l, clip.t))
            .width(Size::px(clip.w))
            .height(Size::px(clip.h))
            .corner_radius(radius)
            .overflow(if cut.is_some() { Overflow::Clip } else { Overflow::None })
            // Shut, the content is not on the web's page at all; here it stays, to be measured,
            // under the control, where it cannot take a press meant for it.
            .layer(if active { 2 } else { -1 })
            .child(list);

        // Outside the control and its surface, a press closes it; so does Escape.
        let p_out = sim.clone();
        let origin_out = origin.clone();
        let ctx_key = ctx.clone();
        let p_size = sim.clone();
        let origin_sized = origin.clone();
        drop(p);
        rect()
            .width(self.width.map_or(Size::auto(), Size::px))
            .height(Size::px(self.height))
            .min_width(Size::px(self.height))
            .layer(if active { Layer::Overlay } else { Layer::default() })
            .on_sized(move |e: Event<SizedEventData>| {
                origin_sized.set((e.area.min_x(), e.area.min_y()));
                let size = (e.area.width(), e.area.height());
                if p_size.state.peek().size != size {
                    edit(&p_size, |p| p.size = size);
                }
            })
            .on_global_pointer_down(move |e: Event<PointerEventData>| {
                if !open() {
                    return;
                }
                let at = e.global_location();
                let (ox, oy) = origin_out.get();
                let (x, y) = (at.x as f32 - ox, at.y as f32 - oy);
                let p = p_out.state.peek();
                let inside = |a: Area| x >= a.l && x <= a.r() && y >= a.t && y <= a.b();
                let on_control = inside(Area { l: 0., t: 0., w: p.size.0, h: p.size.1 });
                let on_surface = p.panel.is_some_and(inside);
                drop(p);
                if !on_control && !on_surface {
                    open.set(false);
                }
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) && open() {
                    ctx_key.close();
                }
            })
            // Invisible stand-in that gives the control its size: the face, laid out as the glass's is.
            .child(
                rect()
                    .horizontal()
                    .height(Size::fill())
                    .padding((0., self.padding.1, 0., self.padding.0))
                    .font_size(self.font_size)
                    .font_weight(self.font_weight)
                    .spacing(8.)
                    .cross_align(Alignment::center())
                    .opacity(0.)
                    .maybe_child(self.leading.clone())
                    .maybe_child((!self.text.is_empty()).then(|| label().text(self.text.clone())))
                    .maybe_child(self.trailing.clone()),
            )
            .child(control)
            .maybe_child(surface.map(|e| rect().position(abs(0., 0.)).layer(1).child(e)))
            .child(content)
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

impl Shape {
    /// A control at rest, before its first frame.
    fn rest(w: f32, h: f32) -> Self {
        Shape {
            c: None,
            list: None,
            sc: 1.,
            body: Body { cx: w / 2., cy: h / 2., hx: w / 2., hy: h / 2. },
            blob: None,
            t: 0.,
            card: 0.,
            out: 0.,
            sway: (0., 1., 1.),
            ride: 0.,
            lit: None,
            morph: None,
            grow: None,
            parted: false,
        }
    }
}

// ---------------------------------------------------------------- rows

/// The chevron of a select's control (`m6 9 6 6 6-6`, stroke 2).
pub(crate) const CHEVRON_DOWN: &[&str] = &["m6 9 6 6 6-6"];
/// The chevron of a submenu's row (`M9 6l6 6-6 6`, stroke 2).
pub(crate) const CHEVRON_RIGHT: &[&str] = &["M9 6l6 6-6 6"];

/// Tailwind's red-400, a destructive item on dark glass.
pub(crate) const RED: (u8, u8, u8) = (255, 100, 103);

/// One row of a popup's list (an option, a menu item, a popover's close button).
#[derive(Clone, PartialEq)]
pub(crate) struct PopupRow {
    pub index: usize,
    pub leading: Option<Element>,
    pub label: String,
    pub trailing: Option<Element>,
    pub destructive: bool,
    pub disabled: bool,
    pub bold: bool,
    /// The highlight's white, 0–255 (`bg-current/10`, `bg-white/12`).
    pub highlight: u8,
    /// Lit as if hovered (a submenu's row while its card is out: `data-[open]:bg-current/10`).
    pub held: bool,
    /// A pill (a popover's close button: `bg-current/10`, `px-4`, `rounded-full`, semibold 14 px).
    pub pill: bool,
    /// Picking it closes the popup.
    pub closes: bool,
    pub on_select: Option<EventHandler<()>>,
}

impl PopupRow {
    pub fn new(index: usize, label: impl Into<String>) -> Self {
        Self {
            index,
            leading: None,
            label: label.into(),
            trailing: None,
            destructive: false,
            disabled: false,
            bold: false,
            highlight: 26,
            held: false,
            pill: false,
            closes: true,
            on_select: None,
        }
    }
}

impl Component for PopupRow {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<PopupCtx>();
        let mut hover = use_state(|| false);
        let live = (ctx.open)() && !self.disabled;
        let mut hovered = ctx.hovered;
        let index = self.index;
        let bg = match (self.pill, live && (hover() || self.held)) {
            (true, true) => 38,
            (true, false) => 26,
            (false, true) => self.highlight,
            (false, false) => 0,
        };
        let color = if self.destructive { Color::from_rgb(RED.0, RED.1, RED.2) } else { Color::WHITE };
        let mut row = rect()
            .horizontal()
            .width(Size::fill())
            .height(Size::px(40.))
            .padding((0., if self.pill { 16. } else { 14. }))
            .spacing(if self.pill { 8. } else { 10. })
            .cross_align(Alignment::center())
            .corner_radius(if self.pill { 999. } else { 16. })
            .background((255, 255, 255, bg))
            .color(color)
            .font_size(if self.pill { 14. } else { 15. })
            .font_weight(if self.bold || self.pill { FontWeight::SEMI_BOLD } else { FontWeight::MEDIUM })
            .opacity(if self.disabled { 0.4 } else { 1. })
            .a11y_role(AccessibilityRole::MenuItem)
            .a11y_alt(self.label.clone())
            .maybe_child(self.leading.clone())
            .child(rect().width(Size::flex(1.)).child(label().text(self.label.clone()).max_lines(1)))
            .maybe_child(self.trailing.clone())
            .content(Content::flex());
        if live {
            let (pick, choose) = (ctx.clone(), ctx.clone());
            let on_select = self.on_select.clone();
            let closes = self.closes;
            row = row
                .cursor(CursorIcon::Pointer)
                .a11y_focusable(true)
                .on_pointer_enter(move |_| {
                    hover.set(true);
                    hovered.set(Some(index));
                })
                .on_pointer_leave(move |_| hover.set(false))
                .on_pointer_down(move |e: Event<PointerEventData>| pick.pick(e.global_location()))
                .on_press(move |_| {
                    if let Some(f) = &on_select {
                        f.call(());
                    }
                    if closes {
                        choose.close();
                    }
                });
        }
        row
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::None.or(self.default_key())
    }
}

/// A hairline between items (`mx-3.5 my-1 h-px bg-current/15`).
pub(crate) fn separator() -> Element {
    rect().width(Size::fill()).padding((4., 14.)).child(rect().width(Size::fill()).height(Size::px(1.)).background((255, 255, 255, 38))).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(opening: GlassPopupOpening, frames: usize) -> (Popup, Vec<Shape>) {
        let mut p = Popup::new(opening, GlassPopupFrom::Top);
        p.size = (256., 48.);
        p.list = Some(Area { l: 6., t: 66., w: 244., h: 160. });
        p.panel = Some(Area { l: 0., t: 60., w: 256., h: 172. });
        p.count = 4;
        p.goal = true;
        let shapes = (0..frames).filter_map(|_| {
            p.frame(1. / 60.);
            p.shape
        });
        let shapes = shapes.collect();
        (p, shapes)
    }

    #[test]
    fn the_neck_thins_then_snaps_then_the_card_takes_over() {
        let (p, shapes) = opened(GlassPopupOpening::Stretch, 240);
        let ks: Vec<f32> = shapes.iter().map(|s| s.blob.map_or(0., |b| b.k)).collect();
        let peak = ks.iter().cloned().fold(0., f32::max);
        assert!(peak > 10., "the bridge forms: {peak}");
        let snap = shapes.iter().position(|s| s.parted).expect("the neck snaps");
        assert!(snap > 3 && snap < 120, "it snaps on the way out, frame {snap}");
        // The neck: most of the trigger wide while the bridge holds (0.6 at full hold), thinning as it lets go.
        let widest = shapes[..snap].iter().filter_map(|s| s.blob).map(|b| b.neck.1).fold(0., f32::max);
        let at_snap = shapes[snap - 1].blob.unwrap();
        assert!(widest > 0.5 * 256. && widest <= 0.6 * 256., "the bridge spans most of the trigger: {widest}");
        assert!(at_snap.neck.1 < widest && at_snap.k < peak, "the neck thins before it snaps: {} {}", at_snap.neck.1, at_snap.k);
        let last = shapes.last().unwrap();
        assert!(last.parted && last.card > 0.999 && (last.t - 1.).abs() < 1e-3);
        assert!(p.item_in(3) == 1., "every option is in");
    }

    #[test]
    fn options_arrive_one_after_another() {
        let mut p = Popup::new(GlassPopupOpening::Stretch, GlassPopupFrom::Top);
        p.count = 4;
        p.reveal = 0.1;
        p.items = 0.1;
        assert!(p.item_in(0) > p.item_in(1) && p.item_in(1) > p.item_in(2));
        assert_eq!(p.item_in(3), 0.);
    }

    #[test]
    fn closing_plays_the_opening_backwards() {
        let (mut p, shapes) = opened(GlassPopupOpening::Stretch, 240);
        p.goal = false;
        let mut back = vec![];
        for _ in 0..240 {
            p.frame(1. / 60.);
            if let Some(s) = p.shape {
                back.push(s);
            }
        }
        // It joins again on the way in, and is gone once the glass is back in the control.
        assert!(back.iter().any(|s| !s.parted && s.blob.is_some()), "the neck forms again");
        assert!(!p.mounted && p.open.x == 0.);
        let reopened = shapes.iter().filter(|s| !s.parted).count();
        assert!(reopened > 0);
    }

    #[test]
    fn a_morph_grows_round_and_lands_on_its_box() {
        let mut p = Popup::new(GlassPopupOpening::Morph, GlassPopupFrom::Bottom);
        p.size = (160., 48.);
        p.panel = Some(Area { l: -64., t: -90., w: 288., h: 228. });
        p.list = Some(Area { l: -48., t: -74., w: 256., h: 196. });
        p.goal = true;
        let mut first = None;
        for _ in 0..180 {
            p.frame(1. / 60.);
            if first.is_none() {
                first = p.shape.and_then(|s| s.morph);
            }
        }
        let m = p.shape.unwrap().morph.unwrap();
        assert!((m.hx - 144.).abs() < 0.5 && (m.hy - 114.).abs() < 0.5 && (m.r - 24.).abs() < 0.5);
        assert!(p.shape.unwrap().parted);
    }

    #[test]
    fn a_menu_grows_out_of_its_control_and_back() {
        let mut p = Popup::new(GlassPopupOpening::Grow, GlassPopupFrom::Top);
        p.size = (48., 48.);
        p.panel = Some(Area { l: -64., t: 56., w: 176., h: 220. });
        p.list = Some(Area { l: -58., t: 62., w: 164., h: 208. });
        p.goal = true;
        let mut leads = false;
        for _ in 0..90 {
            p.frame(1. / 60.);
            if let Some(g) = p.shape.and_then(|s| s.grow) {
                // The side the menu lies on (down) runs ahead of the other.
                let (px, py) = ((g.hx - 24.) / (88. - 24.), (g.cy - 24.) / (166. - 24.));
                leads |= py > px + 0.05;
            }
        }
        assert!(leads);
        p.goal = false;
        for _ in 0..120 {
            p.frame(1. / 60.);
        }
        assert!(!p.mounted && p.open.x == 0.);
    }

    #[test]
    fn fit_in_shrinks_a_box_into_a_round_glass() {
        assert_eq!(fit_in(100., 50., 10., 0., 0., 80., 40.), 1.);
        let k = fit_in(50., 50., 50., 0., 0., 50., 50.);
        assert!(k < 0.75 && k > 0.65, "{k}");
    }
}
