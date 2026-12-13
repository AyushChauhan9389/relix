//! Type: glass-input.tsx, line by line. `GlassInput`, its Field's shake (`GlassField`) and
//! `GlassInputError`.
//!
//!   empty     [ Email                      ]        one body
//!   typed     [ hollis@exam|        ]  ( × )        the clear button pinches off the field's end
//!   cleared   [ Email                      ]        it melts back in as the text goes
//!
//! The glass is GlassLayer's ([`use_glass_layer`]) with Search's field optics (`OPTICS`): a surface
//! (`swell(false)`) whose droplet is the clear button, apart while there is text.
//!
//! Not literal (UI SDK and the browser are the web's; natively they are written here):
//! - The native field is Freya's `Input`, flat and see-through. The placeholder's normal weight
//!   comes from the host's weight while the field is empty (Freya gives text and placeholder one).
//! - A form's check is [`validity`] (`required`, `type="email"` as the browser checks them). A
//!   submit is a counter you raise (`submitted`): a raise whose value fails its check is the web's
//!   `invalid` event. Inside a Field the Field shakes, natively [`GlassField`] (the web finds the
//!   Field by `closest`); alone, the field itself.
//! - The cross and the error pill come in and go without their CSS blur (Freya cannot blur text).
//! - Text colour: the web's follows the glass's tone (`data-glass-tone`); here it is `color`
//!   (white by default: this crate's pages are dark).

use std::time::Instant;

use freya::prelude::*;

use super::shared::key_of;
use crate::{
    controls::GlassTheme,
    engine::{
        GlassDroplet,
        GlassLayer,
        GlassOptics,
        StrokeIcon,
        cubic_bezier,
        ease_kit,
        lerp,
        use_glass_layer,
        use_sim,
    },
};

/// glass-input.tsx `GlassInputSize`: 32, 40 or 48 px tall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassInputSize {
    Sm,
    #[default]
    Md,
    Lg,
}

/// `sizes`: height, padding at each end, text size (desktop), icon size (px).
fn size_of(size: GlassInputSize) -> (f32, f32, f32, f32) {
    match size {
        GlassInputSize::Sm => (32., 12., 13., 14.),
        GlassInputSize::Md => (40., 16., 14., 16.),
        GlassInputSize::Lg => (48., 18., 16., 18.),
    }
}

/// Apart, the body ends this far from the host's end (× its height): the droplet, as tall as the
/// field, and the engine's gap (DROPLET_GAP, 0.25). The text's room closes by it.
const APART: f32 = 1.25;

/// Search's field glass (OPTICS in glass-search.tsx).
pub fn input_optics() -> GlassOptics {
    GlassOptics {
        outline_color: Some([0., 0., 0.]),
        outline_alpha: Some(0.13),
        outline_width: Some(0.85),
        inner: Some(0.25),
        reflection: Some(0.25),
        caustic: Some(0.25),
        rim: Some(0.75),
        mirror: Some(0.25),
        saturation: Some(2.),
        shadow: Some(1.74),
        shadow_softness: Some(4.17),
        shadow_offset: Some(1.82),
        shadow_flush: Some(true),
        ..GlassOptics::default()
    }
}

/// `INPUT_SHAKE`: these steps of `translateX` (px) in this long (ms), each step on motion's easeIn,
/// `cubic-bezier(.42,0,1,1)`. Lué Studio's numbers.
pub const INPUT_SHAKE_X: [f32; 6] = [0., -2., 2., -2., 2., 0.];
pub const INPUT_SHAKE_MS: f32 = 200.;

/// The shake's `translateX` `ms` after it began (0 before and after).
pub fn shake_x(ms: f32) -> f32 {
    if !(0. ..INPUT_SHAKE_MS).contains(&ms) {
        return 0.;
    }
    let steps = (INPUT_SHAKE_X.len() - 1) as f32;
    let at = ms / INPUT_SHAKE_MS * steps;
    let i = at.floor() as usize;
    let t = cubic_bezier(0.42, 0., 1., 1., at - i as f32);
    lerp(INPUT_SHAKE_X[i], INPUT_SHAKE_X[i + 1], t)
}

/// `INPUT_ERROR`: the pill comes in from `FROM` (y px, scale; blur 4 px, not drawn) on motion's
/// spring (bounce 0.2, visualDuration 0.2), stays `HIDE_AFTER` ms, and goes to `LEAVE` (y px,
/// scale; blur 12 px, not drawn) in `LEAVE_MS` on easeOut, `cubic-bezier(0,0,.58,1)`.
pub const INPUT_ERROR_FROM: (f32, f32) = (20., 0.9);
pub const INPUT_ERROR_SPRING: (f32, f32) = (0.2, 0.2);
pub const INPUT_ERROR_HIDE_AFTER: f32 = 2000.;
pub const INPUT_ERROR_LEAVE: (f32, f32) = (-20., 1.4);
pub const INPUT_ERROR_LEAVE_MS: f32 = 300.;

/// `springCurve`: motion's spring for `bounce` and `visualDuration`, as Web Animations take it:
/// the time it takes to settle (ms) and a `linear()` curve of 49 points (to four decimals).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringCurve {
    pub ms: f32,
    pub points: [f32; 49],
}

pub fn spring_curve(bounce: f64, visual_duration: f64) -> SpringCurve {
    let omega = (2. * std::f64::consts::PI) / (visual_duration * 1.2);
    let zeta = (1. - bounce).clamp(0.05, 1.);
    let damped = omega * (1. - zeta * zeta).max(1e-6).sqrt();
    let left = |t: f64| (-zeta * omega * t).exp() * ((damped * t).cos() + ((zeta * omega) / damped) * (damped * t).sin());
    // Settled once what is left of the way is under a thousandth, for good.
    let seconds = (1000. * 1f64.hypot((zeta * omega) / damped)).ln() / (zeta * omega);
    let mut points = [0f32; 49];
    for (i, p) in points.iter_mut().enumerate() {
        let v = if i == 48 { 1. } else { 1. - left((seconds * i as f64) / 48.) };
        *p = ((v * 10000.).round() / 10000.) as f32;
    }
    SpringCurve { ms: (seconds * 1000.).round() as f32, points }
}

impl SpringCurve {
    /// The `linear()` easing at progress `p` (0–1): the points, evenly spread, joined by lines.
    pub fn at(&self, p: f32) -> f32 {
        let x = p.clamp(0., 1.) * 48.;
        let i = (x.floor() as usize).min(47);
        lerp(self.points[i], self.points[i + 1], x - i as f32)
    }
}

/// What a field's value fails, as the browser's `validity` says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    ValueMissing,
    TypeMismatch,
}

/// The input's `type`, as far as its check goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Text,
    Email,
}

/// The browser's check of a value: `required` and an empty value is `valueMissing`; a value that
/// is not an email address in an `type="email"` field is `typeMismatch`.
pub fn validity(value: &str, required: bool, kind: InputKind) -> Option<Validity> {
    if value.is_empty() {
        return required.then_some(Validity::ValueMissing);
    }
    (kind == InputKind::Email && !is_email(value)).then_some(Validity::TypeMismatch)
}

/// HTML's "valid e-mail address": `local@label(.label)*`, the local part from
/// `[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]`, each label 1–63 of `[A-Za-z0-9-]` not starting or ending in `-`.
pub fn is_email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else { return false };
    let local_ok = !local.is_empty() && local.chars().all(|c| c.is_ascii_alphanumeric() || ".!#$%&'*+/=?^_`{|}~-".contains(c));
    let label_ok = |l: &str| {
        !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    local_ok && domain.split('.').all(label_ok)
}

/// A CSS transition: from where it is to `to`, after `delay` s, over `time` s, on the kit's ease.
/// On the clock, as the browser runs it (not on frames).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Transition {
    from: f32,
    to: f32,
    delay: f32,
    time: f32,
    start: Instant,
}

impl Transition {
    fn at(v: f32) -> Self {
        Self { from: v, to: v, delay: 0., time: 0., start: Instant::now() }
    }
    fn value(&self, now: Instant) -> f32 {
        if self.time <= 0. {
            return self.to;
        }
        let t = (now.saturating_duration_since(self.start).as_secs_f32() - self.delay) / self.time;
        lerp(self.from, self.to, ease_kit(t.clamp(0., 1.)))
    }
    fn go(&mut self, to: f32, delay: f32, time: f32, now: Instant) {
        if to != self.to {
            *self = Self { from: self.value(now), to, delay, time, start: now };
        }
    }
    fn running(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start).as_secs_f32() < self.delay + self.time
    }
}

/// The field's own CSS: the text's room (the spacer), and the cross coming in and going
/// (opacity, scale). Stepped once a frame while any of it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct InputCss {
    room: Transition,
    cross_opacity: Transition,
    cross_scale: Transition,
}

fn step_css(c: &mut InputCss, _dt: f32) -> bool {
    let now = Instant::now();
    c.room.running(now) || c.cross_opacity.running(now) || c.cross_scale.running(now)
}

/// The shake of a value that fails its check (`INPUT_SHAKE`): on a submit it fails (`submitted`
/// raised while `fails`) and when it is marked invalid (`invalid` turning true). A second one
/// within 60 ms of the first is let go (the two come together on a first submit). Returns the
/// `translateX` now.
fn use_shake(submitted: u64, fails: bool, invalid: bool) -> f32 {
    let ms = |at: Instant| Instant::now().saturating_duration_since(at).as_secs_f32() * 1000.;
    let sim = use_sim(|| (None::<Instant>, submitted, invalid), move |s: &mut (Option<Instant>, u64, bool), _dt| {
        if s.0.is_some_and(|at| ms(at) >= INPUT_SHAKE_MS) {
            s.0 = None;
        }
        s.0.is_some()
    });
    let mut state = sim.state;
    let (was_submitted, was_invalid) = {
        let s = state.peek();
        (s.1, s.2)
    };
    if was_submitted != submitted || was_invalid != invalid {
        let play = (was_submitted != submitted && fails) || (invalid && !was_invalid);
        let mut s = state.write();
        s.1 = submitted;
        s.2 = invalid;
        if play && !s.0.is_some_and(|at| ms(at) < 60.) {
            s.0 = Some(Instant::now());
        }
        drop(s);
        sim.wake();
    }
    let at = state.read().0;
    at.map_or(0., |at| shake_x(ms(at)))
}

/// glass-input.tsx `GlassInput`.
#[derive(Clone, PartialEq)]
pub struct GlassInput {
    value: State<String>,
    placeholder: String,
    size: GlassInputSize,
    start: Option<Element>,
    end: Option<Element>,
    clearable: bool,
    shake: bool,
    tint: f32,
    blur: f32,
    optics: Option<GlassOptics>,
    width: Size,
    color: Color,
    disabled: bool,
    required: bool,
    kind: InputKind,
    submitted: u64,
    on_submit: Option<EventHandler<String>>,
    key: DiffKey,
}

impl GlassInput {
    pub fn new(value: State<String>) -> Self {
        Self {
            value,
            placeholder: String::new(),
            size: GlassInputSize::Md,
            start: None,
            end: None,
            clearable: true,
            shake: true,
            tint: 0.74,
            blur: 3.5,
            optics: None,
            // `w-72`: 18rem.
            width: Size::px(288.),
            color: Color::WHITE,
            disabled: false,
            required: false,
            kind: InputKind::Text,
            submitted: 0,
            on_submit: None,
            key: DiffKey::None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }
    /// A width in px (`w-*`), in place of 18rem.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Size::px(width);
        self
    }
    /// `w-full`.
    pub fn full_width(mut self) -> Self {
        self.width = Size::fill();
        self
    }
    pub fn size(mut self, size: GlassInputSize) -> Self {
        self.size = size;
        self
    }
    /// Inside the glass, before the text: an icon, or text such as `https://`.
    pub fn start(mut self, start: impl Into<Element>) -> Self {
        self.start = Some(start.into());
        self
    }
    /// Inside the glass, after the text (before the droplet).
    pub fn end(mut self, end: impl Into<Element>) -> Self {
        self.end = Some(end.into());
        self
    }
    /// A clear button that pinches off the field's end as a droplet while there is text. Default true.
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }
    /// Shake when the value fails its check on a submit (alone; inside a [`GlassField`] the Field shakes).
    pub fn shake(mut self, shake: bool) -> Self {
        self.shake = shake;
        self
    }
    /// Clear glass: how much tint covers the backdrop (default 0.74).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }
    /// Clear glass: how much the backdrop is frosted, px (default 3.5).
    pub fn blur(mut self, blur: f32) -> Self {
        self.blur = blur;
        self
    }
    /// Fine-tuning of the glass, over `OPTICS`.
    pub fn optics(mut self, optics: GlassOptics) -> Self {
        self.optics = Some(optics);
        self
    }
    /// The text's colour (the web's follows the glass's tone). Default white.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
    /// `type`: what the value is checked as.
    pub fn kind(mut self, kind: InputKind) -> Self {
        self.kind = kind;
        self
    }
    /// Raise it on every submit of the form the field is in: one whose value fails its check shakes it.
    pub fn submitted(mut self, submitted: u64) -> Self {
        self.submitted = submitted;
        self
    }
    /// Enter in the field (a form's implicit submit).
    pub fn on_submit(mut self, on_submit: impl Into<EventHandler<String>>) -> Self {
        self.on_submit = Some(on_submit.into());
        self
    }
}

impl KeyExt for GlassInput {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// `Cross`: the clear button's mark.
const CROSS: &[&str] = &["M7 7l10 10M17 7 7 17"];

impl Component for GlassInput {
    fn render(&self) -> impl IntoElement {
        let (h, pad, text, icon) = size_of(self.size);
        let mut value = self.value;
        let filled = !value.read().is_empty();
        let out = self.clearable && filled && !self.disabled;
        let optics = GlassOptics { ..self.optics.unwrap_or_else(input_optics) };
        let layer = use_glass_layer(
            GlassLayer::new()
                .tint(self.tint)
                .blur(self.blur)
                .swell(false)
                .droplet(match (self.clearable, out) {
                    (false, _) => GlassDroplet::None,
                    (true, true) => GlassDroplet::Apart,
                    (true, false) => GlassDroplet::Merged,
                })
                .optics(optics)
                .inert(self.disabled),
        );

        // The spacer (`transition-[width] duration-300`) and the cross (`out`: 300 ms after a
        // 150 ms delay, to opacity 0.7 and scale 1; back: 150 ms, to 0 and 0.4).
        let room_to = if out { h * APART - pad / 2. } else { 0. };
        let css = use_sim(
            move || InputCss {
                room: Transition::at(room_to),
                cross_opacity: Transition::at(if out { 0.7 } else { 0. }),
                cross_scale: Transition::at(if out { 1. } else { 0.4 }),
            },
            step_css,
        );
        let mut c = css.state;
        let now = Instant::now();
        if c.peek().room.to != room_to {
            let mut w = c.write();
            w.room.go(room_to, 0., 0.3, now);
            if out {
                w.cross_opacity.go(0.7, 0.15, 0.3, now);
                w.cross_scale.go(1., 0.15, 0.3, now);
            } else {
                w.cross_opacity.go(0., 0., 0.15, now);
                w.cross_scale.go(0.4, 0., 0.15, now);
            }
            drop(w);
            css.wake();
        }
        let fails = validity(&value.read(), self.required, self.kind).is_some();
        let shake = if self.shake { use_shake(self.submitted, fails, false) } else { 0. };
        let cs = *c.read();

        let on_submit = self.on_submit.clone();
        let transparent = Color::TRANSPARENT;
        let field = Input::new(value)
            .placeholder(self.placeholder.clone())
            .width(Size::flex(1.))
            .height(Size::fill())
            .flat()
            .enabled(!self.disabled)
            .theme_layout(InputLayoutThemePartial::new().padding(Gaps::new_all(0.)).corner_radius(0.))
            .theme_colors(
                InputColorsThemePartial::new()
                    .background(transparent)
                    .focus_background(transparent)
                    .border_fill(transparent)
                    .focus_border_fill(transparent)
                    .color(self.color)
                    // `placeholder:text-current/50`.
                    .placeholder_color(self.color.with_a(128)),
            )
            .on_submit(move |v: String| {
                if let Some(f) = &on_submit {
                    f.call(v);
                }
            });

        // Clear glass keeps its CSS look's 1 px border (transparent once the glass draws): inside
        // the height, outside the padding.
        let border = 1.;
        let side = |e: &Element| rect().opacity(0.6).color(self.color).child(e.clone());
        let mut host = rect()
            .width(self.width.clone())
            .height(Size::px(h))
            .padding((0., pad + border))
            .corner_radius(999.)
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(8.)
            .font_size(text)
            // `font-medium`, `placeholder:font-normal`.
            .font_weight(if filled { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .color(self.color)
            .cursor(if self.disabled { CursorIcon::NotAllowed } else { CursorIcon::Text })
            .opacity(if self.disabled { 0.4 } else { 1. })
            .offset_x(shake)
            .maybe_child(self.start.as_ref().map(side))
            .child(field)
            .maybe_child(self.end.as_ref().map(side));
        if self.clearable {
            host = host
                // The text's room closes as the body pulls back from the droplet (`-ml-2`: the gap before it is its own).
                .child(rect().width(Size::px(cs.room.value(now))).margin((0., 0., 0., -8.)))
                .child(
                    rect()
                        // `-right-px`, `top-1/2 -translate-y-1/2`: the droplet's place at the host's outer end.
                        .position(Position::new_absolute().right(-(pad + border) - 1.).top(0.))
                        .width(Size::px(h))
                        .height(Size::px(h))
                        .center()
                        .corner_radius(999.)
                        .cursor(if out { CursorIcon::Pointer } else { CursorIcon::Text })
                        .a11y_role(AccessibilityRole::Button)
                        .a11y_focusable(out)
                        .a11y_alt("Clear")
                        .maybe(out, |r| {
                            r.on_press(move |e: Event<PressEventData>| {
                                e.stop_propagation();
                                value.set(String::new());
                            })
                        })
                        .child(
                            rect()
                                .opacity(cs.cross_opacity.value(now))
                                .scale(cs.cross_scale.value(now))
                                .child(StrokeIcon::new(CROSS, icon, 2.25).color(self.color)),
                        ),
                );
        }
        layer.wrap(host)
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

/// UI SDK's Field, for what glass-input.tsx does to it: a failed check shakes the whole Field (its
/// label and its message with the field). Give it the same `submitted` you raise on a submit and
/// whether the value fails, or `invalid` (a Field's `invalid`).
#[derive(Clone, PartialEq)]
pub struct GlassField {
    children: Vec<Element>,
    submitted: u64,
    fails: bool,
    invalid: bool,
    width: Size,
    key: DiffKey,
}

impl GlassField {
    pub fn new(submitted: u64, fails: bool) -> Self {
        Self { children: Vec::new(), submitted, fails, invalid: false, width: Size::auto(), key: DiffKey::None }
    }
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn width(mut self, width: Size) -> Self {
        self.width = width;
        self
    }
}

impl ChildrenExt for GlassField {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl KeyExt for GlassField {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassField {
    fn render(&self) -> impl IntoElement {
        let x = use_shake(self.submitted, self.fails, self.invalid);
        rect().width(self.width.clone()).offset_x(x).children(self.children.clone())
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

/// One pill: what it says, when it came, and when it began to go (with where it was then:
/// opacity, y, scale).
#[derive(Clone, Debug, PartialEq)]
struct Pill {
    key: u64,
    text: String,
    born: Instant,
    leaving: Option<(Instant, (f32, f32, f32))>,
}

impl Pill {
    /// Opacity, y (px) and scale `now`; None once it has gone.
    fn look(&self, now: Instant, curve: &SpringCurve) -> Option<(f32, f32, f32)> {
        if let Some((at, from)) = self.leaving {
            let t = (now - at).as_secs_f32() * 1000. / INPUT_ERROR_LEAVE_MS;
            if t >= 1. {
                return None;
            }
            let e = cubic_bezier(0., 0., 0.58, 1., t);
            return Some((lerp(from.0, 0., e), lerp(from.1, INPUT_ERROR_LEAVE.0, e), lerp(from.2, INPUT_ERROR_LEAVE.1, e)));
        }
        let e = curve.at((now - self.born).as_secs_f32() * 1000. / curve.ms);
        Some((lerp(0., 1., e), lerp(INPUT_ERROR_FROM.0, 0., e), lerp(INPUT_ERROR_FROM.1, 1., e)))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Pills {
    list: Vec<Pill>,
    count: u64,
    born: Option<Instant>,
    submitted: u64,
    carrier: bool,
}

/// glass-input.tsx `GlassInputError`: the message of a field that failed its check, as a pill that
/// rises in under it, goes up and out `hide_after` ms later, and comes in anew on every failed
/// submit. It takes no room (it floats over what is below): put it right under the field.
///
/// `validity` is the field's check now; `submitted` the same counter the field takes. `matches`:
/// the failure it is the message for (None: any). Before the first submit nothing shows; after it,
/// the message shows while the value fails this way (UI SDK's FieldError), and its pill comes in
/// as it begins to.
#[derive(Clone, PartialEq)]
pub struct GlassInputError {
    text: String,
    matches: Option<Validity>,
    validity: Option<Validity>,
    submitted: u64,
    hide_after: f32,
    on_shown_change: Option<EventHandler<bool>>,
    theme: GlassTheme,
    key: DiffKey,
}

impl GlassInputError {
    pub fn new(text: impl Into<String>, validity: Option<Validity>, submitted: u64) -> Self {
        Self {
            text: text.into(),
            matches: None,
            validity,
            submitted,
            hide_after: INPUT_ERROR_HIDE_AFTER,
            on_shown_change: None,
            theme: GlassTheme::default(),
            key: DiffKey::None,
        }
    }
    pub fn matches(mut self, v: Validity) -> Self {
        self.matches = Some(v);
        self
    }
    /// ms; 0 keeps it while the value is wrong.
    pub fn hide_after(mut self, ms: f32) -> Self {
        self.hide_after = ms;
        self
    }
    /// Told `true` as a pill comes in and `false` as the last one starts to go.
    pub fn on_shown_change(mut self, f: impl Into<EventHandler<bool>>) -> Self {
        self.on_shown_change = Some(f.into());
        self
    }
    pub fn theme(mut self, theme: GlassTheme) -> Self {
        self.theme = theme;
        self
    }
}

impl KeyExt for GlassInputError {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassInputError {
    fn render(&self) -> impl IntoElement {
        let curve = use_hook(|| spring_curve(INPUT_ERROR_SPRING.0 as f64, INPUT_ERROR_SPRING.1 as f64));
        let hide_after = self.hide_after;
        let sim = use_sim(
            || Pills { list: Vec::new(), count: 0, born: None, submitted: 0, carrier: false },
            move |p: &mut Pills, _dt| {
                let now = Instant::now();
                // The newest pill goes `hide_after` ms after it came.
                if hide_after > 0.
                    && let Some(newest) = p.list.iter_mut().rev().find(|q| q.leaving.is_none())
                    && (now - newest.born).as_secs_f32() * 1000. >= hide_after
                {
                    let look = newest.look(now, &curve).unwrap_or((1., 0., 1.));
                    newest.leaving = Some((now, look));
                }
                p.list.retain(|q| q.look(now, &curve).is_some());
                !p.list.is_empty()
            },
        );
        let mut state = sim.state;
        let mine = |v: Option<Validity>| match self.matches {
            None => v.is_some(),
            Some(m) => v == Some(m),
        };
        let now = Instant::now();
        // Every pill showing goes, and, with `next`, a new one comes in its place.
        let replace = |p: &mut Pills, next: Option<&str>| {
            for q in p.list.iter_mut() {
                if q.leaving.is_none() {
                    let look = q.look(now, &curve).unwrap_or((1., 0., 1.));
                    q.leaving = Some((now, look));
                }
            }
            if let Some(text) = next {
                p.born = Some(now);
                p.count += 1;
                p.list.push(Pill { key: p.count, text: text.to_string(), born: now, leaving: None });
            }
        };
        let since_born = |p: &Pills| p.born.map_or(f32::INFINITY, |b| (now - b).as_secs_f32() * 1000.);
        {
            let p = state.peek();
            let submit = p.submitted != self.submitted;
            // The Field's own error (the carrier): after a first submit, shown while the value fails this way.
            let carrier = (self.submitted > 0 || p.carrier) && mine(self.validity);
            let carrier_changed = carrier != p.carrier;
            drop(p);
            if submit || carrier_changed {
                let mut p = state.write();
                // A failed submit brings the pill in at once, when this message is the one for what is wrong.
                if submit {
                    p.submitted = self.submitted;
                    if mine(self.validity) && since_born(&p) > 100. {
                        replace(&mut p, Some(&self.text));
                    }
                }
                // The error showing brings the pill in too, unless a submit just did; it going takes it away.
                if carrier_changed {
                    p.carrier = carrier;
                    if !carrier {
                        replace(&mut p, None);
                    } else if since_born(&p) > 150. {
                        replace(&mut p, Some(&self.text));
                    }
                }
                drop(p);
                sim.wake();
            }
        }

        // Whether a pill is showing (one that is not on its way out), told as it changes.
        let p = state.read().clone();
        let shown = p.list.iter().any(|q| q.leaving.is_none());
        let told = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
        if told.get() != shown {
            told.set(shown);
            if let Some(f) = &self.on_shown_change {
                f.call(shown);
            }
        }

        let (bg, ink) = match self.theme {
            GlassTheme::Dark => (Color::from_argb(0x29, 0xff, 0x5c, 0x6c), Color::from_rgb(0xff, 0xa3, 0xac)),
            GlassTheme::Light => (Color::from_argb(0x1f, 0xce, 0x2c, 0x3c), Color::from_rgb(0xa1, 0x2d, 0x39)),
        };
        // `relative h-0`; the pills in one cell, `absolute inset-x-0 top-1`, centred.
        rect().width(Size::fill()).height(Size::px(0.)).children(
            p.list
                .iter()
                .filter_map(|q| q.look(now, &curve).map(|l| (q, l)))
                .map(|(q, (opacity, y, scale))| {
                    rect()
                        .key(q.key)
                        .position(Position::new_absolute().left(0.).top(4.))
                        .width(Size::fill())
                        .main_align(Alignment::center())
                        .cross_align(Alignment::center())
                        .layer(10)
                        .child(
                            rect()
                                .opacity(opacity.clamp(0., 1.))
                                .offset_y(y)
                                .scale(scale)
                                .corner_radius(999.)
                                .background(bg)
                                .backdrop_blur(3.)
                                .padding((6., 14.))
                                .child(label().text(q.text.clone()).font_size(14.).line_height(20. / 14.).letter_spacing(0.28).color(ink).max_lines(1)),
                        )
                        .into_element()
                })
                .collect::<Vec<_>>(),
        )
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shake_steps_through_its_keyframes() {
        assert_eq!(shake_x(-1.), 0.);
        assert_eq!(shake_x(0.), 0.);
        // Each 40 ms step starts at its keyframe.
        assert!((shake_x(40.) + 2.).abs() < 1e-5);
        assert!((shake_x(80.) - 2.).abs() < 1e-5);
        assert!((shake_x(160.) - 2.).abs() < 1e-5);
        assert_eq!(shake_x(200.), 0.);
        // easeIn: a fifth of the way through the first step it has moved little.
        let early = shake_x(8.);
        assert!(early < 0. && early > -0.2, "{early}");
    }

    #[test]
    fn the_spring_curve_matches_motion() {
        // node: springCurve({ bounce: 0.2, visualDuration: 0.2 }) → ms 482, points[1] 0.0646, points[12] 1.0251.
        let c = spring_curve(0.2, 0.2);
        let omega = 2. * std::f64::consts::PI / 0.24;
        let zeta: f64 = 0.8;
        let damped = omega * (1. - zeta * zeta).sqrt();
        let seconds = (1000. * 1f64.hypot(zeta * omega / damped)).ln() / (zeta * omega);
        assert_eq!(c.ms, (seconds * 1000.).round() as f32);
        assert_eq!(c.points[0], 0.);
        assert_eq!(c.points[48], 1.);
        // It overshoots: scale past 1, the pill a little above its place.
        assert!(c.points.iter().any(|&p| p > 1.));
        assert_eq!(c.at(0.), 0.);
        assert_eq!(c.at(1.), 1.);
    }

    #[test]
    fn the_browser_checks_an_email() {
        assert_eq!(validity("", true, InputKind::Email), Some(Validity::ValueMissing));
        assert_eq!(validity("", false, InputKind::Email), None);
        assert_eq!(validity("hollis", true, InputKind::Email), Some(Validity::TypeMismatch));
        assert_eq!(validity("hollis@example.com", true, InputKind::Email), None);
        assert_eq!(validity("a@b", true, InputKind::Email), None);
        assert!(!is_email("a@-b.com") && !is_email("a@b..com") && !is_email("@b.com") && !is_email("a b@c.com"));
        assert_eq!(validity("hollis", true, InputKind::Text), None);
    }
}
