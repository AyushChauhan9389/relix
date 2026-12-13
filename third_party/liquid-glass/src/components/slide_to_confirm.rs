//! glass-slide-to-confirm.tsx: GlassSlideToConfirm — a slide-to-confirm track whose thumb is a
//! liquid glass lens. Drag the thumb to the end to run one deliberate action; let go early and it
//! springs back:
//!
//! ```text
//!   GlassSlideToConfirm::new("Slide to send $240", on_confirm).pending_label("Sending").success_label("Sent")
//!
//!   idle      ( › )  Slide to send $240       the thumb rests as frosted white glass; the label
//!                                             is dim and a band of light keeps crossing it, at
//!                                             rest and under the glass alike (`shimmer`)
//!   drag      ███═( › )  to send $240         clear glass: it bends the fill and the label
//!                                             it passes and stretches with its speed; its
//!                                             icon takes the fill's text colour; the fill trails it
//!                                             on a bridge that thins as they pull apart,
//!                                             and the track swells around it like a membrane.
//!                                             The end confirms as the thumb reaches it, finger
//!                                             still down; against the start the wall gives a little
//!   pending              Sending ((◌))        the track draws in to a ring around the thumb; the
//!                                             chevron gives way to a spinner
//!   success                 Sent  ( ✓ )       the glass takes the fill's colour and the
//!                                             chevron's stroke bends into a check. It stays
//!                                             confirmed, unless `reset_after` is set: then the
//!                                             track opens first, the label leaving with its edge,
//!                                             and the thumb flies home after it, squashing a little
//!                                             as it lands against the start
//! ```
//!
//! Keyboard: arrow keys move the thumb in tenths, End confirms, Home returns, and holding
//! Space or Enter glides it to the end. Colour the fill with `fill_color` / `fill_text`. COPY VERBATIM. MIT.
//!
//! Native port, what is not word for word and why (long notes: docs/notes/slide-port.md):
//! - The web lays the track out in the DOM (spans, CSS clip paths, masks) and paints it again into
//!   the glass's picture. Natively the track is painted once with Skia (a rect's render callback):
//!   the bed and the fill are the web's own path strings (`Path::from_svg`), the labels Skia
//!   paragraphs, the shimmer's band a gradient on the lit label. The glass reads it as the real
//!   backdrop, so `refraction.paint`, `paintBand` and the lit label's kept picture are not needed.
//! - The flat white disc and the success disc (`disc`, `done`) are the web's fallback without
//!   WebGL2: natively the lens is always drawn, so they never show.
//! - A custom `icon` swaps with the check by scale and opacity: Freya cannot blur an element, so
//!   the swap's `blur` is left out.
//! - Reduced motion, `IntersectionObserver` (visibility) and the `blur` event are not reported by
//!   Freya: the slide moves, shimmers and holds as on a visible page with motion.
//! - The engine's parts (press light, flash, pointer) are runtime.rs's: marked `// runtime:` where
//!   the component feeds them by hand.

use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    rc::Rc,
    time::{
        Duration,
        Instant,
    },
};

use freya::prelude::*;
use freya_core::{
    io::timer::timer,
    lifecycle::task::spawn_in_scope,
    prelude::current_scope_id,
    style::{
        default_fonts::default_fonts,
        render_callback::{
            RenderContext as FillContext,
            RenderTarget,
        },
    },
};
use skia_safe::{
    self as sk,
    textlayout::{
        FontCollection,
        Paragraph,
        ParagraphBuilder,
        ParagraphStyle,
        TextStyle,
    },
};

use super::shared::key_of;
use crate::{
    engine::{
        Flash,
        Lens,
        PressLight,
        Refraction,
        Reflection,
        Rgb,
        Spring,
        cubic_bezier,
        lerp,
        pointer_moved,
        smooth,
        springs,
        step_spring,
        use_sim,
    },
    sweep::{
        PullPage,
        sweep_playing,
        sweep_sink,
    },
};

/// The slide's state: waiting to be slid, running its action, or done.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GlassSlideState {
    #[default]
    Idle,
    Pending,
    Success,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GlassSlideSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

/// The thumb is designed 80 units tall; the optics are scaled to the slider's 120-unit lens.
const OPTION_UNITS: f32 = 80.;
/// A flick confirms too: let go while the thumb still moves forward at least `speed` px per ms
/// (over the last `window` ms of the drag) and is past `from` of the way, and it confirms as if
/// dragged to the end. Slower, or short of `from`, it goes back home.
struct FlickTune {
    speed: f32,
    from: f32,
    window: f32,
}
const FLICK: FlickTune = FlickTune { speed: 0.6, from: 0.5, window: 80. };
const OPTICS: f32 = (OPTION_UNITS * 1.35) / 120.;
/// The lens swells evenly while it is held or travels, so the thumb stays round.
const SWELL: f32 = 0.12;
/// Speed stretches the thumb along its travel, like a drop: up to +20 % wide, −12 % tall.
const STRETCH_W: f32 = 0.2;
const STRETCH_H: f32 = 0.12;
/// The fill's tail follows the thumb about 90 ms behind and overshoots it by a hair as it lands.
const TAIL: Spring = Spring { omega: 17., zeta: 0.8 };
/// The bridge between the tail and the thumb pinches in by this share of their distance, up to this share of the thumb's radius.
const NECK_SLOPE: f32 = 0.2;
const NECK_PINCH: f32 = 0.74;
/// The track swells around the held thumb like a membrane: a bell this share of the track's height tall…
const BULGE: f32 = 0.043;
/// …this many thumb radii wide, growing by up to this share with the thumb's speed…
const BULGE_REACH: f32 = 1.35;
const BULGE_SPEED: f32 = 0.8;
/// …on an underdamped spring, so its edge wobbles once as it settles.
const MEMBRANE: Spring = Spring { omega: 24., zeta: 0.32 };
/// A thumb that lands past the end takes the track's end with it, by this share of its way…
const RUBBER_TRACK: f32 = 0.78;
/// …but neither end of the track ever reaches further out than this (px), however hard the pull.
const OVERFLOW: f32 = 16.;
/// Pushed against the start the thumb leans into the wall: the wall gives this share of its way (up to the thumb's inset).
const WALL_GIVE: f32 = 0.75;
/// Landing against the start (not pushed there by a finger) the thumb squashes instead of passing
/// the wall: narrower by this share per thumb width it pushes in, at most this share, and taller
/// by this share of that.
const SQUASH_RATE: f32 = 1.15;
const SQUASH: f32 = 0.2;
const SQUASH_TALL: f32 = 0.6;
/// With `mirror`, the thumb's mark glows while the glass is clear: a faint white light, just
/// around itself (`drop-shadow(0 0 5px rgb(255 255 255 / 0.35))`, coming in over 200 ms).
const MARK_GLOW: (f32, f32, f32) = (5., 0.35, 0.2);
/// The fill swells with the track, by this share of the track's bell.
const FILL_BULGE: f32 = 0.8;
/// Reaching this far (px) out from under the thumb, the fill is fully shown.
const FILL_SHOWN: f32 = 6.;
/// The track's and the fill's shape at rest (`inset(8px 0 round 999px)`): their boxes are 8 px
/// taller on both sides, to leave the swell room.
const REST_INSET: f32 = 8.;
/// Holding Space or Enter glides the thumb to the end in this many seconds.
const HOLD_SECONDS: f32 = 0.9;
/// Milliseconds between two idle nudges.
const HINT_EVERY: u64 = 4200;
/// The label's shimmer (motion-primitives' Text Shimmer, at its defaults): the label is dim, and a
/// band of light reaching `spread` px per letter to either side of its middle crosses it from left
/// to right every `seconds`, from `reach` % of the label's width before it to as far past it.
struct ShimmerTune {
    seconds: f32,
    spread: f32,
    reach: f32,
}
const SHIMMER: ShimmerTune = ShimmerTune { seconds: 2., spread: 2., reach: 75. };
/// Once confirmed, the spinner takes the chevron's place when the track is this far drawn in.
const SPIN_AT: f32 = 0.6;
const SPIN: Spring = Spring { omega: 18., zeta: 1. };
/// On a success the white disc dissolves into the fill's colour…
const DISSOLVE: Spring = Spring { omega: 40., zeta: 1. };
/// …and the chevron's three points travel to the check's.
const MORPH: Spring = Spring { omega: 20., zeta: 1. };
/// A custom `icon` cannot bend into the check: the two swap in place instead. The one that leaves
/// shrinks to this scale and fades, while the other comes in the same way reversed, both at once
/// and in about 0.3 s. (The web also blurs them by `SWAP_BLUR` px.)
const SWAP: Spring = Spring { omega: 30., zeta: 1. };
const SWAP_SCALE: f32 = 0.25;
/// Opening again, the dissolved disc stays until the track is this far drawn in, and the thumb waits at the end until it is this close to open.
const REFORM: f32 = 0.75;
const REOPEN: f32 = 0.09;
/// As the check appears the thumb swells and settles, as a button does under the pointer: by this
/// share of its width at most, on the button's own two springs (a kick that peaks at about 1 on each).
const POP: f32 = 0.12;
const POP_KICK_X: f32 = 29.;
const POP_KICK_Y: f32 = 18.7;
/// The track counts as drawn in around the thumb from here on (0–1 of the way): a success shows only then.
const DRAWN: f32 = 0.99;
/// The track draws into the thumb, and opens out of it again, in one glide that does not rebound.
const DRAW: Spring = Spring { omega: 13.4, zeta: 1. };
/// Once the track is open again the thumb flies home, quicker than an early release springs back.
const HOME: Spring = Spring { omega: 22., zeta: 0.75 };
/// The status's way in (`data-glass-in`: GlassStyles' `glass-in`, .38 s, cubic-bezier(.2,.8,.2,1), from 4 px below and clear).
const SWAP_IN: f32 = 0.38;
/// The spinner turns once in this many seconds (GlassStyles' `glass-spin`).
const SPIN_TURN: f32 = 0.8;
/// The icon's colour change (`transition-colors duration-150`, Tailwind's ease).
const INK_TIME: f32 = 0.15;

/// Track height, text size, icon size, thumb (inset 4 px), and where both copies of the label begin.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Sizes {
    h: f32,
    text: f32,
    svg: f32,
    thumb: f32,
    label: f32,
}

fn sizes(size: GlassSlideSize) -> Sizes {
    match size {
        GlassSlideSize::Sm => Sizes { h: 40., text: 13., svg: 16., thumb: 32., label: 40. },
        GlassSlideSize::Md => Sizes { h: 48., text: 14., svg: 18., thumb: 40., label: 48. },
        GlassSlideSize::Lg => Sizes { h: 56., text: 15., svg: 20., thumb: 48., label: 56. },
        GlassSlideSize::Xl => Sizes { h: 96., text: 20., svg: 32., thumb: 88., label: 96. },
    }
}

// The thumb's mark is one stroke of three points: a chevron at 0, a check at 1.
const CHEVRON: [f32; 6] = [9.5, 5.5, 16., 12., 9.5, 18.5];
const CHECK: [f32; 6] = [4.5, 12.75, 10.5, 18.75, 19.5, 5.25];
fn mark_path(k: f32) -> String {
    let p: Vec<f32> = (0..6).map(|i| (lerp(CHEVRON[i], CHECK[i], k) * 100.).round() / 100.).collect();
    format!("M{} {}L{} {}L{} {}", p[0], p[1], p[2], p[3], p[4], p[5])
}
const SPINNER: &str = "M21 12a9 9 0 1 1-6.22-8.56";

/// Tailwind 4's colours the web's classes name.
mod ink {
    pub const NEUTRAL_300: u32 = 0xd4d4d4;
    pub const NEUTRAL_400: u32 = 0xa1a1a1;
    pub const NEUTRAL_500: u32 = 0x737373;
    pub const NEUTRAL_600: u32 = 0x525252;
    pub const NEUTRAL_900: u32 = 0x171717;
    pub const RED_400: u32 = 0xff6467;
    pub const RED_600: u32 = 0xe7000b;
    pub const BLUE: u32 = 0x3291ff;
}
fn hex(v: u32) -> Color {
    Color::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn rgb_of(c: Color) -> Rgb {
    [c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255.]
}
fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::from_argb(m(a.a(), b.a()), m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}
fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}
fn round3(v: f32) -> f32 {
    (v * 1000.).round() / 1000.
}

/// What `on_confirm_async` gives: the action, which may fail with a message.
type Confirm = Rc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), String>>>>>;
/// A custom icon, drawn in the thumb's ink (the web's `currentColor`).
type Icon = Rc<dyn Fn(Color) -> Element>;

/// GlassSlideToConfirm. `GlassSlideToConfirm::new(label, on_confirm)`; the rest are the web's props.
#[derive(Clone)]
pub struct GlassSlideToConfirm {
    label: String,
    on_confirm: EventHandler<()>,
    confirm: Option<Confirm>,
    on_confirm_error: Option<EventHandler<String>>,
    pending_label: Option<String>,
    success_label: Option<String>,
    error_label: Option<String>,
    threshold: f32,
    reset_after: u64,
    hint: bool,
    shimmer: bool,
    icon: Option<Icon>,
    size: GlassSlideSize,
    fill_color: Color,
    fill_text: Color,
    fill: bool,
    mirror: bool,
    disabled: bool,
    width: Option<f32>,
    light: bool,
    surface: Option<Color>,
    pull: Option<PullPage>,
    key: DiffKey,
}

impl PartialEq for GlassSlideToConfirm {
    fn eq(&self, o: &Self) -> bool {
        self.label == o.label
            && self.on_confirm == o.on_confirm
            && match (&self.confirm, &o.confirm) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && self.on_confirm_error == o.on_confirm_error
            && self.pending_label == o.pending_label
            && self.success_label == o.success_label
            && self.error_label == o.error_label
            && self.threshold == o.threshold
            && self.reset_after == o.reset_after
            && self.hint == o.hint
            && self.shimmer == o.shimmer
            && match (&self.icon, &o.icon) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && self.size == o.size
            && self.fill_color == o.fill_color
            && self.fill_text == o.fill_text
            && self.fill == o.fill
            && self.mirror == o.mirror
            && self.disabled == o.disabled
            && self.width == o.width
            && self.light == o.light
            && self.surface == o.surface
            && self.pull == o.pull
            && self.key == o.key
    }
}

impl GlassSlideToConfirm {
    /// `label`: the instruction, written in the track and used as the slider's name ("Slide to send
    /// $240"). `on_confirm` runs once the thumb reaches the end; the slide then shows its success
    /// (use `on_confirm_async` to stay pending until an action settles).
    pub fn new(label: impl Into<String>, on_confirm: impl Into<EventHandler<()>>) -> Self {
        Self {
            label: label.into(),
            on_confirm: on_confirm.into(),
            confirm: None,
            on_confirm_error: None,
            pending_label: None,
            success_label: None,
            error_label: None,
            threshold: 0.9,
            reset_after: 0,
            hint: true,
            shimmer: true,
            icon: None,
            size: GlassSlideSize::Md,
            fill_color: hex(ink::BLUE),
            fill_text: Color::WHITE,
            fill: true,
            mirror: false,
            disabled: false,
            width: Some(250.),
            light: false,
            surface: None,
            pull: None,
            key: DiffKey::None,
        }
    }

    /// The action, as a future: the slide stays pending until it settles. `Err` springs the thumb
    /// back to the start and calls `on_confirm_error`.
    pub fn on_confirm_async<F: Future<Output = Result<(), String>> + 'static>(mut self, f: impl Fn() -> F + 'static) -> Self {
        self.confirm = Some(Rc::new(move || Box::pin(f())));
        self
    }

    /// Called when the action fails; the thumb springs back to the start.
    pub fn on_confirm_error(mut self, f: impl Into<EventHandler<String>>) -> Self {
        self.on_confirm_error = Some(f.into());
        self
    }

    /// Written beside the spinner while the action runs.
    pub fn pending_label(mut self, label: impl Into<String>) -> Self {
        self.pending_label = Some(label.into());
        self
    }

    /// Written beside the check once it succeeds.
    pub fn success_label(mut self, label: impl Into<String>) -> Self {
        self.success_label = Some(label.into());
        self
    }

    /// The same as `success_label` (kept from the first version of this component).
    pub fn done_label(self, label: impl Into<String>) -> Self {
        self.success_label(label)
    }

    /// Replaces the instruction after a failure, until the next slide.
    pub fn error_label(mut self, label: impl Into<String>) -> Self {
        self.error_label = Some(label.into());
        self
    }

    /// Share of the track the thumb must pass before letting go confirms (default 0.9). The end itself confirms without letting go.
    pub fn threshold(mut self, threshold: f32) -> Self {
        self.threshold = threshold;
        self
    }

    /// Milliseconds after a success before the track opens again. `0` (the default) stays confirmed.
    pub fn reset_after(mut self, ms: u64) -> Self {
        self.reset_after = ms;
        self
    }

    /// Nudge the thumb every few seconds until it has been touched, to show that it moves (default true).
    pub fn hint(mut self, hint: bool) -> Self {
        self.hint = hint;
        self
    }

    /// The label is dim and a band of light crosses it again and again (default true). `false` leaves the label plain.
    pub fn shimmer(mut self, shimmer: bool) -> Self {
        self.shimmer = shimmer;
        self
    }

    /// The thumb's idle icon (default: a chevron, which bends into the check).
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        let icon = icon.into_element();
        self.icon = Some(Rc::new(move |_| icon.clone()));
        self
    }

    /// The thumb's idle icon, drawn in the thumb's ink: dark on the frosted glass, the fill's text
    /// colour while the glass is clear (the web's icon in `currentColor`, such as `bg-current`).
    pub fn icon_with(mut self, icon: impl Fn(Color) -> Element + 'static) -> Self {
        self.icon = Some(Rc::new(icon));
        self
    }

    pub fn size(mut self, size: GlassSlideSize) -> Self {
        self.size = size;
        self
    }

    /// The fill the thumb pulls behind it (the web's `fillClassName` `bg-*`; default #3291FF).
    pub fn fill_color(mut self, color: impl Into<Color>) -> Self {
        self.fill_color = color.into();
        self
    }

    /// The text written on the fill, and the icon while the glass is clear (`text-*`; default white).
    pub fn fill_text(mut self, color: impl Into<Color>) -> Self {
        self.fill_text = color.into();
        self
    }

    /// `false` leaves the track bare: the thumb pulls no fill behind it, and `fill_color` colours the success alone.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// The held thumb's rim mirrors the page around the track: a colourful neighbour lights the rim that faces it, and the icon glows.
    pub fn mirror(mut self, mirror: bool) -> Self {
        self.mirror = mirror;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The track's width in px (default 250; the web's is its parent's, `w-full`: see `fill_width`).
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The track takes its parent's width (the web's `w-full`).
    pub fn fill_width(mut self) -> Self {
        self.width = None;
        self
    }

    /// The light theme's colours (the web's default, without `dark:`). Dark by default.
    pub fn light(mut self, light: bool) -> Self {
        self.light = light;
        self
    }

    /// The colour of the page the slide lies on (the web's `surfaceColorOf(parent)`). Left out, the
    /// glass reads it from what is painted around it (`Lens::page`).
    pub fn surface(mut self, surface: impl Into<Color>) -> Self {
        self.surface = Some(surface.into());
        self
    }

    /// The page leans in as this slide is pulled (`pullPage`): see [`crate::sweep::pull_page`].
    pub fn pull(mut self, pull: PullPage) -> Self {
        self.pull = Some(pull);
        self
    }
}

impl KeyExt for GlassSlideToConfirm {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Input {
    None,
    Drag,
    Hold,
    Keys,
}

/// What the gesture reads: always the latest props (the web's `live`).
#[derive(Clone)]
struct Live {
    threshold: f32,
    hint: bool,
    disabled: bool,
    state: GlassSlideState,
    fill: bool,
    shimmers: bool,
    /// The default chevron bends into the check (`ink`); a custom icon swaps with it.
    ink: bool,
    pull: Option<PullPage>,
    run: Rc<dyn Fn()>,
}

/// What `write` lays out each frame (the web writes it to the DOM).
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    p: f32,
    /// Where the thumb sits, past its rest (px).
    shown: f32,
    track_left: f32,
    track_right: f32,
    fill_left: f32,
    fill_width: f32,
    /// The fill's outline in its own box (an SVG path), or its pill at rest.
    fill_path: Option<String>,
    /// How much of the fill shows (0: hidden).
    fill_show: f32,
    bed_path: Option<String>,
    bed_opacity: f32,
    label_shift: f32,
    fade: f32,
    status_opacity: f32,
    mark: f32,
    spinner: f32,
    check: f32,
    path: String,
    /// A custom icon's and the check's scale while they swap.
    glyph_scale: f32,
    check_scale: f32,
    value_now: u32,
}

struct Slide {
    live: Rc<RefCell<Live>>,
    // Geometry (px): track width and height, thumb diameter and inset, the thumb's travel.
    w: f32,
    h: f32,
    d: f32,
    pad: f32,
    travel: f32,
    /// The slide's own place in the window (for the glass's place and the cursor light).
    at: (f32, f32),
    // The gesture. `locked`: the thumb's home is the end (the action is running or done).
    input: Input,
    locked: bool,
    arrived: bool,
    // Opening again: the track opens first, the thumb waits at the end.
    reopening: bool,
    drag_goal: f32,
    grab: f32,
    /// Where the finger has been lately: for a flick.
    trail: Vec<(f32, Instant)>,
    hold: f32,
    key_value: f32,
    nudged: bool,
    lens_on: bool,
    x: (f32, f32),
    // The fill's tail: it trails the thumb both ways.
    tail: (f32, f32),
    stretch_x: f32,
    stretch_y: f32,
    // The membrane: how far the track is pushed outward around the held thumb (0…1 and a wobble).
    swell: (f32, f32),
    // The thumb is flying home after the track opened again.
    homing: bool,
    press: (f32, f32),
    collapse: (f32, f32),
    // The thumb's marks: the spinner's share, the disc dissolved into the fill, chevron (0) to check (1).
    spin: (f32, f32),
    dissolve: (f32, f32),
    morph: (f32, f32),
    swap: (f32, f32),
    // The swell that greets the check, wider and taller on springs of their own.
    pop_x: (f32, f32),
    pop_y: (f32, f32),
    greeted: bool,
    /// `data-glass-traveling`: the glass is clear and the icon written in the fill's text colour.
    traveling: bool,
    /// How far the icon's colour has come (its 150 ms transition), and the mark's glow (200 ms).
    ink_t: f32,
    glow_t: f32,
    // The label's shimmer: its band runs while the label shows (not once the track has drawn in).
    faded: bool,
    shimmering: bool,
    band_from: Instant,
    spinner_from: Instant,
    // runtime: the engine's light of a press on this glass (`lights`) and its flash (`flashes`).
    light: PressLight,
    flash: Flash,
    look: Look,
}

impl Slide {
    fn new(live: Rc<RefCell<Live>>) -> Self {
        let now = Instant::now();
        let locked = live.borrow().state != GlassSlideState::Idle;
        Self {
            live,
            w: 0.,
            h: 0.,
            d: 0.,
            pad: 0.,
            travel: 1.,
            at: (0., 0.),
            input: Input::None,
            locked,
            arrived: locked,
            reopening: false,
            drag_goal: 0.,
            grab: 0.,
            trail: vec![],
            hold: 0.,
            key_value: 0.,
            nudged: false,
            lens_on: false,
            x: (0., 0.),
            tail: (0., 0.),
            stretch_x: 1.,
            stretch_y: 1.,
            swell: (0., 0.),
            homing: false,
            press: (0., 0.),
            collapse: (if locked { 1. } else { 0. }, 0.),
            spin: (0., 0.),
            dissolve: (0., 0.),
            morph: (0., 0.),
            swap: (0., 0.),
            pop_x: (0., 0.),
            pop_y: (0., 0.),
            greeted: false,
            traveling: false,
            ink_t: 0.,
            glow_t: 0.,
            faded: false,
            shimmering: false,
            band_from: now,
            spinner_from: now,
            light: PressLight::default(),
            flash: Flash::default(),
            look: Look::default(),
        }
    }

    /// `measure`: the geometry, from the slide's size.
    fn measure(&mut self, w: f32, s: Sizes) {
        self.w = w;
        self.h = s.h;
        self.d = s.thumb;
        self.pad = (self.h - self.d) / 2.;
        self.travel = (self.w - self.h).max(1.);
        if self.arrived && self.input == Input::None {
            self.x.0 = self.travel;
            self.tail.0 = self.travel;
        }
        // (The glass is always drawn natively: it starts once the slide is laid out.)
        self.lens_on = self.w > 0.;
    }

    fn commit(&mut self) {
        self.locked = true;
        self.input = Input::None;
    }

    fn sync_shimmer(&mut self) {
        let on = self.live.borrow().shimmers && !self.faded;
        if on == self.shimmering {
            return;
        }
        self.shimmering = on;
        if on {
            self.band_from = Instant::now();
        }
    }

    /// Writes the springs out: thumb, fill, both labels, the retreating track.
    fn write(&mut self) {
        let (w, h, d, pad, travel) = (self.w, self.h, self.d, self.pad, self.travel);
        let p = clamp01(self.x.0 / travel);
        let c = clamp01(self.collapse.0);
        let off = c * travel;
        let r = d / 2.;
        // Landing against the start the thumb squashes into the wall; a finger only leans it in.
        let push = if self.input == Input::Drag { 0. } else { (-self.x.0).max(0.) };
        let squash = SQUASH.min((SQUASH_RATE * push) / d);
        // Where the thumb sits: past the start it leans in only as far as its squashed edge stays inside the track.
        let at = self.x.0.max(-(pad + r * squash));
        let shown = at;
        // The fill starts at the thumb's squashed edge, so its cap stays under the disc.
        let back = 0f32.min(shown + r * squash);
        // In the fill's own box: where the tail's cap and the thumb sit.
        let tail_at = (self.tail.0 - off - back).max(0.);
        let head_at = (shown - off - back).max(0.);
        let gap = head_at - tail_at;
        let shift = 12. * p;
        let speed = clamp01(self.x.1.abs() / (22. * d));
        // Against the start the wall gives a little; past the end the track stretches after the thumb.
        let lead = OVERFLOW.min(WALL_GIVE * pad.min((-at).max(0.)));
        let stretch = OVERFLOW.min(RUBBER_TRACK * (at - travel).max(0.));
        self.stretch_x = (1. + STRETCH_W * speed) * (1. - squash) * (1. + POP * self.pop_x.0);
        self.stretch_y = (1. - STRETCH_H * speed) * (1. + SQUASH_TALL * squash) * (1. + POP * self.pop_y.0);
        let fade = round3((1. - 0.7 * p) * (1. - smooth(0., 1. / 3., c)));
        // The membrane: how far the held thumb pushes the track outward, and how wide that bell is.
        let amp = self.swell.0.max(0.) * BULGE * h * (1. + BULGE_SPEED * speed);
        let reach = (BULGE_REACH * d) / 2.;
        let rim = 8.;
        let margin = 8.;
        // The fill's outline: the tail's pill and the thumb's disc, joined by a bridge that thins as
        // they pull apart. Its long edges rise with the track's bell, a little less.
        let lift = amp * FILL_BULGE;
        let fill_path = if gap > 0.5 || lift > 0.02 {
            let a = tail_at + r;
            let b = head_at + r;
            let rise = |at: f32| lift * (-((at - b) / reach).powi(2)).exp();
            let steps = ((a - r) / 6.).round().max(1.) as i32;
            let mut upper = String::new();
            let mut lower = String::new();
            for i in 0..=steps {
                let at = r + ((a - r) * i as f32) / steps as f32;
                let up = rise(at);
                upper += &format!("L{:.1} {:.2}", at, rim - up);
                lower = format!("L{:.1} {:.2}{}", at, rim + d + up, lower);
            }
            let mut end = a;
            let mut over = String::new();
            let mut under = String::new();
            if gap > 0.5 {
                let waist = (NECK_SLOPE * gap).min(NECK_PINCH * r);
                let mid = format!("{:.1}", a + gap / 2.);
                let top = format!("{:.2}", rim + waist);
                let low = format!("{:.2}", rim + d - waist);
                over = format!("C{mid} {top} {mid} {top} {:.1} {:.2}", b, rim - rise(b));
                under = format!("C{mid} {low} {mid} {low} {:.1} {:.2}", a, rim + d + rise(a));
                end = b;
            }
            let first = rise(r);
            let last = rise(end);
            let cap = |by: f32| format!("A{} {:.2} 0 0 1 ", r, r + by);
            Some(format!(
                "M{r} {:.2}{upper}{over}{}{:.1} {:.2}{under}{lower}{}{r} {:.2}Z",
                rim - first,
                cap(last),
                end,
                rim + d + last,
                cap(first),
                rim - first
            ))
        } else {
            None
        };
        // Lying only under the thumb, the fill would just fringe its edge: under the glass it shows
        // only as far as the glass is clear, so the frosting lens never rims itself in blue. It comes
        // out over its first few pixels of reach. A bare track never shows it.
        let out = tail_at.max(head_at) - 0.5;
        let show = if self.live.borrow().fill {
            lerp(if self.lens_on { clamp01(self.press.0) } else { 0. }, 1., clamp01(out / FILL_SHOWN))
        } else {
            0.
        };
        let fill_show = if show < 0.01 { 0. } else if show > 0.99 { 1. } else { round3(show) };
        // The track's outline: a pill whose long edges rise in a bell around the thumb.
        let width = w - off + lead + stretch;
        let bed_path = if amp > 0.02 && width - h > 1. {
            let big_r = h / 2.;
            let centre = pad + shown + d / 2. - off + lead;
            let rise = |at: f32| amp * (-((at - centre) / reach).powi(2)).exp();
            let steps = ((width - h) / 6.).round().max(2.) as i32;
            let mut upper = String::new();
            let mut lower = String::new();
            for i in 0..=steps {
                let at = big_r + ((width - h) * i as f32) / steps as f32;
                let up = rise(at);
                upper += &format!("L{:.1} {:.2}", at, margin - up);
                lower = format!("L{:.1} {:.2}{}", at, margin + h + up, lower);
            }
            let start = rise(big_r);
            let end = rise(width - big_r);
            let cap = |by: f32| format!("A{} {:.2} 0 0 1 ", big_r, big_r + by);
            Some(format!(
                "M{big_r} {:.2}{upper}{}{:.1} {:.2}{lower}{}{big_r} {:.2}Z",
                margin - start,
                cap(end),
                width - big_r,
                margin + h + end,
                cap(start),
                margin - start
            ))
        } else {
            None
        };
        self.faded = fade < 0.01;
        let s = round3(clamp01(self.spin.0));
        let u = round3(clamp01(self.dissolve.0));
        let k = round3(clamp01(self.morph.0));
        // How far the check has taken the icon's place.
        let v = round3(clamp01(self.swap.0));
        let swapping = v > 0. && v < 1.;
        self.look = Look {
            p,
            shown,
            track_left: off - lead,
            track_right: -stretch,
            fill_left: off + back,
            fill_width: tail_at.max(head_at) + d,
            fill_path,
            fill_show,
            bed_path,
            // The grey track gives way under it, so no grey rim shows around the disc.
            bed_opacity: if u > 0. { round3(1. - u) } else { 1. },
            label_shift: shift,
            fade,
            status_opacity: round3(smooth(0.5, 1., c)),
            mark: round3((1. - s) * (1. - v)),
            spinner: s,
            check: round3((1. - s) * v),
            path: mark_path(k),
            glyph_scale: if swapping { round3(lerp(1., SWAP_SCALE, v)) } else { 1. },
            check_scale: if swapping && !self.live.borrow().ink { round3(lerp(SWAP_SCALE, 1., v)) } else { 1. },
            value_now: (p * 100.).round() as u32,
        };
    }

    /// One step of every spring.
    fn tick(&mut self, dt: f32, still: bool) -> bool {
        let travel = self.travel;
        let d = self.d;
        let mut goal = if self.locked { travel } else { 0. };
        match self.input {
            // The finger may pass the start: the thumb follows it there ever less. It never passes
            // the end, which confirms as it is reached (`on_move`).
            Input::Drag => {
                goal = if self.drag_goal < 0. {
                    (self.pad * self.drag_goal) / (d / 2. - self.drag_goal)
                } else {
                    self.drag_goal.min(travel)
                }
            }
            Input::Keys => goal = self.key_value * travel,
            Input::Hold => {
                self.hold = if still { 1. } else { (self.hold + dt / HOLD_SECONDS).min(1.) };
                goal = self.hold * travel;
                if self.hold >= 1. {
                    self.commit();
                }
            }
            Input::None => {}
        }
        let mut moving = false;
        if still {
            self.x = (goal, 0.);
            self.tail = (goal, 0.);
            self.swell = (0., 0.);
        } else {
            let following = self.input == Input::Drag || self.input == Input::Hold;
            if self.input != Input::None {
                self.homing = false;
            }
            let a = step_spring(&mut self.x, goal, if following { springs::DRAG } else if self.homing { HOME } else { springs::SLIDE }, dt);
            if !a {
                self.homing = false;
            }
            // The lens stays clear until it is within 6 % of the thumb's width from its target.
            let open = self.lens_on && (following || (self.x.0 - goal).abs() > d * 0.06);
            let b = self.lens_on && step_spring(&mut self.press, if open { 1. } else { 0. }, springs::PRESS, dt);
            if self.lens_on {
                // While the lens is clear the icon is written in the fill's text colour. On a bare track
                // the clear glass shows the page itself, so a thumb that has landed keeps that colour
                // until the lens is half frosted over: the icon then never sits dark on dark glass.
                let landing = self.locked && self.input == Input::None && !self.live.borrow().fill && self.press.0 > 0.5;
                if !open && !landing {
                    self.traveling = false;
                } else {
                    self.traveling = true;
                }
            }
            let c = step_spring(&mut self.tail, self.x.0, TAIL, dt);
            let e = step_spring(&mut self.swell, if following { 1. } else { 0. }, MEMBRANE, dt);
            moving = a || b || c || e;
        }
        // The thumb reached the end: the action starts and the track draws into the thumb.
        let mut run = false;
        if self.locked && !self.arrived && !self.reopening && (self.x.0 - travel).abs() <= d * 0.06 {
            self.arrived = true;
            self.nudged = true;
            run = true;
        }
        let target = if self.arrived { 1. } else { 0. };
        let mut closing = false;
        if still {
            self.collapse = (target, 0.);
        } else {
            closing = step_spring(&mut self.collapse, target, DRAW, dt);
        }
        // The track is open again: the thumb goes home.
        let mut freed = false;
        if self.reopening && self.collapse.0 <= REOPEN {
            self.reopening = false;
            self.locked = false;
            freed = true;
            self.homing = true;
        }
        let now = self.live.borrow().state;
        // A success shows once the track has drawn in around the thumb, however soon it came: the
        // glass takes the fill's colour and the icon turns into the check only then.
        let confirmed = now == GlassSlideState::Success && self.input == Input::None && self.collapse.0 > DRAWN;
        // The check's first frame kicks the swell, once per success.
        if confirmed && !self.greeted && !still {
            self.pop_x.1 += POP_KICK_X;
            self.pop_y.1 += POP_KICK_Y;
            // The thumb is lit as it swells, as a button is by a press (the engine's rule, above GLOW).
            // runtime: `engine.light(view, { on: disc, press: true, brief: true })`.
            self.flash.flash(None, (self.w, self.h), None, Some((d, d)), true, true);
        }
        self.greeted = confirmed;
        let spin_goal = if now == GlassSlideState::Pending && self.collapse.0 > SPIN_AT { 1. } else { 0. };
        // Opening again, the disc forms back once the track has let go of the thumb.
        let dissolve_goal = if confirmed || (now != GlassSlideState::Success && self.dissolve.0 > 0.5 && self.collapse.0 > REFORM) { 1. } else { 0. };
        let morph_goal = if confirmed { 1. } else { 0. };
        let ink = self.live.borrow().ink;
        let mut marking = false;
        if still {
            self.spin = (spin_goal, 0.);
            self.dissolve = (dissolve_goal, 0.);
            self.swap = (dissolve_goal, 0.);
            self.morph = (morph_goal, 0.);
            self.pop_x = (0., 0.);
            self.pop_y = (0., 0.);
        } else {
            // The spinner comes in softly and leaves as fast as the disc dissolves.
            if spin_goal > 0. && self.spin.0 <= 0. {
                self.spinner_from = Instant::now();
            }
            let a = step_spring(&mut self.spin, spin_goal, if spin_goal > 0. { SPIN } else { DISSOLVE }, dt);
            let b = step_spring(&mut self.dissolve, dissolve_goal, DISSOLVE, dt);
            let c = step_spring(&mut self.morph, morph_goal, MORPH, dt);
            // The default chevron bends into the check as the disc dissolves; a custom icon swaps with it at its own pace.
            let e = step_spring(&mut self.swap, dissolve_goal, if ink { DISSOLVE } else { SWAP }, dt);
            let f = step_spring(&mut self.pop_x, 0., springs::HOVER_X, dt);
            let g = step_spring(&mut self.pop_y, 0., springs::HOVER_Y, dt);
            marking = a || b || c || e || f || g;
        }
        // runtime: the engine steps every glass's lights once a frame (`stepLight`, `stepFlash`).
        // A finger held on the thumb lights it, at the point it went down.
        self.light.press = self.input == Input::Drag;
        let lit = self.light.step(dt, still);
        let flashing = self.flash.step(dt, still);
        // The icon's colour and the mark's glow follow `traveling` (CSS transitions).
        let toward = |t: &mut f32, on: bool, time: f32| {
            let before = *t;
            *t = if on { (*t + dt / time).min(1.) } else { (*t - dt / time).max(0.) };
            *t != before
        };
        let inked = toward(&mut self.ink_t, self.traveling, INK_TIME);
        let glowed = toward(&mut self.glow_t, self.traveling, MARK_GLOW.2);
        self.write();
        self.sync_shimmer();
        if let Some(pull) = &self.live.borrow().pull {
            pull.along(self.look.value_now as f64 / 100.);
        }
        // Natively the shimmer, the spinner and the sink are drawn by this loop too.
        let animating = self.shimmering || self.look.spinner > 0. || sweep_playing();
        if run {
            let f = self.live.borrow().run.clone();
            f();
        }
        moving || closing || marking || freed || lit || flashing || inked || glowed || animating || (self.input == Input::Hold && !still)
    }

    fn usable(&self) -> bool {
        let live = self.live.borrow();
        !self.locked && !live.disabled && live.state == GlassSlideState::Idle
    }

    /// The thumb's lens (`view.lens`).
    fn lens(&self, mirror: bool, color: Rgb, fill_color: Rgb, surface: Option<Rgb>, state: GlassSlideState) -> Lens {
        let (w, h, d, pad) = (self.w, self.h, self.d, self.pad);
        let p = self.press.0.clamp(-0.12, 1.15);
        let pc = clamp01(self.press.0);
        let frost = 1. - pc;
        // Room for the thumb's shadow on either side: its far, soft part reaches about 0.6 of the
        // thumb's width past its edge while it is held. A thumb that ended in success is lit past
        // its edge: the canvas keeps that much more room, made as the slide ends.
        let spill = if state != GlassSlideState::Idle { 72. } else { 0. };
        let pad_x = (d * 0.75 + 12.).round() + OVERFLOW + spill;
        let pad_top = (d * 0.3 + 6.).round() + spill;
        let pad_bottom = (d * 1.1 + 8.).round() + spill;
        let cx = pad + self.look.shown + d / 2.;
        let dissolve = clamp01(self.dissolve.0);
        Lens {
            left: -pad_x,
            top: -pad_top,
            width: w + 2. * pad_x,
            height: h + pad_top + pad_bottom,
            unit: d / OPTION_UNITS,
            cx: pad_x + cx,
            cy: pad_top + h / 2.,
            hx: (d / 2.) * (1. + SWELL * p) * self.stretch_x,
            hy: (d / 2.) * (1. + SWELL * p) * self.stretch_y,
            radius: 999.,
            body_x: 0.,
            bevel: lerp(OPTION_UNITS * 0.42, 62. * OPTICS, pc),
            shadow: 0.12 * lerp(0.55, 1., pc),
            shadow_softness: 34. * OPTICS * lerp(0.6, 1., pc),
            shadow_offset: 22. * OPTICS * lerp(0.5, 1., pc),
            strength: 1.,
            color: [0, 1, 2].map(|i| lerp(color[i], fill_color[i], dissolve)),
            edge_clear: 0.,
            refraction: Some(Refraction {
                refract: lerp(6., 37., pc) * OPTICS * lerp(0.06, 1., pc),
                magnify: 0.12 * pc,
                dispersion: 0.12 * pc,
                blur_center: lerp(0.35, 4., frost),
                blur_edge: lerp(2.2, 4., frost),
                frost,
                ..Refraction::default()
            }),
            cursor_light: true,
            pointer_light: Some(true),
            // With `mirror`, what the thumb's rim mirrors while it is held (clear): the page around the track.
            reflection: mirror.then_some(Reflection { height: d }),
            screen_x: self.at.0 + cx,
            screen_y: self.at.1 + h / 2.,
            glow: self.flash.glow_of(1.),
            lit: self.light.lit(),
            // The page's colour (the web: `surfaceColorOf(root.parentElement)`), or read from the backdrop.
            surface: surface.unwrap_or([1., 1., 1.]),
            page: surface.is_none().then(|| page_key(self as *const Slide as usize)),
            ..Lens::default()
        }
    }
}

fn page_key(addr: usize) -> u64 {
    0x5_11de_0000_0000 ^ addr as u64
}

/// The track's colours, light or dark (`text-neutral-600 dark:text-neutral-300` and the rest).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Theme {
    text: Color,
    dim: Color,
    lit: Color,
    bed: Color,
    status: Color,
    failed: Color,
    icon: Color,
}

fn theme(light: bool) -> Theme {
    if light {
        Theme {
            text: hex(ink::NEUTRAL_600),
            dim: hex(ink::NEUTRAL_400),
            lit: Color::BLACK,
            bed: Color::from_argb(15, 0, 0, 0),
            status: hex(ink::NEUTRAL_900),
            failed: hex(ink::RED_600),
            icon: hex(ink::NEUTRAL_900),
        }
    } else {
        Theme {
            text: hex(ink::NEUTRAL_300),
            dim: hex(ink::NEUTRAL_500),
            lit: Color::WHITE,
            bed: Color::from_argb(26, 255, 255, 255),
            status: Color::WHITE,
            failed: hex(ink::RED_400),
            icon: hex(ink::NEUTRAL_900),
        }
    }
}

/// Everything the track's painting needs for one frame.
#[derive(Clone, PartialEq)]
struct TrackFrame {
    look: Look,
    w: f32,
    h: f32,
    d: f32,
    sizes: Sizes,
    theme: Theme,
    text: String,
    failed: bool,
    shimmers: bool,
    shimmering: bool,
    band: f32,
    fill_color: Color,
    fill_text: Color,
    status: String,
    status_in: f32,
}

/// The track's room around its box: the swell and the status reach past it.
const ROOM: f32 = 24.;

fn paragraph(fonts: &FontCollection, families: &[String], size: f32, paint: &sk::Paint, text: &str) -> Paragraph {
    let mut style = TextStyle::new();
    style.set_font_size(size);
    style.set_font_families(families);
    style.set_font_style(sk::FontStyle::new(sk::font_style::Weight::MEDIUM, sk::font_style::Width::NORMAL, sk::font_style::Slant::Upright));
    style.set_foreground_paint(paint);
    let mut ps = ParagraphStyle::new();
    ps.set_max_lines(1);
    let mut b = ParagraphBuilder::new(&ps, fonts.clone());
    b.push_style(&style);
    b.add_text(text);
    let mut p = b.build();
    p.layout(1e5);
    p
}

fn solid(color: Color, alpha: f32) -> sk::Paint {
    let mut paint = sk::Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(sk::Color::from_argb((color.a() as f32 * clamp01(alpha)).round() as u8, color.r(), color.g(), color.b()));
    paint
}

/// Paints the track (bed, status, label and its band, the fill and its copy of the label) in the
/// slide's own coordinates (logical px), its origin `ROOM` px up and left of the slide's corner.
fn paint_track(f: &TrackFrame, canvas: &sk::Canvas, fonts: &FontCollection, families: &[String]) {
    let l = &f.look;
    canvas.save();
    canvas.translate((ROOM, ROOM));
    let (w, h, d) = (f.w, f.h, f.d);
    // The track: the bed (a pill, or its swollen outline) and the status that leaves with its edge.
    {
        canvas.save();
        canvas.translate((l.track_left, -REST_INSET));
        let width = w - l.track_left - l.track_right;
        let bed = match &l.bed_path {
            Some(svg) => sk::Path::from_svg(svg),
            None => Some(sk::Path::rrect(sk::RRect::new_rect_xy(sk::Rect::from_xywh(0., REST_INSET, width, h), h / 2., h / 2.), None)),
        };
        if let Some(bed) = bed {
            canvas.draw_path(&bed, &solid(f.theme.bed, l.bed_opacity));
        }
        canvas.restore();
        if !f.status.is_empty() && l.status_opacity > 0. {
            // `data-glass-in`: it comes up from 4 px below as it shows.
            let t = cubic_bezier(0.2, 0.8, 0.2, 1., clamp01(f.status_in));
            let p = paragraph(fonts, families, f.sizes.text, &solid(f.theme.status, l.status_opacity * t), &f.status);
            let tw = p.max_intrinsic_width();
            p.paint(canvas, (l.track_left - 12. - tw, (h - p.height()) / 2. + 4. * (1. - t)));
        }
    }
    // The label: dim, and over it the same label lit under the band of light.
    {
        let left = f.sizes.label + l.label_shift;
        let right = w + l.label_shift;
        canvas.save();
        canvas.clip_rect(sk::Rect::from_ltrb(left, 0., right, h), None, true);
        let color = if f.failed { f.theme.failed } else if f.shimmers { f.theme.dim } else { f.theme.text };
        let p = paragraph(fonts, families, f.sizes.text, &solid(color, l.fade), &f.text);
        let tw = p.max_intrinsic_width();
        let x = left + ((right - left) - tw) / 2.;
        let y = (h - p.height()) / 2.;
        p.paint(canvas, (x, y));
        if f.shimmering {
            let mid = x + tw / 2. + f.band * tw;
            let half = SHIMMER.spread * f.text.chars().count() as f32;
            let c = f.theme.lit;
            let (r, g, b) = (c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255.);
            let colors = [sk::Color4f::new(r, g, b, 0.), sk::Color4f::new(r, g, b, clamp01(l.fade)), sk::Color4f::new(r, g, b, 0.)];
            let gradient = sk::gradient::Gradient::new(sk::gradient::Colors::new(&colors, None, sk::TileMode::Decal, None), sk::gradient::Interpolation::default());
            let mut paint = sk::Paint::default();
            paint.set_anti_alias(true);
            paint.set_shader(sk::gradient::shaders::linear_gradient(((mid - half, 0.), (mid + half, 0.)), &gradient, None));
            paragraph(fonts, families, f.sizes.text, &paint, &f.text).paint(canvas, (x, y));
        }
        canvas.restore();
    }
    // The fill the thumb pulls behind it, with its own copy of the label.
    if l.fill_show > 0. {
        canvas.save();
        canvas.translate((4. + l.fill_left, -4.));
        let shape = match &l.fill_path {
            Some(svg) => sk::Path::from_svg(svg),
            None => Some(sk::Path::rrect(sk::RRect::new_rect_xy(sk::Rect::from_xywh(0., REST_INSET, l.fill_width, d), d / 2., d / 2.), None)),
        };
        if let Some(shape) = shape {
            canvas.save_layer_alpha_f(None, l.fill_show);
            canvas.clip_rect(sk::Rect::from_xywh(0., 0., l.fill_width, d + 2. * REST_INSET), None, true);
            canvas.clip_path(&shape, None, true);
            canvas.draw_paint(&solid(f.fill_color, 1.));
            // The copy on the fill stays exactly over the label, wherever the fill starts.
            let p = paragraph(fonts, families, f.sizes.text, &solid(f.fill_text, l.fade), &f.text);
            let left = f.sizes.label + l.label_shift - 4. - l.fill_left;
            let right = left + (w - h);
            canvas.clip_rect(sk::Rect::from_ltrb(left, 4., right, 4. + h), None, true);
            let tw = p.max_intrinsic_width();
            p.paint(canvas, (left + ((right - left) - tw) / 2., 4. + (h - p.height()) / 2.));
            canvas.restore();
        }
        canvas.restore();
    }
    canvas.restore();
}

/// What the thumb's mark needs for one frame.
#[derive(Clone, PartialEq)]
struct MarkFrame {
    svg: f32,
    look: Look,
    ink: bool,
    icon: Color,
    check: Color,
    spin: f32,
    glow: f32,
    custom_icon: bool,
}

/// The mark's room around its box, for the glow.
const MARK_ROOM: f32 = 8.;

fn stroke_path(canvas: &sk::Canvas, svg: &str, size: f32, width: f32, color: Color, alpha: f32, glow: f32) {
    let Some(path) = sk::Path::from_svg(svg) else { return };
    let mut paint = solid(color, alpha);
    paint.set_style(sk::PaintStyle::Stroke);
    paint.set_stroke_width(width);
    paint.set_stroke_cap(sk::PaintCap::Round);
    paint.set_stroke_join(sk::PaintJoin::Round);
    canvas.save();
    canvas.scale((size / 24., size / 24.));
    if glow > 0. {
        let mut g = paint.clone();
        g.set_color(sk::Color::from_argb((255. * MARK_GLOW.1 * glow * alpha).round() as u8, 255, 255, 255));
        // (The blur is given in the 24-unit box: `MARK_GLOW.0` px on screen.)
        g.set_mask_filter(sk::MaskFilter::blur(sk::BlurStyle::Normal, MARK_GLOW.0 / 2. * 24. / size, false));
        canvas.draw_path(&path, &g);
    }
    canvas.draw_path(&path, &paint);
    canvas.restore();
}

fn paint_mark(f: &MarkFrame, canvas: &sk::Canvas) {
    let l = &f.look;
    canvas.save();
    canvas.translate((MARK_ROOM, MARK_ROOM));
    // The chevron (or a custom icon, drawn by its element), bending into the check.
    if !f.custom_icon && l.mark > 0. {
        stroke_path(canvas, &l.path, f.svg, 2.25, f.icon, l.mark, f.glow);
    }
    if l.spinner > 0. {
        canvas.save();
        canvas.rotate(f.spin * 360., Some((f.svg / 2., f.svg / 2.).into()));
        stroke_path(canvas, SPINNER, f.svg, 2.5, f.icon, l.spinner, f.glow);
        canvas.restore();
    }
    if l.check > 0. {
        canvas.save();
        let s = l.check_scale;
        canvas.translate((f.svg / 2. * (1. - s), f.svg / 2. * (1. - s)));
        canvas.scale((s, s));
        let check = if f.ink { l.path.clone() } else { mark_path(1.) };
        stroke_path(canvas, &check, f.svg, if f.custom_icon { 2.5 } else { 2.25 }, f.check, l.check, 0.);
        canvas.restore();
    }
    canvas.restore();
}

fn families_of(ctx: &FillContext) -> Vec<String> {
    let f = &ctx.text_style_state.font_families;
    if f.is_empty() { default_fonts().into_iter().map(|f| f.to_string()).collect() } else { f.iter().map(|f| f.to_string()).collect() }
}

impl Component for GlassSlideToConfirm {
    fn render(&self) -> impl IntoElement {
        let s = sizes(self.size);
        let mut state = use_state(GlassSlideState::default);
        let mut failed = use_state(|| false);
        // Swaps animate only after the first slide, never on page load.
        let touched = use_state(|| false);
        let mut area = use_state(Area::default);
        let mut last_status = use_state(String::new);
        let mut status_at = use_state(|| None::<Instant>);
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let scope = use_hook(current_scope_id);

        let text = if failed() { self.error_label.clone().unwrap_or_else(|| self.label.clone()) } else { self.label.clone() };
        // Only the instruction shimmers: not an error, nor the label of a disabled slide.
        // (Nor a slide that is off screen: its shimmer would ask for a frame on every frame.)
        let mut on_screen = use_state(|| false);
        let shimmers = self.shimmer && !failed() && !self.disabled && on_screen();

        // `run`: the action, on the component's own scope (it outlives the frame loop's task).
        let run: Rc<dyn Fn()> = {
            let on_confirm = self.on_confirm.clone();
            let confirm = self.confirm.clone();
            let on_error = self.on_confirm_error.clone();
            Rc::new(move || {
                let (mut touched, mut failed, mut state) = (touched, failed, state);
                touched.set(true);
                failed.set(false);
                state.set(GlassSlideState::Pending);
                let on_confirm = on_confirm.clone();
                let confirm = confirm.clone();
                let on_error = on_error.clone();
                spawn_in_scope(
                    async move {
                        let result = match confirm {
                            Some(f) => f().await,
                            None => {
                                on_confirm.call(());
                                Ok(())
                            }
                        };
                        match result {
                            Ok(()) => state.set(GlassSlideState::Success),
                            Err(error) => {
                                state.set(GlassSlideState::Idle);
                                failed.set(true);
                                if let Some(f) = on_error {
                                    f.call(error);
                                }
                            }
                        }
                    },
                    scope,
                );
            })
        };
        let live_now = Live {
            threshold: self.threshold,
            hint: self.hint,
            disabled: self.disabled,
            state: state(),
            fill: self.fill,
            shimmers,
            ink: self.icon.is_none(),
            pull: self.pull.clone(),
            run,
        };
        let live = use_hook(|| Rc::new(RefCell::new(live_now.clone())));
        *live.borrow_mut() = live_now;

        let sim = use_sim(|| Slide::new(live.clone()), |slide: &mut Slide, dt| slide.tick(dt, false));
        let mut slide = sim.state;

        // The width: the prop's, or the parent's (`w-full`, read from the slide's own size).
        let w = self.width.unwrap_or_else(|| area.read().width());
        if slide.peek().w != w || slide.peek().h != s.h {
            slide.write().measure(w, s);
            slide.write().write();
            sim.wake();
        }

        // The thumb's marks are driven by springs: a new state starts them. The shimmer is looked at again too.
        let looked = use_hook(|| Rc::new(RefCell::new((GlassSlideState::Idle, shimmers))));
        if *looked.borrow() != (state(), shimmers) {
            *looked.borrow_mut() = (state(), shimmers);
            sim.wake();
        }

        // `toIdle`: after a success (`reset_after`), the track opens again.
        let reset = use_hook(|| Rc::new(RefCell::new(None::<TaskHandle>)));
        let resetting = state() == GlassSlideState::Success && self.reset_after > 0;
        if resetting && reset.borrow().is_none() {
            let ms = self.reset_after;
            let sim = sim.clone();
            let reset_slot = reset.clone();
            *reset.borrow_mut() = Some(spawn(async move {
                timer(Duration::from_millis(ms)).await;
                state.set(GlassSlideState::Idle);
                failed.set(false);
                // `controller.unlock`: the track opens first; the thumb waits at the end and then goes home.
                let mut slide = sim.state;
                {
                    let mut s = slide.write();
                    if s.locked {
                        s.arrived = false;
                        s.reopening = true;
                        s.input = Input::None;
                    }
                }
                *reset_slot.borrow_mut() = None;
                sim.wake();
            }));
        } else if !resetting && let Some(task) = reset.borrow_mut().take() {
            task.cancel();
        }

        // The idle nudge: a small push the spring returns, until the thumb has been touched.
        use_hook({
            let sim = sim.clone();
            move || {
                spawn(async move {
                    loop {
                        timer(Duration::from_millis(HINT_EVERY)).await;
                        let mut slide = sim.state;
                        // (Not off screen: nobody sees the nudge, and its frames are the whole page's.)
                        let go = *on_screen.peek() && {
                            let s = slide.peek();
                            !s.nudged && s.live.borrow().hint && s.usable() && s.input == Input::None && s.d > 0.
                        };
                        if go {
                            let d = slide.peek().d;
                            slide.write().x.1 = 8. * d;
                            sim.wake();
                        }
                    }
                })
            }
        });
        // The pull ends with the slide.
        use_drop({
            let pull = self.pull.clone();
            move || {
                if let Some(pull) = pull {
                    pull.stop();
                }
            }
        });

        // The status: the last one stays written while the track opens again, so it leaves with the track's edge.
        let status_text = match state() {
            GlassSlideState::Pending => self.pending_label.clone().unwrap_or_default(),
            GlassSlideState::Success => self.success_label.clone().unwrap_or_default(),
            GlassSlideState::Idle => String::new(),
        };
        if !status_text.is_empty() && *last_status.peek() != status_text {
            last_status.set(status_text.clone());
            status_at.set(touched().then(Instant::now));
        }

        let sl = slide.read();
        let look = sl.look.clone();
        let at = area.read();
        let th = theme(self.light);
        let status_in = status_at().map_or(1., |t| t.elapsed().as_secs_f32() / SWAP_IN);
        let band = if sl.shimmering {
            let phase = (sl.band_from.elapsed().as_secs_f32() / SHIMMER.seconds).fract();
            lerp(-SHIMMER.reach, SHIMMER.reach, phase) / 100.
        } else {
            -SHIMMER.reach / 100.
        };
        let track = TrackFrame {
            look: look.clone(),
            w,
            h: s.h,
            d: s.thumb,
            sizes: s,
            theme: th,
            text: text.clone(),
            failed: failed(),
            shimmers,
            shimmering: sl.shimmering,
            band,
            fill_color: self.fill_color,
            fill_text: self.fill_text,
            status: last_status.read().clone(),
            status_in,
        };
        // The icon: dark at rest; while the glass is clear, the fill's text colour (on a bare track:
        // white on a dark page).
        let traveling_ink = if self.fill { self.fill_text } else if self.light { th.icon } else { Color::WHITE };
        let icon_color = mix_color(th.icon, traveling_ink, cubic_bezier(0.4, 0., 0.2, 1., sl.ink_t));
        let mark = MarkFrame {
            svg: s.svg,
            look: look.clone(),
            ink: self.icon.is_none(),
            icon: icon_color,
            check: self.fill_text,
            spin: (sl.spinner_from.elapsed().as_secs_f32() / SPIN_TURN).fract(),
            glow: if self.mirror { cubic_bezier(0.4, 0., 0.2, 1., sl.glow_t) } else { 0. },
            custom_icon: self.icon.is_some(),
        };
        let lens = sl.lens(self.mirror, [1., 1., 1.], rgb_of(self.fill_color), self.surface.map(rgb_of), state());
        let (d, pad) = (sl.d, sl.pad);
        let shown = look.shown;
        let (cursor_held, usable) = (sl.input == Input::Drag, sl.usable());
        drop(sl);
        if let Some(pull) = &self.pull {
            pull.place(*at, Area::new((at.min_x() + pad + shown, at.min_y() + pad).into(), (d, d).into()));
        }
        drop(at);
        // What was pressed goes in with the page (`sink`), when the sweep keeps this slide.
        let sink = sweep_sink().filter(|k| self.pull.is_some() && (k.keep.min_x() - area.read().min_x()).abs() < 1. && (k.keep.min_y() - area.read().min_y()).abs() < 1.);

        let local = move |e: &Event<PointerEventData>| {
            let g = e.global_location();
            (g.x as f32 - area.peek().min_x(), g.y as f32 - area.peek().min_y())
        };

        let track_painter = RenderCallback::new(move |ctx: &mut FillContext| {
            let families = families_of(ctx);
            if let RenderTarget::Background { canvas, font_collection } = &mut ctx.target {
                paint_track(&track, canvas, font_collection, &families);
            }
        });
        let mark_painter = RenderCallback::new(move |ctx: &mut FillContext| {
            if let RenderTarget::Background { canvas, .. } = &mut ctx.target {
                paint_mark(&mark, canvas);
            }
        });

        let pull_press = self.pull.clone();
        let pull_lift = self.pull.clone();
        let pull_key = self.pull.clone();
        let pull_key_up = self.pull.clone();
        let root = rect()
            .width(Size::px(w.max(0.)))
            .height(Size::px(s.h))
            .on_visible(move |_| on_screen.set_if_modified(true))
            .on_hidden(move |_| on_screen.set_if_modified(false))
            .maybe(self.width.is_none(), |r| r.width(Size::fill()))
            .a11y_id(a11y_id)
            .a11y_focusable(!self.disabled)
            .a11y_role(AccessibilityRole::Slider)
            .a11y_builder({
                let name = self.label.clone();
                let value = if state() == GlassSlideState::Idle { 0. } else { 100. };
                let valuetext = status_text.clone();
                move |b| {
                    b.set_label(name.clone());
                    b.set_numeric_value(value);
                    b.set_min_numeric_value(0.);
                    b.set_max_numeric_value(100.);
                    if !valuetext.is_empty() {
                        b.set_value(valuetext.clone());
                    }
                }
            })
            .cursor(if self.disabled {
                CursorIcon::NotAllowed
            } else if state() != GlassSlideState::Idle {
                CursorIcon::Default
            } else if cursor_held {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            })
            .opacity(if self.disabled { 0.4 } else { 1. })
            .maybe(sink.is_some(), |r| {
                let k = sink.unwrap();
                r.scale(k.scale as f32).transform_origin(TransformOrigin {
                    x: OriginValue::Pixels(k.origin.0 as f32 - area.read().min_x()),
                    y: OriginValue::Pixels(k.origin.1 as f32 - area.read().min_y()),
                })
            })
            .on_sized(move |e: Event<SizedEventData>| {
                area.set_if_modified(e.area);
                slide.write().at = (e.area.min_x(), e.area.min_y());
            })
            .on_pointer_down({
                let sim = sim.clone();
                move |e: Event<PointerEventData>| {
                    if let Some(pull) = &pull_press {
                        pull.press();
                    }
                    if e.button() != Some(MouseButton::Left) && e.button().is_some() {
                        return;
                    }
                    let (x, y) = local(&e);
                    let mut s = slide.write();
                    if s.input == Input::Drag || !s.usable() {
                        return;
                    }
                    let left = s.pad + s.x.0;
                    // Only the thumb starts a slide: a press elsewhere on the track does nothing.
                    if x < left - 10. || x > left + s.d + 10. {
                        return;
                    }
                    a11y_id.request_focus();
                    s.nudged = true;
                    s.input = Input::Drag;
                    s.grab = x - s.x.0;
                    s.drag_goal = s.x.0;
                    let x0 = s.x.0;
                    s.trail = vec![(x0, Instant::now())];
                    // runtime: the press light stays at the point of the glass it began at.
                    let cx = s.pad + s.look.shown + s.d / 2.;
                    s.light.x = x - cx;
                    s.light.y = y - s.h / 2.;
                    drop(s);
                    sim.wake();
                }
            })
            .on_global_pointer_move({
                let sim = sim.clone();
                move |e: Event<PointerEventData>| {
                    let g = e.global_location();
                    // runtime: the engine's `pointermove`, which the cursor light leans to.
                    pointer_moved(g.x as f32, g.y as f32);
                    let (x, _) = local(&e);
                    let mut s = slide.write();
                    if s.input != Input::Drag {
                        return;
                    }
                    s.drag_goal = x - s.grab;
                    let now = Instant::now();
                    let goal = s.drag_goal;
                    s.trail.push((goal, now));
                    while s.trail.len() > 2 && (now - s.trail[0].1).as_secs_f32() * 1000. > FLICK.window {
                        s.trail.remove(0);
                    }
                    // The end confirms by itself, without waiting for the finger to lift.
                    if s.drag_goal >= s.travel {
                        s.commit();
                    }
                    drop(s);
                    sim.wake();
                }
            })
            .on_global_pointer_up({
                let sim = sim.clone();
                move |_: Event<PointerEventData>| {
                    let mut s = slide.write();
                    if s.input != Input::Drag {
                        if let Some(pull) = &pull_lift {
                            pull.lift();
                        }
                        return;
                    }
                    if let Some(pull) = &pull_lift {
                        pull.lift();
                    }
                    let way = s.drag_goal.clamp(0., s.travel) / s.travel;
                    let now = Instant::now();
                    let speed = match s.trail.first() {
                        Some(&(x0, t0)) => {
                            let dt = (now - t0).as_secs_f32() * 1000.;
                            if dt > 0. && dt <= FLICK.window * 2. { (s.drag_goal - x0) / dt } else { 0. }
                        }
                        None => 0.,
                    };
                    s.trail.clear();
                    let threshold = s.live.borrow().threshold;
                    if way >= threshold || (way >= FLICK.from && speed >= FLICK.speed) {
                        s.commit();
                    } else {
                        s.input = Input::None;
                    }
                    drop(s);
                    sim.wake();
                }
            })
            .on_key_down({
                let sim = sim.clone();
                move |e: Event<KeyboardEventData>| {
                    let mut s = slide.write();
                    if !s.usable() {
                        return;
                    }
                    let step = match &e.key {
                        Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => 0.1,
                        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => -0.1,
                        Key::Named(NamedKey::PageUp) => 0.25,
                        Key::Named(NamedKey::PageDown) => -0.25,
                        _ => 0.,
                    };
                    let holds = matches!(&e.key, Key::Named(NamedKey::Enter)) || matches!(&e.key, Key::Character(c) if c == " ");
                    let home = matches!(&e.key, Key::Named(NamedKey::Home));
                    let end = matches!(&e.key, Key::Named(NamedKey::End));
                    if step == 0. && !holds && !home && !end {
                        return;
                    }
                    e.prevent_default();
                    if let Some(pull) = &pull_key {
                        pull.press();
                    }
                    // (A held key repeats: the glide already runs.)
                    if s.input == Input::Drag || (holds && s.input == Input::Hold) {
                        return;
                    }
                    s.nudged = true;
                    if holds {
                        s.input = Input::Hold;
                        s.hold = clamp01(s.x.0 / s.travel);
                    } else {
                        s.key_value = if home {
                            0.
                        } else if end {
                            1.
                        } else {
                            clamp01((if s.input == Input::Keys { s.key_value } else { 0. }) + step)
                        };
                        s.input = Input::Keys;
                        if s.key_value >= 0.999 {
                            s.commit();
                        } else if s.key_value <= 0.001 {
                            s.input = Input::None;
                        }
                    }
                    drop(s);
                    sim.wake();
                }
            })
            .on_key_up({
                let sim = sim.clone();
                move |e: Event<KeyboardEventData>| {
                    if let Some(pull) = &pull_key_up {
                        pull.lift();
                    }
                    let holds = matches!(&e.key, Key::Named(NamedKey::Enter)) || matches!(&e.key, Key::Character(c) if c == " ");
                    let mut s = slide.write();
                    if s.input == Input::Hold && holds {
                        // `letGo`
                        s.input = Input::None;
                        drop(s);
                        sim.wake();
                    }
                }
            })
            // The track: its bed, the label, the fill and the status, painted before the glass reads them.
            .child(
                rect()
                    .position(Position::new_absolute().left(-ROOM).top(-ROOM))
                    .width(Size::px(w.max(0.) + 2. * ROOM))
                    .height(Size::px(s.h + 2. * ROOM))
                    .interactive(Interactive::No)
                    .font_size(s.text)
                    .background(track_painter),
            )
            // The thumb: glass drawn by the engine, its mark on top.
            .child(
                Lens::wrap(
                    lens,
                    rect()
                        .layer(1)
                        .position(Position::new_absolute().left(0.).top(0.))
                        .width(Size::px(w.max(0.)))
                        .height(Size::px(s.h))
                        .interactive(Interactive::No)
                        .child(
                            rect()
                                .position(Position::new_absolute().left(pad + shown + (d - s.svg) / 2. - MARK_ROOM).top(pad + (d - s.svg) / 2. - MARK_ROOM))
                                .width(Size::px(s.svg + 2. * MARK_ROOM))
                                .height(Size::px(s.svg + 2. * MARK_ROOM))
                                .background(mark_painter),
                        )
                        .maybe_child(self.icon.clone().map(|icon| {
                            let icon = icon(icon_color);
                            rect()
                                .position(Position::new_absolute().left(pad + shown).top(pad))
                                .width(Size::px(d))
                                .height(Size::px(d))
                                .center()
                                .color(icon_color)
                                .opacity(look.mark)
                                .scale(look.glyph_scale)
                                .child(icon)
                        })),
                ),
            )
            .maybe_child((focus() == Focus::Keyboard).then(|| {
                // `focus-visible:ring-2 ring-[#3291FF] ring-offset-2`
                rect()
                    .position(Position::new_absolute().left(-4.).top(-4.))
                    .width(Size::px(w + 8.))
                    .height(Size::px(s.h + 8.))
                    .corner_radius(999.)
                    .interactive(Interactive::No)
                    .border(Border::new().width(2.).fill(hex(ink::BLUE)).alignment(BorderAlignment::Inner))
            }));
        let _ = usable;
        root
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slide() -> Slide {
        let live = Rc::new(RefCell::new(Live {
            threshold: 0.9,
            hint: true,
            disabled: false,
            state: GlassSlideState::Idle,
            fill: true,
            shimmers: true,
            ink: true,
            pull: None,
            run: Rc::new(|| {}),
        }));
        let mut s = Slide::new(live);
        s.measure(250., sizes(GlassSlideSize::Md));
        s
    }

    #[test]
    fn mark_paths_are_the_ts_ones() {
        assert_eq!(mark_path(0.), "M9.5 5.5L16 12L9.5 18.5");
        assert_eq!(mark_path(1.), "M4.5 12.75L10.5 18.75L19.5 5.25");
        // lerp, then toFixed(2) and back to a number.
        assert_eq!(mark_path(0.5), "M7 9.13L13.25 15.38L14.5 11.88");
    }

    #[test]
    fn geometry_and_rest() {
        let mut s = slide();
        assert_eq!((s.h, s.d, s.pad, s.travel), (48., 40., 4., 202.));
        s.write();
        // At rest: no fill shows, the track is whole, the label at full strength and unshifted.
        assert_eq!(s.look.fill_show, 0.);
        assert_eq!(s.look.fade, 1.);
        assert_eq!(s.look.track_left, 0.);
        assert!(s.look.fill_path.is_none() && s.look.bed_path.is_none());
    }

    #[test]
    fn a_drag_to_the_end_confirms_and_draws_the_track_in() {
        let mut s = slide();
        let ran = Rc::new(std::cell::Cell::new(false));
        let r = ran.clone();
        s.live.borrow_mut().run = Rc::new(move || r.set(true));
        s.input = Input::Drag;
        s.drag_goal = 150.;
        for _ in 0..30 {
            s.tick(1. / 60., false);
        }
        // Held: the glass is clear, the membrane out, the fill trailing on its bridge.
        assert!(s.press.0 > 0.9 && s.traveling);
        assert!(s.swell.0 > 0.5 && s.look.bed_path.is_some());
        assert!(s.look.fill_show > 0.99 && s.look.fill_path.is_some());
        // fade = (1 − 0.7 p), shift = 12 p
        let p = s.x.0 / s.travel;
        assert!((s.look.fade - round3(1. - 0.7 * p)).abs() < 2e-3);
        s.drag_goal = 400.;
        s.commit();
        for _ in 0..120 {
            s.tick(1. / 60., false);
        }
        assert!(ran.get() && s.arrived);
        assert!(s.collapse.0 > 0.99);
        assert!(s.look.fade < 0.01 && s.look.status_opacity > 0.99);
    }

    #[test]
    fn an_early_release_springs_back() {
        let mut s = slide();
        s.input = Input::Drag;
        s.drag_goal = 100.;
        for _ in 0..20 {
            s.tick(1. / 60., false);
        }
        s.input = Input::None;
        let mut frames = 0;
        while s.tick(1. / 60., false) && frames < 600 {
            frames += 1;
            // (the shimmer keeps the loop alive: stop once the springs rest)
            if s.x.0.abs() < 1e-3 && s.press.0.abs() < 1e-3 && s.tail.0.abs() < 1e-3 && s.swell.0.abs() < 1e-3 {
                break;
            }
        }
        assert!(s.x.0.abs() < 1e-3 && !s.locked);
    }

    #[test]
    fn the_lens_is_the_ts_one_at_rest() {
        let mut s = slide();
        s.write();
        let m = s.lens(false, [1., 1., 1.], [0.2, 0.57, 1.], None, GlassSlideState::Idle);
        // padX = round(40 × 0.75 + 12) + 16 = 58; padTop = round(12 + 6) = 18; padBottom = round(44 + 8) = 52
        assert_eq!((m.left, m.top, m.width, m.height), (-58., -18., 250. + 116., 48. + 18. + 52.));
        assert_eq!(m.unit, 0.5);
        assert_eq!((m.cx, m.cy, m.hx, m.hy), (58. + 4. + 20., 18. + 24., 20., 20.));
        assert!((m.bevel - 80. * 0.42).abs() < 1e-5);
        let r = m.refraction.unwrap();
        assert_eq!((r.frost, r.magnify, r.blur_center, r.blur_edge), (1., 0., 4., 4.));
        assert!((r.refract - 6. * OPTICS * 0.06).abs() < 1e-6);
    }
}
