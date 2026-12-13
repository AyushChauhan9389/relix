//! engine.ts's runtime, for one glass at a time: the light of a press on a button (GLOW: `flash`,
//! `stepFlash`, `flashOf`), the light every glass takes under a press (LIGHT: `Lit`, `stepLight`),
//! the pull of a held press (PULL: `stepPull`), the pointer the rim light leans to (`pointer`), which
//! glass a press belongs to (`innermost`), and the glass that melts into its neighbours (COHESION:
//! `cohere`, run as each button is drawn). Statement for statement where the web's lines are the
//! motion; where the web reads the DOM, the caller hands the same values in.
//!
//! [`use_glass_layer`](super::use_glass_layer) wires all of it to a host's events, as GlassLayer
//! and the engine do on the web: a component gives a lens and its host, nothing more.

use std::{
    cell::RefCell,
    collections::HashMap,
    time::Instant,
};

use freya::prelude::*;

use super::{
    constants::*,
    ease::smooth,
    lens::*,
    spring::{
        Spring,
        rubber_band,
        step,
    },
};

fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

/// engine.ts `stepSpring`: one step, true while it still moves.
pub fn step_spring(s: &mut (f32, f32), target: f32, k: Spring, dt: f32) -> bool {
    !step(&mut s.0, &mut s.1, target, k, dt)
}

// ------------------------------------------------------------------ GLOW: the flash of a press

/// engine.ts `Flash`: a button's light of a press (or a surface's, around a choice pressed in it).
/// How bright, how far it has spread, where it landed (from the host's centre, px), how long it
/// still holds, how many presses' worth is asked for, how small the glass is (which set of values
/// it takes), its height, and what holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flash {
    pub glow: (f32, f32),
    pub spread: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub hold: f32,
    pub level: f32,
    pub small: f32,
    pub height: f32,
    /// A pointer holds it (the web's `by !== -1`).
    pub by: bool,
    pub key: bool,
    pub choice: bool,
    pub halo: bool,
    pub brief: bool,
}

impl Flash {
    /// engine.ts `flash`: light on this glass at `at` (px from the host's centre, on screen), or at
    /// its centre. Presses that land before the last has faded add up. `host`: the host's size on
    /// screen. `choice`: the height of the choice pressed inside a surface, whose light it is.
    /// `on`: the size of what the light is measured on, when that is not the host (a thumb in its track).
    pub fn flash(&mut self, at: Option<(f32, f32)>, host: (f32, f32), choice: Option<f32>, on: Option<(f32, f32)>, halo: bool, brief: bool) {
        // A light that is still bright keeps spreading from where it is: only a fresh one starts small.
        if self.glow.0 < 0.08 {
            self.spread = (0., 0.);
        }
        self.x = at.map_or(0., |a| a.0.clamp(-host.0 / 2., host.0 / 2.));
        self.y = at.map_or(0., |a| a.1.clamp(-host.1 / 2., host.1 / 2.));
        self.choice = choice.is_some();
        self.halo = halo;
        self.brief = brief;
        // (`on`: what the light is measured on, when that is not the host: a thumb in its track.)
        self.height = choice.or(on.map(|o| o.1)).unwrap_or(host.1);
        // (A surface takes the wide set of values, whatever its own shape.)
        self.small = if choice.is_some() { 0. } else { 1. - smooth(2., 2.4, on.map_or(host.0, |o| o.0) / self.height.max(1.)) };
        let tune = Glow::tune(self.small, self.brief);
        self.level = (self.glow.0.max(0.) + if choice.is_some() { tune.select } else { 1. }).min(tune.stack);
        self.hold = tune.hold;
    }

    /// engine.ts `stepFlash`: advances the flash; true while it still changes.
    pub fn step(&mut self, dt: f32, still: bool) -> bool {
        if still {
            let changed = self.glow.0 != 0.;
            self.glow = (0., 0.);
            self.spread = (0., 0.);
            self.hold = 0.;
            return changed;
        }
        let lit = self.by || self.key || self.hold > 0.;
        let holding = self.hold > 0.;
        self.hold = (self.hold - dt).max(0.);
        let tune = Glow::tune(self.small, self.brief);
        let a = step_spring(&mut self.glow, if lit { self.level } else { 0. }, Spring { omega: if lit { tune.rise_speed } else { tune.fade_speed }, zeta: 1. }, dt);
        let b = step_spring(&mut self.spread, if lit || self.glow.0 > 0.004 { 1. } else { 0. }, Spring { omega: tune.spread_speed, zeta: 1. }, dt);
        // A press held still changes nothing: the loop rests until the hold runs out or the press ends.
        holding || a || (b && self.glow.0 > 0.004)
    }

    /// engine.ts `flashOf`: the flash as a lens's `glow`. (The canvas is scaled with the host: the
    /// light is measured on the page, so it is divided by that scale, `grow`.)
    pub fn glow_of(&self, grow: f32) -> Option<LensGlow> {
        if self.glow.0 <= 0.004 {
            return None;
        }
        let tune = Glow::tune(self.small, self.brief);
        let k = grow.max(0.5);
        let far = clamp01(self.spread.0);
        let reach = if self.choice { tune.select_reach + tune.select_spread * far } else { tune.reach + tune.spread * far };
        // (A thumb's light spills past its edge, as an open surface's does: white glass has nothing left to brighten in itself.)
        Some(LensGlow {
            x: self.x / k,
            y: self.y / k,
            r: self.height * reach,
            amount: self.glow.0.max(0.) * tune.amount,
            blob: Some(1.),
            halo: self.halo.then_some(Halo { around: HaloAround::Body, amount: tune.halo }),
        })
    }

    /// engine.ts `lit` (the flash's half): whether its light is still on.
    pub fn on(&self) -> bool {
        self.glow.0 > 0.004
    }
}

// ------------------------------------------------------------------ LIGHT: the light of a press

/// engine.ts `Lit` (what it moves): how bright the light is (a spring), where on the glass
/// (from the lens centre, CSS px), and why: a held pointer (`press`) or Space / Enter (`key`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressLight {
    pub glow: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub press: bool,
    pub key: bool,
    pub on_blob: bool,
}

impl PressLight {
    /// engine.ts `stepLight`: advances the light; true while it still changes.
    pub fn step(&mut self, dt: f32, still: bool) -> bool {
        let held = self.press || self.key;
        let target = if LIGHT.on && held { LIGHT.press } else { 0. };
        if still {
            let changed = self.glow.0 != target;
            self.glow = (target, 0.);
            return changed;
        }
        let k = if held {
            Spring { omega: (2. * std::f32::consts::PI) / LIGHT.rise.max(0.01), zeta: (1. - LIGHT.rise_bounce).clamp(0.05, 1.) }
        } else {
            Spring { omega: (2. * std::f32::consts::PI) / LIGHT.fade.max(0.01), zeta: 1. }
        };
        step_spring(&mut self.glow, target, k, dt)
    }

    /// The light as a lens's `lit` (`shineOf` reads it).
    pub fn lit(&self) -> Option<Lit> {
        (self.glow.0 != 0.).then_some(Lit { x: self.x, y: self.y, glow: self.glow.0, on_blob: self.on_blob })
    }

    /// engine.ts `lit` (the light's half): whether it is still on.
    pub fn on(&self) -> bool {
        self.glow.0 > 0.004
    }
}

// ------------------------------------------------------------------ PULL: the pull of a held press

/// The pointer that holds a pulled glass: where it pressed, where it is, and where the glass
/// rested then (screen px), and the glass's longer side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct By {
    pub x: f32,
    pub y: f32,
    pub now_x: f32,
    pub now_y: f32,
    pub cx: f32,
    pub cy: f32,
    pub last_x: f32,
    pub last_y: f32,
    pub size: f32,
}

/// Where a pull has the glass this frame: how far it has come after the pointer (px), and how it
/// stretches its host (1 = not at all). engine.ts `view.pulled`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulled {
    pub x: f32,
    pub y: f32,
    pub sx: f32,
    pub sy: f32,
}

impl Default for Pulled {
    fn default() -> Self {
        Self { x: 0., y: 0., sx: 1., sy: 1. }
    }
}

/// engine.ts `Pulled`: how far the glass has come after the pointer each way (springs), the pointer
/// that holds it, and how fast the glass's own place on the page moves while held (px/s, smoothed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pull {
    pub x: (f32, f32),
    pub y: (f32, f32),
    pub by: Option<By>,
    pub drift_x: f32,
    pub drift_y: f32,
    /// What was written last frame (the web compares the host's `translate` and `scale` strings).
    pub shown: Pulled,
}

impl Pull {
    /// The pointer (screen px) holds the glass, whose centre rests at `rest` and whose longer side is `size`.
    pub fn hold(&mut self, at: (f32, f32), rest: (f32, f32), size: f32) {
        self.by = Some(By { x: at.0, y: at.1, now_x: at.0, now_y: at.1, cx: rest.0, cy: rest.1, last_x: rest.0, last_y: rest.1, size });
        self.drift_x = 0.;
        self.drift_y = 0.;
    }

    /// The pointer moved (screen px).
    pub fn moved(&mut self, at: (f32, f32)) -> bool {
        match &mut self.by {
            Some(by) => {
                by.now_x = at.0;
                by.now_y = at.1;
                true
            }
            None => false,
        }
    }

    /// engine.ts `letGo`.
    pub fn let_go(&mut self) {
        self.by = None;
    }

    /// engine.ts `stepPull`: advances the pull of glass `w` × `h` whose centre rests at `rest`
    /// (screen px) and that may be pulled (`pull`: `v.pull === true && PULL.on`). Returns whether it
    /// still moves, and where the pull has the glass.
    pub fn step(&mut self, dt: f32, still: bool, w: f32, h: f32, rest: (f32, f32), pull: bool) -> (bool, Pulled) {
        if self.by.is_some() && (!pull || !PULL.on) {
            self.let_go();
        }
        let (mut sx, mut sy) = (1f32, 1f32);
        let mut moving = false;
        if still {
            self.x = (0., 0.);
            self.y = (0., 0.);
            self.drift_x = 0.;
            self.drift_y = 0.;
        } else if self.by.is_some() || self.x.0 != 0. || self.y.0 != 0. || self.x.1 != 0. || self.y.1 != 0. || self.drift_x != 0. || self.drift_y != 0. {
            let w = w.max(1.);
            let h = h.max(1.);
            let size = w.max(h);
            let small = size <= PULL.small_until;
            let (mut tx, mut ty) = (0., 0.);
            if let Some(by) = &mut self.by {
                let at = rest;
                // Small glass: how far the pointer has gone since the press. Larger: how far past the edge it is.
                let dx = if small { by.now_x - by.x - (at.0 - by.cx) } else { by.now_x - by.now_x.clamp(at.0 - w / 2., at.0 + w / 2.) };
                let dy = if small { by.now_y - by.y - (at.1 - by.cy) } else { by.now_y - by.now_y.clamp(at.1 - h / 2., at.1 + h / 2.) };
                let limit = if small { PULL.small_reach + PULL.small_reach_per_px * size } else { PULL.reach_max.min(PULL.reach + PULL.reach_per_px * size) };
                tx = rubber_band(dx, limit, PULL.resistance);
                ty = rubber_band(dy, limit, PULL.resistance);
                if dt > 0. {
                    self.drift_x += ((at.0 - by.last_x) / dt - self.drift_x) * (dt * PULL.drift_in).min(1.);
                    self.drift_y += ((at.1 - by.last_y) / dt - self.drift_y) * (dt * PULL.drift_in).min(1.);
                }
                by.last_x = at.0;
                by.last_y = at.1;
            } else {
                self.drift_x = if self.drift_x.abs() < 1. { 0. } else { self.drift_x * (-dt * PULL.drift_out).exp() };
                self.drift_y = if self.drift_y.abs() < 1. { 0. } else { self.drift_y * (-dt * PULL.drift_out).exp() };
            }
            let spring = match self.by {
                Some(by) => Spring { omega: (2. * std::f32::consts::PI) / (PULL.follow + PULL.follow_per_px * by.size), zeta: 1. },
                None => Spring { omega: (2. * std::f32::consts::PI) / PULL.release, zeta: 1. - PULL.release_bounce },
            };
            let mx = step_spring(&mut self.x, tx, spring, dt);
            let my = step_spring(&mut self.y, ty, spring, dt);
            let most = if small { PULL.small_stretch_max } else { PULL.stretch_max };
            let along = |pull: (f32, f32), length: f32, drift: f32| {
                most.min((PULL.stretch * pull.0.abs()) / length + PULL.stretch_per_speed * pull.1.abs() + PULL.stretch_per_drift * drift.abs())
            };
            let kx = along(self.x, w, self.drift_x);
            let ky = along(self.y, h, self.drift_y);
            sx = (1. + kx) / (1. + ky).sqrt();
            sy = (1. + ky) / (1. + kx).sqrt();
            moving = self.by.is_some() || mx || my || self.drift_x != 0. || self.drift_y != 0.;
        }
        let on = self.x.0.abs() > 0.01 || self.y.0.abs() > 0.01;
        let even = (sx - 1.).abs() < 1e-4 && (sy - 1.).abs() < 1e-4;
        let at = Pulled { x: if on { self.x.0 } else { 0. }, y: if on { self.y.0 } else { 0. }, sx: if even { 1. } else { sx }, sy: if even { 1. } else { sy } };
        // The frame that brings the host to rest is still drawn: a view that draws the pull itself must see it end.
        if at != self.shown {
            moving = true;
        }
        self.shown = at;
        (moving, at)
    }
}

// ------------------------------------------------------------------ the pointer

/// engine.ts `pointer`: where the mouse is on screen, whether it is over the page, and how far its
/// rim light has come in (`mix`, eased at 6/s). Shared by every glass.
#[derive(Clone, Copy, Debug, Default)]
struct PointerState {
    x: f32,
    y: f32,
    active: bool,
    mix: f32,
    running: bool,
}

thread_local! {
    static POINTER: RefCell<PointerState> = RefCell::new(PointerState::default());
    /// The window glass is drawn in: asked for a frame when the rim light or a bridge changes.
    static WINDOW: RefCell<Option<PlatformWindow>> = const { RefCell::new(None) };
}

/// The pointer the rim light leans to, as `uniforms` takes it.
pub fn pointer() -> Pointer {
    POINTER.with(|p| {
        let p = p.borrow();
        Pointer { x: p.x, y: p.y, mix: p.mix }
    })
}

/// Sets the pointer outright (and its light fully in): for a caller that tracks it itself.
pub fn set_pointer(pointer: Pointer) {
    POINTER.with(|p| {
        let mut p = p.borrow_mut();
        p.x = pointer.x;
        p.y = pointer.y;
        p.mix = pointer.mix;
        p.active = pointer.mix > 0.;
    });
}

/// Remembers the window glass is drawn in (called from a glass's hooks).
pub(crate) fn remember_window() {
    WINDOW.with(|w| {
        if w.borrow().is_none() {
            *w.borrow_mut() = Some(Platform::get().current_window());
        }
    });
}

/// Asks for another frame (when one is known to differ from what is on screen).
pub(crate) fn redraw() {
    WINDOW.with(|w| {
        if let Some(w) = w.borrow().as_ref() {
            w.send(UserEvent::RequestRedraw);
        }
    });
}

/// engine.ts `pointermove` (mouse) on the window: the cursor light comes in, leaning to it. Its
/// mix is eased once a frame until it rests (the engine's frame does it on the web).
pub fn pointer_moved(x: f32, y: f32) {
    let start = POINTER.with(|p| {
        let mut p = p.borrow_mut();
        p.x = x;
        p.y = y;
        p.active = true;
        let start = !p.running && p.mix != 1.;
        if start {
            p.running = true;
        }
        start
    });
    // The light moved: every glass that leans to it is drawn again.
    redraw();
    if !start {
        return;
    }
    let ticker = RenderingTicker::get();
    spawn_in_window(async move {
        let mut last = Instant::now();
        loop {
            ticker.tick().await;
            let now = Instant::now();
            let dt = (now - last).as_secs_f32().min(1. / 30.);
            last = now;
            let running = POINTER.with(|p| {
                let mut p = p.borrow_mut();
                let target = if p.active { 1. } else { 0. };
                p.mix += (target - p.mix) * (dt * 6.).min(1.);
                if (p.mix - target).abs() < 0.002 {
                    p.mix = target;
                }
                p.running = p.mix != target;
                p.running
            });
            redraw();
            if !running {
                break;
            }
        }
    });
}

// ------------------------------------------------------------------ which glass a press belongs to

thread_local! {
    static CLAIM: RefCell<Option<(Instant, Area)>> = const { RefCell::new(None) };
}

/// engine.ts `innermost`: a press belongs to the innermost glass under it (a button on a card
/// lights up, the card does not). The press reaches the innermost host first (it bubbles out), so
/// a host that a press reaches right after a host inside it took it, lets it be.
pub(crate) fn claim_press(host: Area) -> bool {
    CLAIM.with(|c| {
        let mut c = c.borrow_mut();
        let now = Instant::now();
        if let Some((at, inner)) = *c
            && now.duration_since(at).as_millis() < 8
            && inner != host
            && host.min_x() <= inner.min_x()
            && host.min_y() <= inner.min_y()
            && host.max_x() >= inner.max_x()
            && host.max_y() >= inner.max_y()
        {
            return false;
        }
        *c = Some((now, host));
        true
    })
}

// ------------------------------------------------------------------ COHESION, as each button is drawn

struct Drawn {
    /// The lens as last drawn, on screen (`screen_x`, `screen_y`, `scale` set).
    lens: Lens,
    /// When it was drawn: the paint counter.
    seq: u64,
}

#[derive(Default)]
struct Melts {
    seq: u64,
    /// Where the frame being drawn began, and the one before it.
    frame: u64,
    last_frame: u64,
    drawn: HashMap<u64, Drawn>,
    near: HashMap<u64, Vec<Near>>,
}

thread_local! {
    static MELTS: RefCell<Melts> = RefCell::new(Melts::default());
}

/// engine.ts `cohere`, for button `id` as it is drawn with lens `m` (on screen): the glass it melts
/// into, nearest first, four at most (`Lens::near`). The engine measures every button before it
/// draws any; natively each is drawn as Freya reaches it, so a neighbour not yet drawn this frame
/// is taken as it was last drawn, and another frame is asked for while a bridge changes. Glass
/// drawn later is painted over glass drawn before it, as later glass on the web's page is.
pub(crate) fn cohere_drawn(id: u64, m: &Lens) -> Vec<Near> {
    if !COHESION.on {
        return Vec::new();
    }
    MELTS.with(|melts| {
        let mut s = melts.borrow_mut();
        s.seq += 1;
        let seq = s.seq;
        // A button drawn twice: a new frame has begun.
        if s.drawn.get(&id).is_some_and(|d| d.seq > s.frame) {
            s.last_frame = s.frame;
            s.frame = seq - 1;
        }
        let (frame, last_frame) = (s.frame, s.last_frame);
        let moved = s.drawn.get(&id).is_none_or(|d| d.lens != *m);
        s.drawn.insert(id, Drawn { lens: m.clone(), seq });
        // Buttons drawn this frame or the one before are on screen; older ones have gone.
        s.drawn.retain(|_, d| d.seq > last_frame);
        let Some(a) = measure(m) else {
            s.near.remove(&id);
            return Vec::new();
        };
        let mut found: Vec<(u64, f32, f32, f32)> = Vec::new();
        for (bid, d) in &s.drawn {
            if *bid == id {
                continue;
            }
            let Some(b) = measure(&d.lens) else { continue };
            let soft = cohesion_softness(a.rest.min(b.rest));
            if soft <= 0. {
                continue;
            }
            let gap = ((b.x - a.x).abs() - a.hx - b.hx).max((b.y - a.y).abs() - a.hy - b.hy);
            // The bridge eases in as they near each other: none at `soft` apart, all of it at half that.
            let k = soft * (1. - smooth(0.5, 1., gap / soft));
            // Joined from the moment the bridge forms (half of `soft` apart), fully once it has some body
            // (a quarter of `soft` apart); for the light, by as much as COHESION.light lets it run on.
            if k > 0.05 {
                found.push((*bid, gap, k, (1. - smooth(soft / 4., soft / 2., gap)) * clamp01(COHESION.light)));
            }
        }
        found.sort_by(|p, q| p.1.total_cmp(&q.1));
        let near: Vec<Near> = found
            .iter()
            .take(4)
            .map(|&(bid, _, k, join)| {
                let d = &s.drawn[&bid];
                let b = measure(&d.lens).expect("measured above");
                // Not drawn yet this frame: it is drawn after this one, over it.
                let over = if d.seq > frame { d.seq > seq } else { true };
                near_values(&a, &b, k, join, over, pointer())
            })
            .collect();
        // (No bridge before and none now is no change: a button alone would ask for a frame on every frame.)
        let changed = match s.near.get(&id) {
            Some(n) => *n != near,
            None => !near.is_empty(),
        };
        // A bridge that changes, or a button that moves with neighbours near, is drawn again.
        if changed || (moved && !near.is_empty()) {
            redraw();
        }
        if near.is_empty() {
            s.near.remove(&id);
        } else {
            s.near.insert(id, near.clone());
        }
        near
    })
}

/// A button's glass is gone: it melts into nothing any more.
pub(crate) fn forget_drawn(id: u64) {
    MELTS.with(|m| {
        let mut m = m.borrow_mut();
        m.drawn.remove(&id);
        m.near.remove(&id);
    });
    redraw();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_flashes_and_fades() {
        let mut f = Flash::default();
        // A press at the right of a 120 × 48 button (w / h = 2.5: the wide set of values).
        f.flash(Some((40., 0.)), (120., 48.), None, None, false, false);
        f.by = true;
        assert_eq!((f.level, f.hold, f.small), (1., GLOW.hold, 0.));
        let mut t = 0.;
        // (The spread is a critically damped spring at 5/s: 99.5% of the way at 1.5 s.)
        while t < 1.5 {
            f.step(1. / 60., false);
            t += 1. / 60.;
        }
        // Held: up at its level, spread out.
        assert!((f.glow.0 - 1.).abs() < 1e-3 && f.spread.0 > 0.9);
        let g = f.glow_of(1.).unwrap();
        assert!((g.amount - GLOW.amount).abs() < 1e-2);
        assert!((g.r - 48. * (GLOW.reach + GLOW.spread * f.spread.0)).abs() < 1e-3);
        f.by = false;
        while f.step(1. / 60., false) {}
        assert!(f.glow_of(1.).is_none());
    }

    #[test]
    fn presses_add_up_to_the_stack() {
        let mut f = Flash::default();
        for _ in 0..5 {
            f.flash(None, (120., 48.), None, None, false, false);
            f.glow.0 = f.level;
        }
        assert_eq!(f.level, GLOW.stack);
    }

    #[test]
    fn light_rises_with_a_little_bounce() {
        let mut l = PressLight { press: true, ..PressLight::default() };
        let mut peak: f32 = 0.;
        for _ in 0..60 {
            l.step(1. / 60., false);
            peak = peak.max(l.glow.0);
        }
        assert!(peak > 1. && peak < 1.1, "{peak}");
        l.press = false;
        while l.step(1. / 60., false) {}
        assert_eq!(l.glow.0, 0.);
    }

    #[test]
    fn a_pull_follows_through_the_band_and_swings_back() {
        let mut p = Pull::default();
        // A small button (64 × 40): it follows from where it was pressed, 4 + 0.15 × 64 px at most.
        p.hold((100., 100.), (100., 100.), 64.);
        p.moved((160., 100.));
        let mut at = Pulled::default();
        for _ in 0..120 {
            at = p.step(1. / 60., false, 64., 40., (100., 100.), true).1;
        }
        let limit = PULL.small_reach + PULL.small_reach_per_px * 64.;
        assert!(at.x > 0.5 * limit && at.x < limit, "{}", at.x);
        assert!(at.sx > 1. && at.sy < 1.);
        p.let_go();
        let mut overshoot = 0f32;
        loop {
            let (moving, at) = p.step(1. / 60., false, 64., 40., (100., 100.), true);
            overshoot = overshoot.min(at.x);
            if !moving {
                break;
            }
        }
        assert!(overshoot < 0., "swings back past its rest like gel");
        assert_eq!(p.shown, Pulled::default());
    }
}
