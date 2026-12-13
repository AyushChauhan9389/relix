//! glass-layer.tsx: `GlassLayer`, the glass of every button (hover and press swell, the nod, the
//! pulse and `--glass-bend`, the droplet and its row (BUD), tinted and clear material, GlassOptics),
//! with the engine's part of it (the light of a press, the pull, cohesion: runtime.rs); `GlassSwap`
//! (a label or an icon that changes) and `GlassReveal` (an icon that opens into its word).
//!
//! On the web GlassLayer is a canvas put in a host element, which it reads (its size, corners,
//! fill, border, children marked `data-glass-drop`) and listens to. Natively it is a hook,
//! [`use_glass_layer`], whose [`GlassLayerHandle::wrap`] takes the host (a `rect()`): it reads the
//! host's corner radius, fill and border from the rect itself, takes them over (the glass draws
//! them: `data-glass-ready`), listens to the rect's events (chained after the rect's own), and
//! scales and moves the rect as the engine writes the host's CSS `scale` and `translate`.
//!
//! Not ported (web only): `backdrop`, `live`, `slack`, `except` (the glass reads the real backdrop,
//! every frame), `trigger` (listen to the host), the CSS fallback before the first frame, the text
//! tone (`data-glass-tone`: the caller colours its text), `followGlass` (natively glass is measured
//! as it is drawn), the blur a letter or an icon comes in out of (Freya cannot blur text).

use std::{
    rc::Rc,
    sync::atomic::{
        AtomicU64,
        Ordering,
    },
};

use freya::prelude::*;
use freya_core::{
    element::EventHandlerType,
    events::name::EventName,
};

use super::{
    constants::*,
    ease::{
        cubic_bezier,
        lerp,
        smooth,
    },
    lens::*,
    runtime::*,
    spring::{
        Sim,
        springs,
        use_sim,
    },
};

fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

fn rgb_of(c: Color) -> Rgb {
    [c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255.]
}

/// Size of the hover/press response. Matches the kit's Button. (PRESS_SCALE, HOVER_GROW and
/// MAX_GROW_PX are in lens.rs.)
pub const HOVER_SCALE: f32 = 1.04;
/// Gap between the separated droplet and the body, as a share of the height.
pub const DROPLET_GAP: f32 = 0.25;
/// A pulse: the glass swells as if hovered and pressed for this long (seconds, unless `pulse_hold` says otherwise), then lets go.
pub const PULSE: f32 = 0.16;
/// A droplet melting in: the glass nods once it is this far in (0–1 of the way out).
pub const NOD_AT: f32 = 0.15;
/// Already hovered, its hover swell is at rest: the pulse pushes its width and height instead (per second).
pub const PULSE_KICK: (f32, f32) = (24., 20.);
/// During a pulse the content stretches with the glass, each way by this much of what the pulse
/// adds to the glass's swell that way (`--glass-bend`). It comes in and fades at these rates (per second).
/// Held swollen, the content does not stay stretched: it evens out at `even`, and as the glass
/// lets go it follows at `back` (per second).
pub struct PulseBend {
    pub amount: f32,
    pub r#in: f32,
    pub out: f32,
    pub even: f32,
    pub back: f32,
}
pub const PULSE_BEND: PulseBend = PulseBend { amount: 0.5, r#in: 30., out: 5., even: 4., back: 12. };

/// `clear`: transparent glass that bends the page behind it. `tinted`: glass painted in the host's
/// own background colour, with light and shadow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassMaterial {
    #[default]
    Clear,
    Tinted,
}

/// The host's droplet (a child at its end): `Apart` (separated; it melts in while pressed) or
/// `Merged` (one body). Changing it animates the split or the merge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassDroplet {
    #[default]
    None,
    Apart,
    Merged,
}

/// How the rim bends (GlassOptics.bendMode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BendMode {
    #[default]
    Edge,
    Radial,
    Bezel,
}

/// Dark glass (on a dark page): its own tint cover (in place of `tint`), tint colour (in place of
/// black; `tint_color` still wins) and rim line. Unset values follow the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DarkOptics {
    pub tint: Option<f32>,
    pub tint_color: Option<Rgb>,
    pub border_color: Option<Rgb>,
    pub border_alpha: Option<f32>,
    pub outline_color: Option<Rgb>,
    pub outline_alpha: Option<f32>,
}

/// glass-layer.tsx `GlassOptics`: fine-tuning of the glass, read on every frame. Colours and frost
/// apply to clear glass. Every field defaults to the kit's own value (see the web's comments).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlassOptics {
    /// Tint colour. Default: white on a light page, black on a dark one.
    pub tint_color: Option<Rgb>,
    /// A line just inside the rim: its colour, opacity (0–1, default 0: none) and width in px (default 1).
    pub border_color: Option<Rgb>,
    pub border_alpha: Option<f32>,
    pub border_width: Option<f32>,
    /// An outline on the very edge of clear glass: colour (default black), opacity (default 0), width (default 1).
    pub outline_color: Option<Rgb>,
    pub outline_alpha: Option<f32>,
    pub outline_width: Option<f32>,
    /// With `blur`: how much of the frost shows over the sharp bend (default 1), × the frost at the rim (default 1).
    pub frost_mix: Option<f32>,
    pub frost_edge: Option<f32>,
    /// Saturation of what shows through (default 1).
    pub saturation: Option<f32>,
    /// Without frost: blur of the clear glass in its middle and at its rim, in mip levels (default 0.35 and 2.2).
    pub clear_blur: Option<f32>,
    pub clear_blur_edge: Option<f32>,
    /// The bend at the rim, × the kit's own (default 1).
    pub refraction: Option<f32>,
    pub bend_mode: Option<BendMode>,
    pub bend_depth: Option<f32>,
    pub bend_curve: Option<f32>,
    /// Colour split at the rim (default 0.12), magnification of the middle (default 0).
    pub dispersion: Option<f32>,
    pub magnify: Option<f32>,
    /// With a bezel: the zoom (default 1) and the light on the rim (default 0).
    pub zoom: Option<f32>,
    pub rim_shine: Option<f32>,
    /// Light on the glass, all of it (default 1).
    pub light: Option<f32>,
    pub rim: Option<f32>,
    pub rim_width: Option<f32>,
    pub bevel: Option<f32>,
    pub fresnel: Option<f32>,
    pub inner: Option<f32>,
    pub reflection: Option<f32>,
    pub caustic: Option<f32>,
    pub mirror: Option<f32>,
    /// The rim light leans towards the cursor (default true).
    pub cursor_light: Option<bool>,
    /// The drop shadow: × its strength, softness and offset (default 1).
    pub shadow: Option<f32>,
    pub shadow_softness: Option<f32>,
    pub shadow_offset: Option<f32>,
    pub shadow_flush: Option<bool>,
    pub dark: Option<DarkOptics>,
}

/// One droplet of a row (BUD; the web's children marked `data-glass-drop`): where it rests, from
/// the host's centre, and its radius (px).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BudAt {
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

/// glass-layer.tsx `GlassLayerProps`: what a glass is. Build it, then call [`use_glass_layer`].
#[derive(Clone, Debug, PartialEq)]
pub struct GlassLayer {
    pub material: GlassMaterial,
    pub droplet: GlassDroplet,
    /// A row of droplets, when there is more than one (BUD). Read with `droplet`.
    pub buds: Vec<BudAt>,
    /// Clear glass: how much of the tint covers the backdrop (0 = invisible, 1 = solid). Default 0.6.
    pub tint: f32,
    /// Clear glass: frost the backdrop with a blur of this many px, like CSS `blur()` (default 0).
    pub blur: f32,
    /// Turn the glass off and keep the host's own look.
    pub disabled: bool,
    /// Swell on hover and grow when pressed (default). `false` keeps the glass still: a surface.
    pub swell: bool,
    /// Change it (a counter) and the glass answers once: it swells as if hovered and pressed for a moment.
    pub pulse: u64,
    /// How long a pulse stays swollen before it lets go, in seconds (default 0.16: a nod).
    pub pulse_hold: Option<f32>,
    /// Hold the glass and drag: it follows the pointer a little way (PULL). Default `true`.
    pub pull: bool,
    /// Shade the glass as if it were this tall, in px (default: its own height).
    pub rest_height: Option<f32>,
    pub optics: Option<GlassOptics>,
    /// native: the page's colour (the web's `surfaceColorOf`). Left out, it is read from the backdrop.
    pub surface: Option<Rgb>,
    /// native: the host is disabled (`:disabled`, `aria-disabled`): the glass stays, but nothing
    /// swells, lights or pulls under the pointer.
    pub inert: bool,
}

impl Default for GlassLayer {
    fn default() -> Self {
        Self {
            material: GlassMaterial::Clear,
            droplet: GlassDroplet::None,
            buds: Vec::new(),
            tint: 0.6,
            blur: 0.,
            disabled: false,
            swell: true,
            pulse: 0,
            pulse_hold: None,
            pull: true,
            rest_height: None,
            optics: None,
            surface: None,
            inert: false,
        }
    }
}

impl GlassLayer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn material(mut self, m: GlassMaterial) -> Self {
        self.material = m;
        self
    }
    pub fn tinted(self) -> Self {
        self.material(GlassMaterial::Tinted)
    }
    pub fn droplet(mut self, d: GlassDroplet) -> Self {
        self.droplet = d;
        self
    }
    pub fn buds(mut self, buds: Vec<BudAt>) -> Self {
        self.buds = buds;
        self
    }
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }
    pub fn blur(mut self, blur: f32) -> Self {
        self.blur = blur;
        self
    }
    pub fn swell(mut self, swell: bool) -> Self {
        self.swell = swell;
        self
    }
    pub fn pulse(mut self, pulse: u64) -> Self {
        self.pulse = pulse;
        self
    }
    pub fn pulse_hold(mut self, hold: f32) -> Self {
        self.pulse_hold = Some(hold);
        self
    }
    pub fn pull(mut self, pull: bool) -> Self {
        self.pull = pull;
        self
    }
    pub fn rest_height(mut self, h: f32) -> Self {
        self.rest_height = Some(h);
        self
    }
    pub fn optics(mut self, optics: GlassOptics) -> Self {
        self.optics = Some(optics);
        self
    }
    pub fn surface(mut self, surface: Rgb) -> Self {
        self.surface = Some(surface);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }
}

/// What the host's own style says the glass looks like (read from the rect on every render).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct HostLook {
    /// The host's corner radius; None = a pill. Its four corners where they differ.
    corner: Option<f32>,
    corners: Option<[f32; 4]>,
    /// Tinted glass: the host's fill (rgb, alpha) and its border (rgb, alpha, width).
    fill: (Rgb, f32),
    border: Option<(Rgb, f32, f32)>,
}

/// A GlassLayer's state, stepped once a frame (the web's `view.step` and the engine's
/// `stepPull`, `stepLight`, `stepFlash` for it).
pub struct LayerState {
    props: GlassLayer,
    look: HostLook,
    /// The host's size (layout px) and its rest centre on screen.
    w: f32,
    h: f32,
    centre: (f32, f32),
    area: Area,
    hovered: bool,
    pressed: bool,
    press: (f32, f32),
    grow_x: (f32, f32),
    grow_y: (f32, f32),
    scale: (f32, f32),
    drop: (f32, f32),
    bud_springs: Vec<(f32, f32)>,
    bud_clock: f32,
    /// How much the droplet is on its way in (0–1), eased: the bridge is held flat then (see the lens).
    closing: f32,
    /// A pulse: seconds of its swell left; a nod: seconds left of a hover's swell alone.
    settle: f32,
    nod: f32,
    nod_due: bool,
    bend: f32,
    bend_from: f32,
    /// Tinted glass: the fill it fades from (the host's fill changed: hover, selected), and how far.
    fill_from: (Rgb, f32),
    color_t: f32,
    sampled: bool,
    last_pulse: u64,
    last_droplet: GlassDroplet,
    flash: Flash,
    light: PressLight,
    pull: Pull,
    pulled: Pulled,
    /// The host's scale the engine writes (`view.grow`).
    grow: f32,
}

impl LayerState {
    fn new(props: GlassLayer) -> Self {
        let apart = props.droplet == GlassDroplet::Apart;
        Self {
            last_pulse: props.pulse,
            last_droplet: props.droplet,
            // (A droplet that starts apart is out from the first frame.)
            drop: (if apart { 1. } else { 0. }, 0.),
            closing: if apart { 0. } else { 1. },
            props,
            look: HostLook::default(),
            w: 0.,
            h: 0.,
            centre: (0., 0.),
            area: Area::default(),
            hovered: false,
            pressed: false,
            press: (0., 0.),
            grow_x: (0., 0.),
            grow_y: (0., 0.),
            scale: (1., 0.),
            bud_springs: Vec::new(),
            bud_clock: 0.,
            settle: 0.,
            nod: 0.,
            nod_due: false,
            bend: 0.,
            bend_from: 0.,
            fill_from: ([1.; 3], 1.),
            color_t: 1.,
            sampled: false,
            flash: Flash::default(),
            light: PressLight::default(),
            pull: Pull::default(),
            pulled: Pulled::default(),
            grow: 1.,
        }
    }

    fn has_droplet(&self) -> bool {
        self.props.droplet != GlassDroplet::None
    }

    /// A row of droplets (more than one): where each rests, sorted, nearest first; four at most.
    fn buds(&self) -> Vec<BudAt> {
        if self.props.droplet == GlassDroplet::None || self.props.buds.len() < 2 {
            return Vec::new();
        }
        let mut b = self.props.buds.clone();
        b.sort_by(|p, q| p.x.total_cmp(&q.x));
        b.truncate(4);
        b
    }

    fn max_scale(&self) -> f32 {
        1. + (2. * MAX_GROW_PX) / self.w.max(1.)
    }

    /// The nod: a hover's swell alone. Hovered, the hover swell is at rest already: its springs are pushed instead.
    fn play_nod(&mut self) {
        self.nod_due = false;
        if self.hovered {
            self.grow_x.1 += PULSE_KICK.0;
            self.grow_y.1 += PULSE_KICK.1;
        } else {
            self.nod = PULSE;
        }
    }

    /// engine.ts `light(view)`: lit at its centre with no press behind it. A button takes the light
    /// of a press; a surface the soft light of a choice.
    pub fn light(&mut self, brief: bool) {
        let host = (self.w * self.grow, self.h * self.grow);
        if self.props.swell {
            self.flash.flash(None, host, None, None, false, brief);
        } else {
            self.flash.flash(None, host, Some(host.1), None, false, brief);
        }
    }
}

/// The web's `view.step`, then the engine's `stepPull`, `stepLight` and `stepFlash`. True while anything moves.
fn step_layer(l: &mut LayerState, dt: f32) -> bool {
    let still = false;
    let swell = l.props.swell;
    let greeting = l.settle > 0.;
    l.settle = (l.settle - dt).max(0.);
    let nodding = l.nod > 0.;
    l.nod = (l.nod - dt).max(0.);
    let hov = if l.hovered || greeting || nodding { 1. } else { 0. };
    // A pulse swells the glass as a press does, on top of the hover.
    // (A pointer that holds the glass to pull it keeps it pressed outside it too.)
    let held = l.pull.by.is_some();
    let down = l.pressed || (swell && held) || greeting;
    let target = if down { PRESS_SCALE.min(l.max_scale()) } else if hov > 0. { HOVER_SCALE.min(l.max_scale()) } else { 1. };
    let a = step_spring(&mut l.press, if down { 1. } else { 0. }, springs::PRESS, dt);
    let b = step_spring(&mut l.grow_x, hov, springs::HOVER_X, dt);
    let c = step_spring(&mut l.grow_y, hov, springs::HOVER_Y, dt);
    let d = step_spring(&mut l.scale, target, springs::PRESS, dt);
    let apart = l.props.droplet == GlassDroplet::Apart && !l.pressed;
    let buds = l.buds();
    let row = !buds.is_empty();
    let mut e = if l.has_droplet() {
        let k = if row {
            if apart { springs::BUD_BODY } else { springs::BUD_IN }
        } else if apart {
            springs::DROPLET_OUT
        } else {
            springs::DROPLET_IN
        };
        step_spring(&mut l.drop, if apart { 1. } else { 0. }, k, dt)
    } else {
        false
    };
    // The row: the body pulls back first, then the droplets come out, one a moment after the other.
    l.bud_clock = if row && apart { l.bud_clock + dt } else { 0. };
    l.bud_springs.resize(buds.len(), (0., 0.));
    for i in 0..buds.len() {
        let out = apart && l.bud_clock >= BUD.wait + if i > 0 { BUD.lead + (i - 1) as f32 * BUD.stagger } else { 0. };
        if step_spring(&mut l.bud_springs[i], if out { 1. } else { 0. }, if out { springs::BUD_OUT } else { springs::BUD_IN }, dt) || (apart && !out) {
            e = true;
        }
    }
    l.closing = clamp01(l.closing + if apart { -1. } else { 1. } * dt * 12.);
    if l.nod_due && (apart || l.drop.0 < NOD_AT) {
        l.play_nod();
    }
    // The content follows the glass while the pulse lasts, and lets go as it settles.
    l.bend = clamp01(l.bend + ((if greeting { 1. } else { 0. }) - l.bend) * (dt * if greeting { PULSE_BEND.r#in } else { PULSE_BEND.out }).min(1.));
    if !greeting && l.bend < 0.004 {
        l.bend = 0.;
    }
    l.bend_from = clamp01(l.bend_from + (hov - l.bend_from) * (dt * if hov > l.bend_from { PULSE_BEND.even } else { PULSE_BEND.back }).min(1.));
    // The engine writes the host's scale: this, times the stretch of a pull.
    l.grow = l.scale.0;
    let fading = 1. - l.color_t > 0.004;
    l.color_t = if fading { l.color_t + (1. - l.color_t) * (dt * 14.).min(1.) } else { 1. };
    let stepped = a || b || c || d || e || greeting || nodding || l.nod_due || l.bend > 0. || fading;
    // After the view's own springs: its `grow` is this frame's.
    let (pulling, pulled) = l.pull.step(dt, still, l.w, l.h, l.centre, l.props.pull && swell);
    l.pulled = pulled;
    // (Both lights of a press: what a surface takes, and a button's flash.)
    let lit = l.light.step(dt, still);
    let flashing = l.flash.step(dt, still);
    stepped || pulling || lit || flashing
}

static IDS: AtomicU64 = AtomicU64::new(1);

/// A GlassLayer in a component: its state and its frame. Wrap the host with it.
#[derive(Clone, PartialEq)]
pub struct GlassLayerHandle {
    sim: Sim<LayerState>,
    id: u64,
}

/// glass-layer.tsx `GlassLayer`, as a hook: the glass of a host, with its springs, the light of a
/// press, the pull and cohesion. Call it on every render with the glass's props, then wrap the host.
pub fn use_glass_layer(props: GlassLayer) -> GlassLayerHandle {
    let id = use_hook(|| IDS.fetch_add(1, Ordering::Relaxed));
    let sim = use_sim(|| LayerState::new(props.clone()), step_layer);
    use_hook(remember_window);
    use_drop(move || forget_drawn(id));
    let mut state = sim.state;
    // Props are read on every frame: changing them redraws, never rebuilds.
    let (pulse, droplet) = {
        let l = state.peek();
        (l.last_pulse != props.pulse, l.last_droplet != props.droplet)
    };
    if state.peek().props != props || pulse || droplet {
        let mut l = state.write();
        // The droplet splitting off or melting in: the glass swells once, as under a hover. A
        // droplet melting in swells once it is in: pushed while it is still out, its end would
        // stick out past the body's.
        if droplet {
            let from = l.last_droplet;
            l.last_droplet = props.droplet;
            if from != GlassDroplet::None && props.droplet != GlassDroplet::None && props.swell {
                if props.droplet == GlassDroplet::Merged && l.drop.0 >= NOD_AT {
                    l.nod_due = true;
                } else {
                    l.play_nod();
                }
            }
        }
        // The pulse: the glass swells as under a hover and a press at once, and lets go. Hovered,
        // its hover swell is at rest already: those springs are pushed, so it wobbles. A button is
        // lit as it swells, as by a press at its centre (the engine's rule, above GLOW).
        if pulse {
            l.last_pulse = props.pulse;
            if props.swell {
                if l.hovered {
                    l.grow_x.1 += PULSE_KICK.0;
                    l.grow_y.1 += PULSE_KICK.1;
                }
                l.settle = props.pulse_hold.unwrap_or(PULSE).max(0.);
                l.light(false);
            }
        }
        l.props = props;
        drop(l);
        sim.wake();
    }
    GlassLayerHandle { sim, id }
}

/// Puts `extra` after the handler the rect already has for `name` (both run).
fn chain<T: 'static>(
    rect: &mut Rect,
    name: EventName,
    wrap: impl Fn(EventHandler<Event<T>>) -> EventHandlerType,
    unwrap: impl Fn(&EventHandlerType) -> Option<EventHandler<Event<T>>>,
    extra: impl FnMut(&Event<T>) + 'static,
) {
    let handlers = rect.event_handlers_mut();
    let own = handlers.get(&name).and_then(&unwrap);
    let extra = Rc::new(std::cell::RefCell::new(extra));
    let handler: EventHandler<Event<T>> = EventHandler::new(move |e: Event<T>| {
        (extra.borrow_mut())(&e);
        if let Some(own) = &own {
            own.call(e);
        }
    });
    handlers.insert(name, wrap(handler));
}

fn pointer_handler(rect: &mut Rect, name: EventName, extra: impl FnMut(&Event<PointerEventData>) + 'static) {
    chain(
        rect,
        name,
        EventHandlerType::Pointer,
        |h| match h {
            EventHandlerType::Pointer(h) => Some(h.clone()),
            _ => None,
        },
        extra,
    );
}

fn key_handler(rect: &mut Rect, name: EventName, extra: impl FnMut(&Event<KeyboardEventData>) + 'static) {
    chain(
        rect,
        name,
        EventHandlerType::Keyboard,
        |h| match h {
            EventHandlerType::Keyboard(h) => Some(h.clone()),
            _ => None,
        },
        extra,
    );
}

fn sized_handler(rect: &mut Rect, extra: impl FnMut(&Event<SizedEventData>) + 'static) {
    // (As `on_sized` does: the element reports its size.)
    rect.layout_mut().layout.has_layout_references = true;
    chain(
        rect,
        EventName::Sized,
        EventHandlerType::Sized,
        |h| match h {
            EventHandlerType::Sized(h) => Some(h.clone()),
            _ => None,
        },
        extra,
    );
}

fn is_mouse(e: &PointerEventData) -> bool {
    matches!(e, PointerEventData::Mouse(_))
}

fn is_press_key(key: &Key) -> bool {
    matches!(key, Key::Named(NamedKey::Enter)) || matches!(key, Key::Character(c) if c == " ")
}

impl GlassLayerHandle {
    /// The content's stretch while a pulse lasts (`--glass-bend`): put it on the content that
    /// should stretch with the glass, as `scale`. (1, 1) the rest of the time.
    pub fn bend(&self) -> (f32, f32) {
        let l = self.sim.state.read();
        if l.bend <= 0. {
            return (1., 1.);
        }
        let by = l.bend * PULSE_BEND.amount * 2. * HOVER_GROW;
        (1. + (by * (l.grow_x.0 - l.bend_from) * l.h) / l.w.max(1.), 1. + by * (l.grow_y.0 - l.bend_from))
    }

    /// The host's scale as the engine writes it (`view.grow`, without a pull's stretch).
    pub fn grow(&self) -> f32 {
        self.sim.state.read().grow
    }

    /// A droplet of the row's element rides with it: where it is from its place (px), its size
    /// (× its own) and how far out it is (0–1): `--glass-drop-x`, `--glass-drop-size`, `--glass-drop-out`.
    pub fn ride(&self, i: usize) -> (f32, f32, f32) {
        let l = self.sim.state.read();
        let buds = l.buds();
        let Some(b) = buds.get(i) else { return (0., 1., 1.) };
        let d = l.bud_springs.get(i).map_or(0., |s| s.0).min(1. + BUD.overshoot);
        let size = lerp(BUD.seed, 1., smooth(0., (BUD.grown + i as f32 * BUD.grown_step).min(1.), d));
        let x = lerp(lerp(buds[0].x, b.x, clamp01(BUD.from)), b.x, d);
        (x - b.x, size, clamp01(d))
    }

    /// `lightGlass` / engine.ts `light`: lights the glass once at its centre, with no press behind it.
    pub fn light(&self, brief: bool) {
        self.sim.state.clone().write().light(brief);
        self.sim.wake();
    }

    /// Whether a light is still on this glass (engine.ts `lit`).
    pub fn lit(&self) -> bool {
        let l = self.sim.state.read();
        l.flash.on() || l.light.on()
    }

    /// The host, as glass: its corners, fill and border are the glass's now; it is scaled and moved
    /// as the engine writes the host's `scale` and `translate`; its events drive the glass.
    pub fn wrap(&self, mut rect: Rect) -> Element {
        let sim = self.sim.clone();
        let mut state = sim.state;
        // What the host's own style says (read on every render, as the web re-reads it on a change).
        {
            let style = rect.style_mut();
            let r = style.corner_radius;
            let (tl, tr, br, bl) = (r.top_left(), r.top_right(), r.bottom_right(), r.bottom_left());
            let fill = match &style.background {
                Fill::Color(c) => (rgb_of(*c), c.a() as f32 / 255.),
                _ => ([0.; 3], 0.),
            };
            let border = style.borders.first().filter(|b| b.width.top > 0.).map(|b| (rgb_of(b.fill), b.fill.a() as f32 / 255., b.width.top));
            let disabled = state.peek().props.disabled;
            if !disabled {
                // `data-glass-ready`: the host drops its background and border; the glass draws them.
                style.background = Fill::Color(Color::TRANSPARENT);
                style.borders.clear();
            }
            let l = state.peek();
            let (w, h) = (l.w, l.h);
            drop(l);
            // The glass takes the host's corners; round enough is a pill. A host whose corners differ keeps each its own.
            let corner = if tl >= w.min(h) / 2. - 0.5 { None } else { Some(tl) };
            let four = [tl, tr, br, bl];
            let corners = (corner.is_some() && four.iter().any(|c| (c - tl).abs() > 0.01)).then_some(four);
            let look = HostLook { corner, corners, fill, border };
            if state.peek().look != look {
                let mut l = state.write();
                // Colours cross-fade: from the fill as it is now to the new one.
                if l.sampled && l.look.fill != look.fill {
                    let t = l.color_t;
                    let now = (mix_rgb(l.fill_from.0, l.look.fill.0, t), lerp(l.fill_from.1, l.look.fill.1, t));
                    l.fill_from = now;
                    l.color_t = 0.;
                }
                l.sampled = true;
                l.look = look;
                drop(l);
                sim.wake();
            }
        }
        let l = state.read();
        if l.props.disabled {
            drop(l);
            return rect.into();
        }
        let surface = l.props.surface;
        let lens = surface.map_or_else(
            || {
                // The page's colour is read from the backdrop as the glass is drawn: a lens for a
                // light page and one for a dark page, the glass picks one.
                let light = lens_of(&l, [1., 1., 1.]);
                let dark = lens_of(&l, [0., 0., 0.]);
                light.map(|mut lens| {
                    lens.page = Some(self.id);
                    lens.dark = dark.map(Rc::new);
                    lens
                })
            },
            |s| lens_of(&l, s),
        );
        let swell = l.props.swell;
        let grow = l.grow;
        let pulled = l.pulled;
        drop(l);
        let (sx, sy) = (grow * pulled.sx, grow * pulled.sy);
        // The host is moved by the pull and scaled: content included. The glass moves with it.
        if pulled.x != 0. || pulled.y != 0. {
            rect = rect.offset_x(pulled.x / sx).offset_y(pulled.y / sy);
        }
        if sx != 1. || sy != 1. {
            rect = rect.scale((sx, sy));
        }

        sized_handler(&mut rect, {
            let sim = sim.clone();
            move |e: &Event<SizedEventData>| {
                let area = e.area;
                let mut state = sim.state;
                if state.peek().area != area {
                    let mut l = state.write();
                    l.area = area;
                    l.w = area.width();
                    l.h = area.height();
                    l.centre = (area.center().x, area.center().y);
                    drop(l);
                    sim.wake();
                }
            }
        });
        pointer_handler(&mut rect, EventName::PointerEnter, {
            let sim = sim.clone();
            move |e: &Event<PointerEventData>| {
                let mut state = sim.state;
                if !state.peek().props.swell || state.peek().props.inert || !is_mouse(e) {
                    return;
                }
                state.write().hovered = true;
                sim.wake();
            }
        });
        pointer_handler(&mut rect, EventName::PointerLeave, {
            let sim = sim.clone();
            move |_: &Event<PointerEventData>| {
                let mut state = sim.state;
                let mut l = state.write();
                l.pressed = false;
                l.hovered = false;
                drop(l);
                sim.wake();
            }
        });
        pointer_handler(&mut rect, EventName::PointerDown, {
            let sim = sim.clone();
            move |e: &Event<PointerEventData>| {
                let mut state = sim.state;
                let at = e.global_location();
                let (x, y) = (at.x as f32, at.y as f32);
                let mut l = state.write();
                // The press belongs to the innermost glass under it.
                if l.props.inert || !claim_press(l.area) {
                    return;
                }
                let (cx, cy) = l.centre;
                let host = (l.w * l.grow, l.h * l.grow);
                if l.props.swell {
                    l.pressed = true;
                    // A button's flash (GLOW): where the press lands, held until the pointer lets go.
                    l.flash.flash(Some((x - cx, y - cy)), host, None, None, false, false);
                    l.flash.by = true;
                    // Pull (PULL): the press holds the glass, which follows it.
                    if l.props.pull && PULL.on {
                        let size = l.w.max(l.h);
                        l.pull.hold((x, y), (cx, cy), size);
                    }
                }
                // LIGHT: it stays at the point of the glass it began at.
                if LIGHT.on {
                    l.light.press = true;
                    l.light.x = x - cx;
                    l.light.y = y - cy;
                    l.light.on_blob = false;
                }
                drop(l);
                sim.wake();
            }
        });
        pointer_handler(&mut rect, EventName::GlobalPointerUp, {
            let sim = sim.clone();
            move |_: &Event<PointerEventData>| {
                let mut state = sim.state;
                let l = state.peek();
                let any = l.pressed || l.flash.by || l.light.press || l.pull.by.is_some();
                drop(l);
                if any {
                    let mut l = state.write();
                    l.pressed = false;
                    l.flash.by = false;
                    l.light.press = false;
                    l.pull.let_go();
                    drop(l);
                    sim.wake();
                }
            }
        });
        pointer_handler(&mut rect, EventName::GlobalPointerMove, {
            let sim = sim.clone();
            move |e: &Event<PointerEventData>| {
                let at = e.global_location();
                let (x, y) = (at.x as f32, at.y as f32);
                if is_mouse(e) {
                    pointer_moved(x, y);
                }
                let mut state = sim.state;
                if state.peek().pull.by.is_some() {
                    state.write().pull.moved((x, y));
                    sim.wake();
                }
            }
        });
        // Space or Enter on the focused control lights the middle of its glass while the key is down.
        key_handler(&mut rect, EventName::KeyDown, {
            let sim = sim.clone();
            move |e: &Event<KeyboardEventData>| {
                if !is_press_key(&e.key) {
                    return;
                }
                let mut state = sim.state;
                let mut l = state.write();
                if l.props.inert {
                    return;
                }
                if l.props.swell && !l.flash.key {
                    let host = (l.w * l.grow, l.h * l.grow);
                    l.flash.flash(None, host, None, None, false, false);
                    l.flash.key = true;
                }
                if LIGHT.on && !l.light.key && !l.light.press {
                    l.light.x = 0.;
                    l.light.y = 0.;
                }
                l.light.key = LIGHT.on;
                drop(l);
                sim.wake();
            }
        });
        key_handler(&mut rect, EventName::KeyUp, {
            let sim = sim.clone();
            move |e: &Event<KeyboardEventData>| {
                if !is_press_key(&e.key) {
                    return;
                }
                let mut state = sim.state;
                let mut l = state.write();
                l.flash.key = false;
                l.light.key = false;
                drop(l);
                sim.wake();
            }
        });
        // (Until its size is known there is no glass yet: the host listens all the same.)
        let Some(mut lens) = lens else {
            return rect.into();
        };
        lens.button = swell.then_some(self.id);
        if let Some(dark) = &mut lens.dark {
            Rc::make_mut(dark).button = lens.button;
        }
        lens.wrap(rect)
    }
}

/// glass-layer.tsx `lens`: the shape to draw on this frame, for a page of colour `surface`. None
/// when there is nothing to draw (too small, or tinted glass with nothing to paint).
fn lens_of(l: &LayerState, surface: Rgb) -> Option<Lens> {
    let (w, h) = (l.w, l.h);
    if w < 2. || h < 2. {
        return None;
    }
    let props = &l.props;
    let clear = props.material == GlassMaterial::Clear;
    let o = props.optics.unwrap_or_default();
    let o_some = props.optics.is_some();
    let look = l.look;
    // Colours: clear glass is tinted white on a light page and black on a dark one (yours first);
    // tinted glass is the host's own fill and border, laid over the page.
    let luminance = 0.2126 * surface[0] + 0.7152 * surface[1] + 0.0722 * surface[2];
    let mut dark_glass = false;
    let (color, border, border_alpha, outline) = if clear {
        // Yours first; on a dark page, the dark glass's own colour before plain black.
        let custom = o.tint_color.or(if luminance > 0.5 { None } else { o.dark.and_then(|d| d.tint_color) });
        let tc = custom.unwrap_or(if luminance > 0.5 { [1.; 3] } else { [0.; 3] });
        dark_glass = 0.2126 * tc[0] + 0.7152 * tc[1] + 0.0722 * tc[2] <= 0.5;
        // An optional line just inside the rim.
        let d = o.dark.unwrap_or_default();
        let (bc, ba) = if dark_glass { (d.border_color.or(o.border_color), d.border_alpha.or(o.border_alpha)) } else { (o.border_color, o.border_alpha) };
        let border = bc.filter(|_| ba.unwrap_or(0.) > 0.);
        let border_alpha = if border.is_some() { clamp01(ba.unwrap_or(0.)) } else { 1. };
        let (oc, oa) = if dark_glass { (d.outline_color.or(o.outline_color), d.outline_alpha.or(o.outline_alpha)) } else { (o.outline_color, o.outline_alpha) };
        let outline = (oa.unwrap_or(0.) > 0.).then(|| Outline { color: oc.unwrap_or([0.; 3]), alpha: clamp01(oa.unwrap_or(0.)), width: o.outline_width.unwrap_or(1.).max(0.) });
        (tc, border, Some(border_alpha), outline)
    } else {
        // (A change of fill cross-fades from where it was.)
        let fill = mix_rgb(l.fill_from.0, look.fill.0, l.color_t);
        let fa = lerp(l.fill_from.1, look.fill.1, l.color_t);
        let next = mix_rgb(surface, fill, fa);
        let next_border = look.border.filter(|b| b.2 > 0. && b.1 > 0.02).map(|b| mix_rgb(next, b.0, b.1));
        // Tinted glass with nothing to paint draws nothing.
        if look.fill.1 < 0.02 && next_border.is_none() {
            return None;
        }
        (next, next_border, None, None)
    };
    // The host itself is scaled; the glass inside the canvas is divided by that scale.
    let p = l.press.0.clamp(-0.12, 1.15);
    let s = l.scale.0.max(0.5);
    let k = lerp(1., PRESS_SCALE.min(l.max_scale()), p) / s;
    let grow = (h * HOVER_GROW) / s;
    let buds = l.buds();
    let row = !buds.is_empty();
    let has_droplet = l.has_droplet();
    let t = if has_droplet { l.drop.0.clamp(0., if row { 1.2 } else { 1.06 }) } else { 0. };
    let bud_pull = if row { (w / 2. - (buds[0].x - buds[0].r - (buds[1].x - buds[1].r - buds[0].x - buds[0].r).max(0.))).max(0.) } else { 0. };
    let pull = if row { bud_pull * t } else { h * (1. + DROPLET_GAP) * t };
    // The glass is shaded for this height: its own, or the one it has at rest (`restHeight`).
    let sh = props.rest_height.unwrap_or(h).max(1.);
    let hy = (h / 2.) * k + grow * l.grow_y.0;
    // Swollen, the droplet's end sits a little off the body's. It joins it as the two become one.
    let drop_x = (w / 2. - h / 2.) * k + grow * lerp(l.grow_x.0 - l.grow_y.0, l.grow_x.0 * 0.5, smooth(0., 0.15, t));
    // A row's droplets rest inside the host; the canvas keeps room for the furthest one's swing past its place.
    let swing = if row { ((buds[buds.len() - 1].x - (w / 2. - bud_pull)) * BUD.overshoot).ceil() + 2. } else { 0. };
    let reach = ((w / 2.) * k + grow * l.grow_x.0).max(if !row && t > 0.001 { drop_x + hy } else { 0. });
    // A pull stretches the host. That stretch is undone on this canvas and drawn by the glass itself.
    let (px, py) = (l.pulled.sx, l.pulled.sy);
    // Room for the longest a pull can make it, taken once.
    let most = if px == 1. && py == 1. { 0. } else if w.max(h) <= PULL.small_until { PULL.small_stretch_max } else { PULL.stretch_max };
    // A button also keeps room for its side of a bridge to glass it melts into (COHESION).
    let melt = if props.swell { (cohesion_softness(h) / 4.).ceil() + 3. } else { 0. };
    // A drop shadow tuned softer or further than the kit's own needs more room below and beside the glass.
    let cast = o.shadow.unwrap_or(1.) > 0.;
    let softly = (if props.swell { 34. } else { 34. * 0.6 }) * o.shadow_softness.unwrap_or(1.).max(0.05) * 1.5;
    let below = ((if props.swell { 22. } else { 22. * 0.5 }) * o.shadow_offset.unwrap_or(1.).max(0.) * 1.6 + softly) / DESIGN_HEIGHT;
    let beside = if cast && o.shadow_softness.unwrap_or(1.) > 1. { ((sh * softly) / DESIGN_HEIGHT).ceil() + 8. } else { 0. };
    // A bezel: its bevel's width and the pull at the very edge, in px.
    let bevel_width = if o.bend_mode != Some(BendMode::Bezel) {
        0.
    } else {
        match o.bend_depth {
            None => (0.3 * w.min(h)).min(36.),
            Some(d) => (clamp01(d) * w.min(h)) / 2.,
        }
    };
    let bezel = (bevel_width > 0.).then(|| Bezel {
        depth: bevel_width,
        bend: o.refraction.unwrap_or(2.) * 0.5 * bevel_width,
        zoom: o.zoom,
        split: Some(0.2 * o.dispersion.unwrap_or(0.6).max(0.)),
        shine: o.rim_shine,
    });
    // (One that bends the other way reads the page past its own edge: room for that.)
    let outward = bezel.filter(|b| b.bend < 0.).map_or(0., |b| (-b.bend).ceil() + 2.);
    let pad_x = 8f32.max((reach * (1. + most) - w / 2. + 2.).ceil()).max(melt).max(swing).max(beside).max(outward);
    let above = 10f32.max((hy * (1. + most) - h / 2. + 2.).ceil()).max(melt).max((beside / 3.).ceil()).max(outward);
    // Below the glass the canvas keeps room for its drop shadow; glass that casts none needs no more there than above it.
    let pad_bottom = (if !cast { above } else { (sh * 0.8f32.max(below + 0.08) + 4.).round() + if beside > 0. { 8. } else { 0. } }).max(outward);
    let pad_top = above;
    let pc = clamp01(l.press.0);
    let unit = sh / DESIGN_HEIGHT;
    let bevel = lerp(DESIGN_HEIGHT * 0.42, 62., pc);
    // Square corners swell with the glass.
    let radius = look.corner.map_or(999., |c| c * (hy / (h / 2.)));
    let each = look.corners.map(|cs| cs.map(|r| r * (hy / (h / 2.))));
    // The engine scales the shadow with the light too; divide it back out, so they tune apart.
    let strength = o.light.unwrap_or(1.).clamp(0., 3.).max(1e-4);
    // The gooey bridge opens as the droplet leaves and closes once it has snapped.
    let bridge = h * 0.34 * py * smooth(0., 0.15, t) * (1. - smooth(0.8, 1., t));
    // On its way in, the bridge only fills the dip between the two: the end stays as tall as the rest.
    let dip = (hy * py).hypot((pull * k * px) / 2.) - hy * py;
    let droplets: Vec<Drop> = if !row {
        Vec::new()
    } else {
        buds.iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let d = l.bud_springs.get(i).map_or(0., |s| s.0).min(1. + BUD.overshoot);
                let size = lerp(BUD.seed, 1., smooth(0., (BUD.grown + i as f32 * BUD.grown_step).min(1.), d));
                let x = lerp(lerp(buds[0].x, b.x, clamp01(BUD.from)), b.x, d);
                if d <= 0.001 {
                    return None;
                }
                let soft = sh * BUD.softness * smooth(0., 0.15, d) * (1. - smooth(0.8, 1., d));
                // On its way in a droplet is let go of sooner: its bridge would swell the body's end.
                Some(Drop { x, y: b.y, r: b.r * size, k: soft * (1. - 0.6 * l.closing) })
            })
            .collect()
    };
    let lens = Lens {
        // The canvas is placed against the host; a pull moves it with the host (`translate`).
        left: -pad_x + l.pulled.x / l.grow.max(0.5),
        top: -pad_top + l.pulled.y / l.grow.max(0.5),
        width: w + 2. * pad_x,
        height: h + pad_top + pad_bottom,
        unit,
        cx: pad_x + w / 2.,
        cy: pad_top + h / 2.,
        hx: ((w / 2. - pull / 2.) * k + grow * l.grow_x.0) * px,
        hy: hy * py,
        radius,
        corners: each,
        body_x: (-pull / 2.) * k * px,
        droplets,
        droplet: (!row && t > 0.001).then_some(Droplet { x: drop_x * px, r: hy * py, k: lerp(bridge, bridge.min(4. * dip), l.closing) }),
        // Shading bands deeper than a square corner would meet in diagonal seams: the bevel
        // stays within the corner, and the bend keeps the depth it has on a pill.
        bevel: (if look.corner.is_none() { bevel } else { bevel.min((radius / unit) * 1.2) }) * o.bevel.unwrap_or(1.).max(0.05),
        band: if look.corner.is_none() || has_droplet { None } else { Some(bevel * 0.35 * o.bend_depth.unwrap_or(1.).max(0.05)) },
        shadow: (0.12 * lerp(0.55, 1., pc) * o.shadow.unwrap_or(1.).max(0.)) / strength,
        shadow_softness: 34. * lerp(0.6, 1., pc) * o.shadow_softness.unwrap_or(1.).max(0.05),
        shadow_offset: 22. * lerp(0.5, 1., pc) * o.shadow_offset.unwrap_or(1.).max(0.),
        shadow_flush: o.shadow_flush.unwrap_or(false),
        strength,
        tune: o_some.then_some(Tune {
            rim: o.rim,
            rim_width: o.rim_width,
            fresnel: o.fresnel,
            inner: o.inner,
            reflection: o.reflection,
            caustic: o.caustic,
            mirror: o.mirror,
            bend_curve: o.bend_curve,
            bend_depth: o.bend_depth,
            saturation: o.saturation,
            frost_edge: o.frost_edge,
        }),
        color,
        border,
        border_alpha: if clear { border_alpha } else { None },
        border_width: if clear { o.border_width } else { None },
        outline,
        surface,
        edge_clear: 0.2,
        cursor_light: o.cursor_light.unwrap_or(true),
        pointer_light: Some(true),
        // What the rim of clear glass mirrors: the page around it. Tinted glass mirrors nothing.
        reflection: clear.then_some(Reflection { height: sh }),
        refraction: clear.then(|| Refraction {
            refract: lerp(44., 37., pc) * o.refraction.unwrap_or(1.).max(0.),
            magnify: o.magnify.unwrap_or(0.).max(0.),
            dispersion: o.dispersion.unwrap_or(0.12).max(0.),
            blur_center: o.clear_blur.unwrap_or(0.35).max(0.),
            blur_edge: o.clear_blur_edge.unwrap_or(2.2).max(0.),
            frost: clamp01(if dark_glass { o.dark.and_then(|d| d.tint).unwrap_or(props.tint) } else { props.tint }),
            blur: Some(props.blur),
            blur_mix: o.frost_mix,
            radial: (o.bend_mode == Some(BendMode::Radial)).then(|| 0.065 * o.refraction.unwrap_or(1.).max(0.)),
            bezel,
        }),
        screen_x: l.centre.0,
        screen_y: l.centre.1,
        scale: Some(l.grow),
        // The engine's lights for it.
        glow: l.flash.glow_of(l.grow),
        lit: l.light.lit(),
        unstretch: Some((px, py)),
        ..Lens::default()
    };
    Some(lens)
}

// ------------------------------------------------------------------ GlassSwap

/// What a glass button says or shows, as GlassSwap tells one look from the next.
#[derive(Clone, PartialEq)]
pub enum Swap {
    /// Plain text: comes in letter by letter, each letter out of the dark.
    Text(String),
    /// Anything else (an icon): rises in as one piece. The key says when it is another look.
    Piece(Element, u64),
}

/// glass-layer.tsx `GlassSwap`: what a button says or shows, changing as it does in every glass
/// button. When it becomes something else, plain text comes in letter by letter (`glass-letter`:
/// 0.4 s ease-out, each letter 10 ms after the one before, out of blur and the dark), anything else
/// rises in as one piece (`glass-in`: 0.38 s cubic-bezier(.2,.8,.2,1), from 4 px down and out of a
/// soft blur). Nothing plays for what was there from the start. (Not literal: no blur.)
#[derive(Clone, PartialEq)]
pub struct GlassSwap {
    look: Swap,
    color: Option<Color>,
    key: DiffKey,
}

impl GlassSwap {
    pub fn text(text: impl Into<String>) -> Self {
        Self { look: Swap::Text(text.into()), color: None, key: DiffKey::None }
    }
    pub fn piece(element: impl Into<Element>, look: u64) -> Self {
        Self { look: Swap::Piece(element.into(), look), color: None, key: DiffKey::None }
    }
    /// The text's colour (the letters come out of the dark towards it). Default: inherited (white).
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl KeyExt for GlassSwap {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// `--glass-letter-time` / `--glass-swap-time` (default tempo).
const LETTER_TIME: f32 = 0.4;
const LETTER_GAP: f32 = 0.01;
const SWAP_TIME: f32 = 0.38;

fn same_look(a: &Swap, b: &Swap) -> bool {
    match (a, b) {
        (Swap::Text(x), Swap::Text(y)) => x == y,
        (Swap::Piece(_, x), Swap::Piece(_, y)) => x == y,
        _ => false,
    }
}

impl Component for GlassSwap {
    fn render(&self) -> impl IntoElement {
        // (turn, seconds since it changed)
        let sim = use_sim(|| (0u32, 10f32, self.look.clone()), |s: &mut (u32, f32, Swap), dt| {
            s.1 += dt;
            s.1 < 2.
        });
        let mut state = sim.state;
        if !same_look(&state.peek().2, &self.look) {
            let mut s = state.write();
            s.0 += 1;
            s.1 = 0.;
            s.2 = self.look.clone();
            drop(s);
            sim.wake();
        }
        let (turn, since) = {
            let s = state.read();
            (s.0, s.1)
        };
        match &self.look {
            Swap::Text(text) => {
                if turn == 0 {
                    let mut r = rect().child(text.clone());
                    if let Some(c) = self.color {
                        r = r.color(c);
                    }
                    return r.into_element();
                }
                let c = self.color.unwrap_or(Color::WHITE);
                rect()
                    .horizontal()
                    .children(
                        text.chars()
                            .enumerate()
                            .map(|(i, ch)| {
                                // ease-out, from { opacity: 0; filter: brightness(0) }
                                let q = cubic_bezier(0., 0., 0.58, 1., ((since - i as f32 * LETTER_GAP) / LETTER_TIME).clamp(0., 1.));
                                let dark = |v: u8| (v as f32 * q) as u8;
                                rect().opacity(q).color(Color::from_argb(c.a(), dark(c.r()), dark(c.g()), dark(c.b()))).child(ch.to_string()).into()
                            })
                            .collect::<Vec<Element>>(),
                    )
                    .into_element()
            }
            Swap::Piece(element, _) => {
                if turn == 0 {
                    return rect().child(element.clone()).into_element();
                }
                let q = cubic_bezier(0.2, 0.8, 0.2, 1., (since / SWAP_TIME).clamp(0., 1.));
                rect().opacity(q).offset_y(4. * (1. - q)).child(element.clone()).into_element()
            }
        }
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

// ------------------------------------------------------------------ GlassReveal

/// glass-layer.tsx GLASS_REVEAL: 320 ms that begin as gently as they end.
pub const GLASS_REVEAL_TIME: f32 = 0.32;
pub fn glass_reveal_ease(t: f32) -> f32 {
    cubic_bezier(0.4, 0., 0.6, 1., t)
}

/// glass-layer.tsx `GlassReveal`: an icon that opens into its word, and back. The button grows or
/// shrinks to what it shows (the word is measured) and its far edge cuts the word; nothing slides.
/// `keep`: the icon stays and the word comes in beside it (its space `gap` its own); otherwise the
/// word takes the icon's place, the two fading through each other.
#[derive(Clone, PartialEq)]
pub struct GlassReveal {
    icon: Element,
    word: String,
    shown: bool,
    keep: bool,
    gap: f32,
    key: DiffKey,
}

impl GlassReveal {
    pub fn new(icon: impl Into<Element>, word: impl Into<String>, shown: bool) -> Self {
        Self { icon: icon.into(), word: word.into(), shown, keep: false, gap: 8., key: DiffKey::None }
    }
    pub fn keep(mut self, keep: bool) -> Self {
        self.keep = keep;
        self
    }
    /// The space between the icon and the word (`--glass-gap`; half an em by default on the web).
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }
}

impl KeyExt for GlassReveal {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// A CSS transition of one value (GLASS_REVEAL's timing).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tween {
    from: f32,
    to: f32,
    t: f32,
}

impl Tween {
    fn at(v: f32) -> Self {
        Self { from: v, to: v, t: GLASS_REVEAL_TIME }
    }
    fn value(&self) -> f32 {
        lerp(self.from, self.to, glass_reveal_ease(self.t / GLASS_REVEAL_TIME))
    }
    fn go(&mut self, to: f32) -> bool {
        if to == self.to {
            return false;
        }
        self.from = self.value();
        self.to = to;
        self.t = 0.;
        true
    }
    fn step(&mut self, dt: f32) -> bool {
        self.t = (self.t + dt).min(GLASS_REVEAL_TIME);
        self.t < GLASS_REVEAL_TIME
    }
}

struct Reveal {
    open: Tween,
    word: f32,
    icon: f32,
}

impl Component for GlassReveal {
    fn render(&self) -> impl IntoElement {
        let shown = if self.shown { 1. } else { 0. };
        let sim = use_sim(|| Reveal { open: Tween::at(shown), word: 0., icon: 0. }, |r: &mut Reveal, dt| r.open.step(dt));
        let mut state = sim.state;
        if state.peek().open.to != shown {
            state.write().open.go(shown);
            sim.wake();
        }
        let (open, word_w, icon_w) = {
            let r = state.read();
            (r.open.value(), r.word, r.icon)
        };
        // The word, measured on its own (a sizer far wider than any word, so it is not wrapped).
        // (Far above the page: in place it would lie over whatever is beside the word and take its pointer.)
        let sizer = rect().position(Position::new_absolute().top(-20000.)).width(Size::px(4000.)).opacity(0.).interactive(Interactive::No).child(
            rect().horizontal().padding((0., 0., 0., if self.keep { self.gap } else { 0. })).child(label().text(self.word.clone()).max_lines(1)).on_sized(
                move |e: Event<SizedEventData>| {
                    let w = e.area.width();
                    if state.peek().word != w {
                        state.write().word = w;
                    }
                },
            ),
        );
        let word = rect().horizontal().padding((0., 0., 0., if self.keep { self.gap } else { 0. })).child(label().text(self.word.clone()).max_lines(1));
        if self.keep {
            // Until the word is measured it is as wide as it is, or not there.
            let width = if word_w > 0. { Size::px(word_w * open) } else if self.shown { Size::auto() } else { Size::px(0.) };
            return rect()
                .horizontal()
                .cross_align(Alignment::center())
                .child(self.icon.clone())
                .child(rect().width(width).overflow(Overflow::Clip).opacity(open).child(word))
                .child(sizer)
                .into_element();
        }
        // The word takes the icon's place: the two one over the other, fading through each other.
        let icon_sizer = rect().position(Position::new_absolute()).opacity(0.).interactive(Interactive::No).child(self.icon.clone()).on_sized(move |e: Event<SizedEventData>| {
            let w = e.area.width();
            if state.peek().icon != w {
                state.write().icon = w;
            }
        });
        let width = if word_w > 0. && icon_w > 0. { Size::px(lerp(icon_w, word_w, open)) } else { Size::auto() };
        rect()
            .width(width)
            .overflow(Overflow::Clip)
            .child(rect().opacity(open).child(word))
            .child(rect().position(Position::new_absolute()).opacity(1. - open).child(self.icon.clone()))
            .child(sizer)
            .child(icon_sizer)
            .into_element()
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

