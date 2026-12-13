//! Arrive: glass-toast.tsx. News that arrives on the page. The page leans in towards the place the
//! toast is about to stand, the toast comes up out of it, and a ripple runs out as the page lets go
//! (glass-gather: `gather_page`). Toasts pile up behind the newest one. Press the pile and it opens
//! into a list under a header of two glass buttons: one shows less (the list folds back into the
//! pile), one clears it. Each toast is swiped away, closed from its corner, or leaves by itself.
//!
//!   GlassToaster::new()                                    // once, near the root of your app
//!
//!   toast().show("Event created");                         // from anywhere
//!   toast().success(ToastOptions::new("Changes saved").description("Friday at 10:00"));
//!   toast().show(ToastOptions::new("Message archived").action("Undo", restore));
//!   toast().promise(save(), "Saving…", Some("Saved".into()), Some("Could not save".into()));
//!
//! A toast shows its type's icon, its title, its description, its action and a close button in its
//! corner. For a toast of your own, render it yourself (`GlassToaster::render`), with [`GlassToast`]
//! and its parts.
//!
//! UI SDK's toast (`@ui-sdk/core` components/toast: the queue and its timers, the stack's measures,
//! the presence, the swipe) is ported here too, statement for statement where it decides what is
//! seen; the kit's CSS (PLACE, FROM_TOP, FROM_BOTTOM, MOTION) is run as the transitions it declares.
//!
//! Not literal (see docs/notes/toast-port.md): no blur on text (LEAVE.blur); the page's lean leaves
//! the region's box live (`keep`) instead of leaving the region out of its picture (`skip`); no F6,
//! Escape or focus handling; no pending (Promise) actions; announcements are not made.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    future::Future,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use freya::prelude::*;
use freya_core::{
    element::{ElementExt, RenderContext},
    tree::DiffModifies,
};
use skia_safe::{self as sk, BlendMode, Paint, TileMode, canvas::SaveLayerRec, gradient, image_filters};

use crate::{
    components::{GlassButton, GlassButtonSize},
    engine::{
        BendMode, DarkOptics, GlassLayer, GlassOptics, GlassReveal, StrokeIcon, cubic_bezier, lerp, use_glass_layer, use_sim,
    },
    sweep::{GATHER, GatherOptions, gather::can_gather, gather_page},
};

/* ── The kit's numbers ───────────────────────────────────────────────────── */

/// The toast's own glass: that of every surface that opens over the page (Dialog's pane, GlassPopup's
/// surfaces): a 60% tint, a 10.25 px frost, Card's saturation, a 0.3 px line (black at 8% on light
/// glass, white at 79% on dark). No light of its own: a toast is a surface.
pub const TOAST_TINT: f32 = 0.6;
pub const TOAST_BLUR: f32 = 10.25;
fn optics() -> GlassOptics {
    GlassOptics {
        bend_mode: Some(BendMode::Radial),
        border_color: Some([0., 0., 0.]),
        border_alpha: Some(0.08),
        border_width: Some(0.3),
        frost_mix: Some(0.89),
        frost_edge: Some(1.15),
        saturation: Some(1.5),
        refraction: Some(1.),
        bend_depth: Some(0.7),
        bend_curve: Some(12.),
        dispersion: Some(0.),
        magnify: Some(0.),
        light: Some(0.),
        cursor_light: Some(false),
        shadow: Some(0.),
        dark: Some(DarkOptics { tint_color: Some([0., 0., 0.]), border_color: Some([1., 1., 1.]), border_alpha: Some(0.79), ..Default::default() }),
        ..Default::default()
    }
}
/// The gap between the toasts of an open stack (px). Closed, each toast behind the newest shows 10 px
/// past the one before it and is 5% smaller.
const GAP: f32 = 10.;
/// The header of an open list: its row, and the room it takes with the gap under it (px).
const ROW: f32 = 44.;
const HEAD: f32 = ROW + 10.;

/// The header's frost (glass-toast.tsx `HAZE`): `layers` layers of backdrop blur, each more blurred
/// and begun a step further in, reaching `x` past the row's sides, `top` above and `bottom` below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Haze {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub ramp_x: f32,
    pub ramp_top: f32,
    pub ramp_bottom: f32,
    pub layers: f32,
    pub peak: f32,
}
pub const HAZE: Haze = Haze { x: 40., top: 50., bottom: 40., ramp_x: 143., ramp_top: 120., ramp_bottom: 0., layers: 4., peak: 2. };

/// A toast comes up once the page has leant in half way (`wait` of GATHER.in), growing from `from` on
/// a spring (mass, stiffness, damping) while it fades up; the page softens around it in a ring `haze` px wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrive {
    pub wait: f32,
    pub from: f32,
    pub mass: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub haze: f32,
}
pub const ARRIVE: Arrive = Arrive { wait: 0.5, from: 0.8, mass: 1., stiffness: 256., damping: 19.2, haze: 40. };

/// A toast goes where it stands: within `time` s it fades as it grows to `scale` (its text blurs to `blur` px on the web).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leave {
    pub time: f32,
    pub blur: f32,
    pub scale: f32,
}
pub const LEAVE: Leave = Leave { time: 0.15, blur: 10., scale: 1.03 };
/// How long after a toast is shown the page begins to lean in for it (ms).
const LEAD: f32 = 48.;

/// `springEasing`: a spring from 0 to 1 as CSS `linear()` (25 points) and the time it is sampled over (s).
pub fn spring_easing(a: Arrive) -> (f32, [f32; 25]) {
    let (mass, stiffness, damping) = (a.mass as f64, a.stiffness as f64, a.damping as f64);
    let omega = (stiffness.max(1.) / mass.max(0.05)).sqrt();
    let zeta = (damping / (2. * (stiffness.max(1.) * mass.max(0.05)).sqrt())).max(0.05);
    let time = (500f64.ln() / (zeta.min(1.) * omega)).clamp(0.15, 3.);
    let at = |t: f64| {
        if zeta < 1. {
            let wd = omega * (1. - zeta * zeta).sqrt();
            1. - (-zeta * omega * t).exp() * ((wd * t).cos() + (zeta * omega / wd) * (wd * t).sin())
        } else {
            1. - (-omega * t).exp() * (1. + omega * t)
        }
    };
    let mut points = [0f32; 25];
    for (i, p) in points.iter_mut().enumerate() {
        // `Number(x.toFixed(3))`
        *p = if i == 24 { 1. } else { ((at(time * i as f64 / 24.) * 1000.).round() / 1000.) as f32 };
    }
    (time as f32, points)
}

/* ── UI SDK's queue: createToaster ───────────────────────────────────────── */

/// A toast's type: its icon, and how it is announced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastType {
    #[default]
    Default,
    Success,
    Info,
    Warning,
    Error,
    Loading,
}

/// A button on a toast: its word, and what it runs.
#[derive(Clone)]
pub struct ToastButton {
    pub label: String,
    pub on: Option<Rc<dyn Fn()>>,
}

/// One toast in the queue (UI SDK's `ToastData`).
#[derive(Clone)]
pub struct ToastData {
    pub id: u64,
    pub title: Option<String>,
    pub description: Option<String>,
    pub ty: ToastType,
    /// ms; `f64::INFINITY` stays until it is dismissed (a loading toast).
    pub duration: f64,
    pub version: u64,
    pub order: u64,
    pub action: Option<ToastButton>,
    pub cancel: Option<ToastButton>,
    pub dismissible: bool,
    /// Whatever a toast of your own needs (`data`).
    pub data: Option<Rc<dyn Any>>,
}

/// What a toast says, as `toast(message, options)` takes it.
#[derive(Clone, Default)]
pub struct ToastOptions {
    pub id: Option<u64>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub ty: Option<ToastType>,
    pub duration: Option<f64>,
    pub action: Option<ToastButton>,
    pub cancel: Option<ToastButton>,
    pub dismissible: Option<bool>,
    pub data: Option<Rc<dyn Any>>,
}

impl ToastOptions {
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: Some(title.into()), ..Default::default() }
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// An action button (Undo); it closes the toast once it has run.
    pub fn action(mut self, label: impl Into<String>, on: impl Fn() + 'static) -> Self {
        self.action = Some(ToastButton { label: label.into(), on: Some(Rc::new(on)) });
        self
    }
    /// An action button that only closes the toast.
    pub fn action_label(mut self, label: impl Into<String>) -> Self {
        self.action = Some(ToastButton { label: label.into(), on: None });
        self
    }
    /// A plain close button beside the action (Dismiss).
    pub fn cancel(mut self, label: impl Into<String>, on: impl Fn() + 'static) -> Self {
        self.cancel = Some(ToastButton { label: label.into(), on: Some(Rc::new(on)) });
        self
    }
    /// ms.
    pub fn duration(mut self, ms: f64) -> Self {
        self.duration = Some(ms);
        self
    }
    pub fn data(mut self, data: impl Any) -> Self {
        self.data = Some(Rc::new(data));
        self
    }
    pub fn dismissible(mut self, d: bool) -> Self {
        self.dismissible = Some(d);
        self
    }
}

impl From<&str> for ToastOptions {
    fn from(t: &str) -> Self {
        Self::new(t)
    }
}
impl From<String> for ToastOptions {
    fn from(t: String) -> Self {
        Self::new(t)
    }
}

static IDS: AtomicU64 = AtomicU64::new(0);
static ORDERS: AtomicU64 = AtomicU64::new(0);

struct Queue {
    toasts: RefCell<Vec<ToastData>>,
    listeners: RefCell<Vec<(u64, Rc<dyn Fn()>)>>,
    next: Cell<u64>,
    duration: f64,
}

/// A queue of toasts (UI SDK's `createToaster()`); [`toast()`] is the page's.
#[derive(Clone)]
pub struct Toaster(Rc<Queue>);

impl PartialEq for Toaster {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

thread_local! {
    static PAGE: Toaster = Toaster::new();
}

/// The page's queue: `toast().show("Saved")` from anywhere.
pub fn toast() -> Toaster {
    PAGE.with(|t| t.clone())
}

impl Default for Toaster {
    fn default() -> Self {
        Self::new()
    }
}

impl Toaster {
    pub fn new() -> Self {
        Self::with_duration(5000.)
    }
    /// `createToaster({ duration })`: how long a toast stays, in ms (default 5000).
    pub fn with_duration(ms: f64) -> Self {
        Self(Rc::new(Queue { toasts: RefCell::default(), listeners: RefCell::default(), next: Cell::new(0), duration: ms }))
    }

    fn notify(&self) {
        let listeners: Vec<_> = self.0.listeners.borrow().iter().map(|l| l.1.clone()).collect();
        for l in listeners {
            l();
        }
    }

    fn complete(&self, o: ToastOptions, previous: Option<&ToastData>) -> ToastData {
        let ty = o.ty.or(previous.map(|p| p.ty)).unwrap_or_default();
        let changed = previous.is_some_and(|p| p.ty != ty);
        let keep = |v: Option<f64>| if changed { None } else { v };
        ToastData {
            id: o.id.or(previous.map(|p| p.id)).unwrap_or_else(|| IDS.fetch_add(1, Ordering::Relaxed) + 1),
            title: o.title.or_else(|| previous.and_then(|p| p.title.clone())),
            description: o.description.or_else(|| previous.and_then(|p| p.description.clone())),
            ty,
            duration: o.duration.or(keep(previous.map(|p| p.duration))).unwrap_or(if ty == ToastType::Loading { f64::INFINITY } else { self.0.duration }),
            version: previous.map_or(0, |p| p.version) + 1,
            order: previous.map(|p| p.order).unwrap_or_else(|| ORDERS.fetch_add(1, Ordering::Relaxed) + 1),
            action: o.action.or_else(|| previous.and_then(|p| p.action.clone())),
            cancel: o.cancel.or_else(|| previous.and_then(|p| p.cancel.clone())),
            dismissible: o.dismissible.or(previous.map(|p| p.dismissible)).unwrap_or(true),
            data: o.data.or_else(|| previous.and_then(|p| p.data.clone())),
        }
    }

    fn add(&self, o: ToastOptions) -> u64 {
        if let Some(id) = o.id
            && self.0.toasts.borrow().iter().any(|t| t.id == id)
        {
            self.update(id, o);
            return id;
        }
        let t = self.complete(o, None);
        let id = t.id;
        self.0.toasts.borrow_mut().insert(0, t);
        self.notify();
        id
    }

    /// Shows a toast. Returns its id.
    pub fn show(&self, o: impl Into<ToastOptions>) -> u64 {
        self.add(o.into())
    }
    fn typed(&self, ty: ToastType, o: impl Into<ToastOptions>) -> u64 {
        self.add(ToastOptions { ty: Some(ty), ..o.into() })
    }
    pub fn success(&self, o: impl Into<ToastOptions>) -> u64 {
        self.typed(ToastType::Success, o)
    }
    /// Announced assertively on the web.
    pub fn error(&self, o: impl Into<ToastOptions>) -> u64 {
        self.typed(ToastType::Error, o)
    }
    pub fn info(&self, o: impl Into<ToastOptions>) -> u64 {
        self.typed(ToastType::Info, o)
    }
    pub fn warning(&self, o: impl Into<ToastOptions>) -> u64 {
        self.typed(ToastType::Warning, o)
    }
    /// Stays until you update or dismiss it.
    pub fn loading(&self, o: impl Into<ToastOptions>) -> u64 {
        self.typed(ToastType::Loading, o)
    }

    /// A loading toast for a piece of work, turned into a success or an error in place when it
    /// settles (`None`: the toast closes then). A toast dismissed while loading stays closed.
    pub fn promise<T, E>(&self, work: impl Future<Output = Result<T, E>> + 'static, loading: impl Into<ToastOptions>, success: Option<ToastOptions>, error: Option<ToastOptions>) -> u64 {
        let id = self.loading(loading);
        let this = self.clone();
        spawn_in_window(async move {
            let (ty, message) = match work.await {
                Ok(_) => (ToastType::Success, success),
                Err(_) => (ToastType::Error, error),
            };
            match message {
                None => {
                    this.close(id);
                }
                Some(m) => {
                    this.update(id, ToastOptions { ty: Some(ty), ..m });
                }
            }
        });
        id
    }

    /// Changes a toast in place. False when it is gone.
    pub fn update(&self, id: u64, o: impl Into<ToastOptions>) -> bool {
        let mut toasts = self.0.toasts.borrow_mut();
        let Some(i) = toasts.iter().position(|t| t.id == id) else { return false };
        let next = self.complete(ToastOptions { id: Some(id), ..o.into() }, Some(&toasts[i]));
        toasts[i] = next;
        drop(toasts);
        self.notify();
        true
    }

    fn close(&self, id: u64) -> bool {
        if std::env::var("TOAST_DEBUG").is_ok() {
            eprintln!("close {id} {}", std::backtrace::Backtrace::force_capture());
        }
        let mut toasts = self.0.toasts.borrow_mut();
        let Some(i) = toasts.iter().position(|t| t.id == id) else { return false };
        toasts.remove(i);
        drop(toasts);
        self.notify();
        true
    }

    /// Closes one toast by id, or every toast without one.
    pub fn dismiss(&self, id: Option<u64>) {
        let ids: Vec<u64> = self.0.toasts.borrow().iter().map(|t| t.id).filter(|t| id.is_none_or(|id| id == *t)).collect();
        for id in ids {
            self.close(id);
        }
    }

    /// The toasts in the queue, newest first.
    pub fn toasts(&self) -> Vec<ToastData> {
        self.0.toasts.borrow().clone()
    }

    /// Calls `f` whenever a toast is added, updated or closed. Returns what stops it.
    pub fn subscribe(&self, f: impl Fn() + 'static) -> Box<dyn Fn()> {
        let id = self.0.next.get() + 1;
        self.0.next.set(id);
        self.0.listeners.borrow_mut().push((id, Rc::new(f)));
        let queue = Rc::downgrade(&self.0);
        Box::new(move || {
            if let Some(q) = queue.upgrade() {
                q.listeners.borrow_mut().retain(|l| l.0 != id);
            }
        })
    }
}

/* ── UI SDK's swipe (swipe.js) ───────────────────────────────────────────── */

const SLOP: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Up,
    Down,
    Left,
    Right,
}

fn along(d: Swipe, x: f32, y: f32) -> f32 {
    match d {
        Swipe::Up => -y,
        Swipe::Down => y,
        Swipe::Left => -x,
        Swipe::Right => x,
    }
}

fn resist(distance: f32) -> f32 {
    distance.signum() * 4. * (distance.abs() / 4.).ln_1p()
}

fn swipe_offset(x: f32, y: f32, axis_x: bool, dirs: &[Swipe]) -> (f32, f32) {
    let free = |v: f32, neg: Swipe, pos: Swipe| if (v < 0. && dirs.contains(&neg)) || (v > 0. && dirs.contains(&pos)) { v } else { resist(v) };
    if axis_x { (free(x, Swipe::Left, Swipe::Right), 0.) } else { (0., free(y, Swipe::Up, Swipe::Down)) }
}

/// Velocities in px a ms.
fn swipe_outcome(x: f32, y: f32, vx: f32, vy: f32, dirs: &[Swipe]) -> Option<Swipe> {
    dirs.iter().copied().find(|d| {
        let (distance, speed) = (along(*d, x, y), along(*d, vx, vy));
        distance >= 40. || (distance > SLOP && speed >= 0.3)
    })
}

/// Some(Some(x axis?)) once the pointer has moved past the slop on an allowed axis; Some(None) on a refused one.
fn swipe_axis(x: f32, y: f32, dirs: &[Swipe]) -> Option<Option<bool>> {
    if x.hypot(y) < SLOP {
        return None;
    }
    let axis_x = x.abs() > y.abs();
    let allowed = dirs.iter().any(|d| if axis_x { matches!(d, Swipe::Left | Swipe::Right) } else { matches!(d, Swipe::Up | Swipe::Down) });
    Some(allowed.then_some(axis_x))
}

/* ── Placing the stack ───────────────────────────────────────────────────── */

/// Where the stack stands: the side of the screen…
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastSide {
    #[default]
    Top,
    Bottom,
}

/// …and along it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastAlign {
    Start,
    Center,
    #[default]
    End,
}

/// A toast's place in the stack, as UI SDK writes it (`--toast-index`, `--toast-offset`) with the
/// region's `--toast-count` and `--toast-stack-height`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    index: f32,
    offset: f32,
    count: f32,
    stack: f32,
}

/// A CSS transition of one value.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ease {
    Bezier(f32, f32, f32, f32),
    Spring,
}

#[derive(Clone, Copy, Debug)]
struct Tween {
    from: f32,
    to: f32,
    /// Seconds since it began (delay included).
    t: f32,
    dur: f32,
    delay: f32,
    ease: Ease,
}

const OUT: Ease = Ease::Bezier(0., 0., 0.58, 1.);
const STACK: Ease = Ease::Bezier(0.22, 1., 0.36, 1.);
const FLING: Ease = Ease::Bezier(0.32, 0.72, 0., 1.);

impl Tween {
    fn at(v: f32) -> Self {
        Self { from: v, to: v, t: 0., dur: 0., delay: 0., ease: OUT }
    }
    fn progress(&self) -> f32 {
        if self.dur <= 0. {
            return 1.;
        }
        ((self.t - self.delay) / self.dur).clamp(0., 1.)
    }
    fn value(&self) -> f32 {
        let p = self.progress();
        let k = match self.ease {
            Ease::Bezier(a, b, c, d) => cubic_bezier(a, b, c, d, p),
            Ease::Spring => linear_points(&spring_easing(ARRIVE).1, p),
        };
        lerp(self.from, self.to, k)
    }
    fn running(&self) -> bool {
        self.t < self.delay + self.dur
    }
    /// The value's new target under the transition the element has now (none: `dur` 0).
    fn go(&mut self, to: f32, dur: f32, delay: f32, ease: Ease) {
        if (to - self.to).abs() < 1e-4 {
            return;
        }
        let now = self.value();
        *self = Self { from: now, to, t: 0., dur, delay, ease };
    }
    fn jump(&mut self, v: f32) {
        *self = Self::at(v);
    }
    fn step(&mut self, dt: f32) {
        self.t += dt;
    }
}

/// CSS `linear(…)`, its points evenly spaced.
fn linear_points(points: &[f32], t: f32) -> f32 {
    let x = t.clamp(0., 1.) * (points.len() - 1) as f32;
    let i = (x.floor() as usize).min(points.len() - 2);
    lerp(points[i], points[i + 1], x - i as f32)
}

/// What the kit's classes make of a toast, one frame: its box and its parts.
#[derive(Clone, Copy, Debug)]
struct Css {
    y: Tween,
    x: Tween,
    scale: Tween,
    height: Tween,
    opacity: Tween,
    content: Tween,
    corner: Tween,
}

/// One toast in the region (UI SDK's item, with what the kit keeps for it).
struct Item {
    toast: ToastData,
    index: usize,
    leaving: bool,
    /// Seconds since it was shown, and since it began to leave.
    age: f32,
    gone: Option<f32>,
    starting: bool,
    /// Its natural height (UI SDK measures it), and its place (the last before it began to leave).
    height: Option<f32>,
    place: Place,
    /// The kit's arrival: how long it waits for the page (s), whether the page leans in for it.
    wait: f32,
    met: bool,
    leaned: bool,
    arriving: bool,
    swipe: (f32, f32),
    swiping: bool,
    swiped: Option<Swipe>,
    hovered: bool,
    css: Css,
}

/// A running countdown (toast-timers.js).
struct Countdown {
    version: u64,
    remaining: f64,
    started: Option<Instant>,
    run: u64,
}

struct Drag {
    id: u64,
    start: (f32, f32),
    samples: Vec<(f32, f32, Instant)>,
    axis: Option<bool>,
    refused: bool,
    moved: f32,
}

/// The region: UI SDK's toast region and the kit's toaster, stepped once a frame.
struct Region {
    toaster: Toaster,
    items: Vec<Item>,
    side: ToastSide,
    align: ToastAlign,
    max_visible: usize,
    offset: f32,
    gather: bool,
    expanded: bool,
    window: (f32, f32),
    listed: bool,
    /// What the stack measured while it had a header to show.
    held: (f32, f32),
    /// The header is kept this long after there is no list to head (s), and its fade.
    kept: Option<f32>,
    head_fade: Tween,
    head_y: Tween,
    clearing: bool,
    /// Where the pointer is (window px): what the region and each toast are hovered by.
    pointer: Option<(f32, f32)>,
    countdowns: HashMap<u64, Countdown>,
    paused: Vec<&'static str>,
    drag: Option<Drag>,
    /// How far the pointer has gone since it went down (a press after a swipe opens nothing).
    moved: f32,
    down: (f32, f32),
    /// Toasts to close, gathers to start: run once the region is no longer borrowed.
    to_close: Vec<u64>,
    to_gather: Vec<(f32, f32)>,
    to_count: Vec<(u64, f64, u64)>,
    runs: u64,
}

impl Region {
    fn width(&self) -> f32 {
        (self.window.0 - 32.).clamp(0., 360.)
    }

    fn count(&self) -> usize {
        self.items.len()
    }

    fn staying(&self) -> usize {
        self.items.iter().filter(|i| !i.leaving).count()
    }

    fn open(&self) -> bool {
        self.expanded || (self.listed && self.count() > 1)
    }

    /// UI SDK's `refresh`: the queue's first `max_visible` are shown, the others leave.
    fn refresh(&mut self) {
        let queued = self.toaster.toasts();
        let visible: Vec<ToastData> = queued.iter().take(self.max_visible).cloned().collect();
        let mut items: Vec<Item> = vec![];
        let mut old = std::mem::take(&mut self.items);
        for (index, t) in visible.into_iter().enumerate() {
            match old.iter().position(|i| i.toast.id == t.id && !i.leaving) {
                Some(p) => {
                    let mut item = old.remove(p);
                    item.toast = t;
                    item.index = index;
                    items.push(item);
                }
                None => {
                    let mut item = Item::new(t, index);
                    // The newest toast is met by the page, and waits for it to lean in half way.
                    item.met = self.gather && index == 0 && can_gather();
                    item.wait = if item.met { (LEAD + (GATHER.in_ as f32 * ARRIVE.wait).round()) / 1000. } else { 0. };
                    items.push(item);
                }
            }
        }
        for mut item in old {
            if !item.leaving {
                item.leaving = true;
                item.gone = Some(0.);
            }
            items.push(item);
        }
        items.sort_by(|a, b| b.toast.order.cmp(&a.toast.order));
        self.items = items;
        // A list of one is a toast (the kit's effect on `count`).
        if self.count() < 2 {
            self.listed = false;
        }
        self.layout();
        self.timers();
    }

    /// toast-dom.js `stackLayout`, written on the toasts that stay.
    fn layout(&mut self) {
        let mut offset = 0.;
        let mut places = vec![];
        for item in self.items.iter().filter(|i| !i.leaving) {
            places.push((item.toast.id, item.index as f32, offset));
            offset += item.height.unwrap_or(0.);
        }
        let count = places.len() as f32;
        for item in self.items.iter_mut().filter(|i| !i.leaving) {
            if let Some(p) = places.iter().find(|p| p.0 == item.toast.id) {
                item.place = Place { index: p.1, offset: p.2, count, stack: offset };
            }
        }
        if count > 1. {
            self.held = (offset, count);
        }
    }

    fn front_height(&self) -> f32 {
        self.items.iter().find(|i| !i.leaving).and_then(|i| i.height).unwrap_or(0.)
    }

    fn stack_height(&self) -> f32 {
        self.items.iter().filter(|i| !i.leaving).map(|i| i.height.unwrap_or(0.)).sum()
    }

    /// toast-timers.js `apply`.
    fn timers(&mut self) {
        let shown: Vec<(u64, u64, f64)> = self.items.iter().filter(|i| !i.leaving).map(|i| (i.toast.id, i.toast.version, i.toast.duration)).collect();
        self.countdowns.retain(|id, _| shown.iter().any(|s| s.0 == *id));
        let paused = !self.paused.is_empty();
        for (id, version, duration) in shown {
            let c = self.countdowns.entry(id).or_insert(Countdown { version, remaining: duration, started: None, run: 0 });
            if c.version != version {
                stop(c);
                *c = Countdown { version, remaining: duration, started: None, run: 0 };
            }
            if paused {
                stop(c);
            } else if c.started.is_none() && c.remaining.is_finite() {
                self.runs += 1;
                c.started = Some(Instant::now());
                c.run = self.runs;
                self.to_count.push((id, c.remaining.max(0.), c.run));
            }
        }
    }

    fn pause(&mut self, reason: &'static str) {
        if !self.paused.contains(&reason) {
            self.paused.push(reason);
            self.timers();
        }
    }

    fn resume(&mut self, reason: &'static str) {
        if self.paused.contains(&reason) {
            self.paused.retain(|r| *r != reason);
            self.timers();
        }
    }

    /// The region's box on the window (left, top, width, height), as the kit places it.
    fn region_box(&self) -> (f32, f32, f32, f32) {
        let w = self.width();
        let left = match self.align {
            ToastAlign::Start => self.offset,
            ToastAlign::Center => (self.window.0 - w) / 2.,
            ToastAlign::End => self.window.0 - self.offset - w,
        };
        let h = if self.open() { self.stack_height() + (self.count() as f32 - 1.) * GAP + if self.head() { HEAD } else { 0. } } else { self.front_height() };
        let top = match self.side {
            ToastSide::Top => self.offset,
            ToastSide::Bottom => self.window.1 - self.offset - h,
        };
        (left, top, w, h)
    }

    fn head(&self) -> bool {
        self.open() && self.count() > 1
    }

    /// One frame: the toasts' clocks, their transitions, the lean, the leaving.
    fn step(&mut self, dt: f32) -> bool {
        let open = if self.open() { 1. } else { 0. };
        let head = if self.head() { HEAD } else { 0. };
        let (spring_time, _) = spring_easing(ARRIVE);
        let front = self.front_height();
        let width = self.width();
        let region = self.region_box();
        let mut moving = false;
        let side = self.side;
        let gather = self.gather;
        for item in &mut self.items {
            item.age += dt;
            if let Some(g) = item.gone.as_mut() {
                *g += dt;
            }
            // The lean begins LEAD ms after the toast is shown, if it is still there.
            if item.met && !item.leaned && item.age * 1000. >= LEAD {
                item.leaned = true;
                if !item.leaving && gather {
                    let h = item.height.unwrap_or(0.);
                    let behind = (item.place.count - 1.).max(0.);
                    let y = match side {
                        ToastSide::Top => region.1 + h / 2.,
                        ToastSide::Bottom if open > 0. => region.1 + HEAD + h / 2.,
                        ToastSide::Bottom => region.1 + region.3 - behind * 10. - h / 2.,
                    };
                    self.to_gather.push((region.0 + region.2 / 2., y));
                }
            }
            if item.arriving && item.age >= item.wait + spring_time + 0.05 {
                item.arriving = false;
            }
            let p = item.place;
            let (index, h) = (p.index, item.height.unwrap_or(0.));
            let is_front = item.index == 0 && !item.leaving;
            // PLACE, FROM_TOP, FROM_BOTTOM.
            let height = if is_front { h } else { open * h + (1. - open) * front };
            let y = match side {
                ToastSide::Top => open * (p.offset + index * GAP + head) + (1. - open) * index * 10.,
                ToastSide::Bottom => {
                    let after = (p.count - 1. - index).max(0.);
                    -(open * (p.stack - p.offset - h + after * GAP) + (1. - open) * after * 10.)
                }
            };
            let scale = 1. - (1. - open) * index * 0.05;
            let ending = item.gone.is_some();
            let (mut ty, mut tx) = (y + item.swipe.1, item.swipe.0);
            if ending {
                match item.swiped {
                    Some(Swipe::Left) => tx = -1.1 * width,
                    Some(Swipe::Right) => tx = 1.1 * width,
                    Some(Swipe::Up) => ty = y - height,
                    Some(Swipe::Down) => ty = y + height,
                    None => {}
                }
            }
            let target_scale = if ending { scale * LEAVE.scale } else if item.starting && is_front { ARRIVE.from } else { scale };
            let target_opacity = if ending || item.starting { 0. } else { 1. };
            let content = if item.index == 0 && !item.leaving { 1. } else { open };
            let css = &mut item.css;
            if item.starting {
                css.y.jump(ty);
                css.x.jump(tx);
                css.scale.jump(target_scale);
                css.height.jump(height);
                css.opacity.jump(0.);
                css.content.jump(content);
            } else if item.swiping {
                css.y.jump(ty);
                css.x.jump(tx);
            } else if ending {
                css.opacity.go(0., LEAVE.time, 0., OUT);
                css.scale.go(target_scale, LEAVE.time, 0., OUT);
                css.y.go(ty, 0.3, 0., FLING);
                css.x.go(tx, 0.3, 0., FLING);
                css.height.jump(height);
            } else if item.arriving {
                let wait = item.wait;
                css.opacity.go(target_opacity, 0.2, wait, OUT);
                css.scale.go(target_scale, spring_time, wait, Ease::Spring);
                css.y.go(ty, 0.45, 0., STACK);
                css.x.go(tx, 0.45, 0., STACK);
                css.height.go(height, 0.45, 0., STACK);
            } else {
                css.opacity.go(target_opacity, 0.25, 0., OUT);
                css.scale.go(target_scale, 0.45, 0., STACK);
                css.y.go(ty, 0.45, 0., STACK);
                css.x.go(tx, 0.45, 0., STACK);
                css.height.go(height, 0.45, 0., STACK);
            }
            if !item.starting {
                // The text of a toast behind the newest: opacity `open`, 0.2 s, (1 − open) × 300 ms late.
                css.content.go(content, 0.2, if item.index == 0 { 0. } else { (1. - open) * 0.3 }, OUT);
            }
            // The corner's cross: on the toast under the pointer, 150 ms.
            css.corner.go(if item.hovered { 1. } else { 0. }, 0.15, 0., OUT);
            for t in [&mut css.y, &mut css.x, &mut css.scale, &mut css.height, &mut css.opacity, &mut css.content, &mut css.corner] {
                t.step(dt);
                moving |= t.running();
            }
            // UI SDK's animateIn: the starting style is taken off a frame after the toast is shown.
            if item.starting && item.height.is_some() {
                item.starting = false;
                moving = true;
            }
            moving |= item.starting || item.arriving || (item.met && !item.leaned);
        }
        if std::env::var("TOAST_DEBUG").is_ok() {
            for i in &self.items {
                eprintln!("step id={} idx={} leaving={} age={:.3} gone={:?} start={} arr={} h={:?} op={:.3} sc={:.3} y={:.1} hgt={:.1}", i.toast.id, i.index, i.leaving, i.age, i.gone, i.starting, i.arriving, i.height, i.css.opacity.value(), i.css.scale.value(), i.css.y.value(), i.css.height.value());
            }
        }
        // The pointer on the region pauses its timers (UI SDK's watchAttention); on a toast it shows its cross.
        let inside = |p: (f32, f32), b: (f32, f32, f32, f32)| p.0 >= b.0 && p.0 < b.0 + b.2 && p.1 >= b.1 && p.1 < b.1 + b.3;
        let on_region = self.pointer.is_some_and(|p| inside(p, region));
        if on_region {
            self.pause("item-hover");
        } else {
            self.resume("item-hover");
        }
        let (window_h, offset) = (self.window.1, self.offset);
        // `:hover` is the topmost toast under the pointer (z-index 100 − index).
        let mut under: Option<(f32, u64)> = None;
        for item in &self.items {
            let (h, y) = (item.css.height.value(), item.css.y.value());
            let top = match side {
                ToastSide::Top => region.1 + y,
                ToastSide::Bottom => window_h - offset + y - h,
            };
            if self.pointer.is_some_and(|p| inside(p, (region.0 + item.css.x.value(), top, width, h))) && under.is_none_or(|u| item.place.index < u.0) {
                under = Some((item.place.index, item.toast.id));
            }
        }
        for item in &mut self.items {
            let hovered = under.is_some_and(|u| u.1 == item.toast.id);
            if hovered != item.hovered {
                item.hovered = hovered;
                moving = true;
            }
        }
        // animateOut: gone once its transitions have finished.
        let before = self.items.len();
        self.items.retain(|i| !(i.gone.is_some_and(|g| g > 0.02) && !i.css.opacity.running() && !i.css.scale.running() && !i.css.y.running() && !i.css.x.running()));
        if self.items.len() != before {
            if self.count() < 2 {
                self.listed = false;
            }
            self.layout();
            moving = true;
        }
        // The header: kept 320 ms after the toasts it is about are gone; it fades in 300 ms.
        let count = self.count();
        if count > 1 {
            self.kept = None;
        } else if let Some(k) = self.kept.as_mut() {
            *k += dt;
        } else if self.head_fade.to > 0. || self.head_fade.running() {
            self.kept = Some(0.);
        }
        let shown = if self.head() && self.staying() > 1 { 1. } else { 0. };
        self.head_fade.go(shown, 0.3, 0., OUT);
        self.head_y.go(if shown > 0. { 0. } else { 8. }, 0.3, 0., OUT);
        self.head_fade.step(dt);
        self.head_y.step(dt);
        moving |= self.head_fade.running() || self.head_y.running() || self.kept.is_some_and(|k| k < 0.32);
        moving || !self.to_gather.is_empty()
    }

    fn header_kept(&self) -> bool {
        self.count() > 1 || self.kept.is_some_and(|k| k < 0.32)
    }
}

fn stop(c: &mut Countdown) {
    if let Some(at) = c.started.take() {
        c.remaining -= at.elapsed().as_secs_f64() * 1000.;
        c.run = 0;
    }
}

impl Item {
    fn new(toast: ToastData, index: usize) -> Self {
        Self {
            toast,
            index,
            leaving: false,
            age: 0.,
            gone: None,
            starting: true,
            height: None,
            place: Place::default(),
            wait: 0.,
            met: false,
            leaned: false,
            arriving: true,
            swipe: (0., 0.),
            swiping: false,
            swiped: None,
            hovered: false,
            css: Css {
                y: Tween::at(0.),
                x: Tween::at(0.),
                scale: Tween::at(1.),
                height: Tween::at(0.),
                opacity: Tween::at(0.),
                content: Tween::at(1.),
                corner: Tween::at(0.),
            },
        }
    }
}

type Shared = Rc<RefCell<Region>>;

/// What the toasts and the header reach the region by.
#[derive(Clone)]
struct Handle {
    region: Shared,
    poke: Rc<dyn Fn()>,
}

impl Handle {
    /// Runs what the region asked for, once it is no longer borrowed (closes, gathers, countdowns), and draws it.
    fn flush(&self) {
        self.effects();
        (self.poke)();
    }

    /// What the region asked for: closes, gathers, countdowns.
    fn effects(&self) {
        let (close, gather, count, toaster, keep) = {
            let mut r = self.region.borrow_mut();
            let keep = r.region_box();
            (std::mem::take(&mut r.to_close), std::mem::take(&mut r.to_gather), std::mem::take(&mut r.to_count), r.toaster.clone(), keep)
        };
        for id in close {
            toaster.close(id);
        }
        for point in gather {
            // native: the region's box is left live (`keep`): Freya cannot leave the toasts out of the picture.
            let _ = gather_page(
                (point.0 as f64, point.1 as f64),
                GatherOptions { haze: Some(ARRIVE.haze as f64), keep: Some(Area::new((keep.0, keep.1).into(), (keep.2, keep.3.max(1.)).into())), keep_radius: 22., ..Default::default() },
            );
        }
        for (id, ms, run) in count {
            let region = self.region.clone();
            let handle = self.clone();
            spawn_in_window(async move {
                freya_core::io::timer::timer(Duration::from_secs_f64(ms / 1000.)).await;
                let expired = {
                    let mut r = region.borrow_mut();
                    match r.countdowns.get_mut(&id) {
                        Some(c) if c.run == run => {
                            c.started = None;
                            c.remaining = 0.;
                            r.to_close.push(id);
                            true
                        }
                        _ => false,
                    }
                };
                if expired {
                    handle.flush();
                }
            });
        }
    }

    fn close(&self, id: u64) {
        self.region.borrow_mut().to_close.push(id);
        self.flush();
    }
}

/* ── The toaster ─────────────────────────────────────────────────────────── */

/// A toast of your own, built in [`GlassToaster::render`].
#[derive(Clone, Default)]
pub struct GlassToast {
    icon: Option<Option<Element>>,
    elements: Vec<Element>,
}

impl GlassToast {
    pub fn new() -> Self {
        Self::default()
    }
    /// What stands before the text, in place of the type's icon. `None`: nothing.
    pub fn icon(mut self, icon: Option<Element>) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl ChildrenExt for GlassToast {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.elements
    }
}

type Render = Rc<dyn Fn(&ToastData) -> GlassToast>;

/// The stack of toasts. Place it once, near the root of your app (inside a `SweepLayer` for the
/// page's lean); [`toast()`] then shows a toast from anywhere. It stands over the page, 16 px from the
/// edges of the window: at the end of the top edge, or on the side and the end you give it.
#[derive(Clone)]
pub struct GlassToaster {
    toaster: Option<Toaster>,
    side: ToastSide,
    align: ToastAlign,
    offset: f32,
    title: Option<String>,
    less: String,
    clear: String,
    tint: f32,
    blur: f32,
    gather: bool,
    expanded: bool,
    max_visible: usize,
    render: Option<Render>,
    key: DiffKey,
}

impl PartialEq for GlassToaster {
    fn eq(&self, o: &Self) -> bool {
        self.toaster == o.toaster
            && (self.side, self.align, self.offset, &self.title, &self.less, &self.clear, self.tint, self.blur, self.gather, self.expanded, self.max_visible)
                == (o.side, o.align, o.offset, &o.title, &o.less, &o.clear, o.tint, o.blur, o.gather, o.expanded, o.max_visible)
            && match (&self.render, &o.render) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Default for GlassToaster {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassToaster {
    pub fn new() -> Self {
        Self {
            toaster: None,
            side: ToastSide::Top,
            align: ToastAlign::End,
            offset: 16.,
            title: None,
            less: "Show less".into(),
            clear: "Clear".into(),
            tint: TOAST_TINT,
            blur: TOAST_BLUR,
            gather: true,
            expanded: false,
            max_visible: 3,
            render: None,
            key: DiffKey::None,
        }
    }
    /// A queue of its own (`Toaster::new()`); default: the page's ([`toast()`]).
    pub fn toaster(mut self, t: Toaster) -> Self {
        self.toaster = Some(t);
        self
    }
    pub fn side(mut self, side: ToastSide) -> Self {
        self.side = side;
        self
    }
    pub fn align(mut self, align: ToastAlign) -> Self {
        self.align = align;
        self
    }
    /// How far the stack keeps from the edges of the window (px, default 16).
    pub fn offset(mut self, offset: f32) -> Self {
        self.offset = offset.max(0.);
        self
    }
    /// A name for the open list, at the start of its header.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    /// The words on the header's buttons (default Show less, Clear).
    pub fn labels(mut self, less: impl Into<String>, clear: impl Into<String>) -> Self {
        self.less = less.into();
        self.clear = clear.into();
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
    /// `false` leaves the page still as a toast arrives.
    pub fn gather(mut self, gather: bool) -> Self {
        self.gather = gather;
        self
    }
    /// Keeps it a list.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
    /// How many show at once (default 3).
    pub fn max_visible(mut self, n: usize) -> Self {
        self.max_visible = n;
        self
    }
    /// Renders each toast: a [`GlassToast`] with its parts.
    pub fn render(mut self, f: impl Fn(&ToastData) -> GlassToast + 'static) -> Self {
        self.render = Some(Rc::new(f));
        self
    }
}

impl KeyExt for GlassToaster {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassToaster {
    fn render(&self) -> impl IntoElement {
        let toaster = self.toaster.clone().unwrap_or_else(toast);
        let region: Shared = use_hook(|| {
            Rc::new(RefCell::new(Region {
                toaster: toaster.clone(),
                items: vec![],
                side: self.side,
                align: self.align,
                max_visible: self.max_visible,
                offset: self.offset,
                gather: self.gather,
                expanded: self.expanded,
                window: (0., 0.),
                listed: false,
                held: (0., 1.),
                kept: None,
                head_fade: Tween::at(0.),
                head_y: Tween::at(8.),
                clearing: false,
                pointer: None,
                countdowns: HashMap::new(),
                paused: vec![],
                drag: None,
                moved: 0.,
                down: (0., 0.),
                to_close: vec![],
                to_gather: vec![],
                to_count: vec![],
                runs: 0,
            }))
        });
        // The handle the frame runs the region's requests with (no redraw: the frame is one).
        let quiet: Handle = use_hook(|| Handle { region: region.clone(), poke: Rc::new(|| {}) });
        let sim = use_sim(|| 0u32, {
            let quiet = quiet.clone();
            move |tick: &mut u32, dt: f32| {
                *tick = tick.wrapping_add(1);
                let moving = quiet.region.borrow_mut().step(dt);
                quiet.effects();
                moving
            }
        });
        let _ = *sim.state.read();
        let handle = use_hook(|| {
            let sim = sim.clone();
            // Drawn at once (UI SDK binds a toast as it is shown), then stepped every frame.
            Handle {
                region: region.clone(),
                poke: Rc::new(move || {
                    *sim.state.clone().write() += 1;
                    sim.wake();
                }),
            }
        });
        use_provide_context(|| handle.clone());
        {
            let mut r = region.borrow_mut();
            (r.side, r.align, r.max_visible, r.offset, r.gather, r.expanded) = (self.side, self.align, self.max_visible, self.offset, self.gather, self.expanded);
        }
        // UI SDK's region follows its queue.
        let follow = use_hook(|| Rc::new(RefCell::new(None::<(Toaster, Box<dyn Fn()>)>)));
        if follow.borrow().as_ref().is_none_or(|f| f.0 != toaster) {
            if let Some((_, stop)) = follow.borrow_mut().take() {
                stop();
            }
            region.borrow_mut().toaster = toaster.clone();
            let stop = toaster.subscribe({
                let handle = handle.clone();
                move || {
                    handle.region.borrow_mut().refresh();
                    handle.flush();
                }
            });
            *follow.borrow_mut() = Some((toaster.clone(), stop));
            region.borrow_mut().refresh();
            spawn({
                let handle = handle.clone();
                async move { handle.flush() }
            });
        }
        use_drop({
            let follow = follow.clone();
            let toaster = toaster.clone();
            move || {
                if let Some((_, stop)) = follow.borrow_mut().take() {
                    stop();
                }
                let _ = toaster;
            }
        });

        let r = region.borrow();
        let (left, top, width, _) = r.region_box();
        let open = r.open();
        let count = r.count();
        let mut root = rect()
            .position(Position::new_global().left(0.).top(0.))
            .width(Size::px(0.))
            .height(Size::px(0.))
            .layer(Layer::Overlay)
            .color(Color::WHITE)
            .on_global_pointer_move({
                let handle = handle.clone();
                move |e: Event<PointerEventData>| {
                    let at = e.global_location();
                    let had = handle.region.borrow().pointer;
                    handle.region.borrow_mut().pointer = Some((at.x as f32, at.y as f32));
                    // Only the region and its toasts care: wake the frame when the pointer is near them.
                    let (l, t, w, h) = handle.region.borrow().region_box();
                    let near = |p: (f32, f32)| p.0 > l - 40. && p.0 < l + w + 40. && p.1 > t - 60. && p.1 < t + h + 400.;
                    if near((at.x as f32, at.y as f32)) || had.is_some_and(near) {
                        handle.flush();
                    }
                }
            })
            // The window's size: a box as large as it, taking no press, with nothing in it.
            .child(
                rect()
                    .position(Position::new_global().left(0.).top(0.))
                    .width(Size::window_percent(100.))
                    .height(Size::window_percent(100.))
                    .interactive(Interactive::No)
                    .on_sized({
                        let handle = handle.clone();
                        move |e: Event<SizedEventData>| {
                            let size = (e.area.width(), e.area.height());
                            if handle.region.borrow().window != size {
                                handle.region.borrow_mut().window = size;
                                handle.flush();
                            }
                        }
                    }),
            );
        // Back to front: the newest is drawn last (z-index 100 − index).
        let mut order: Vec<&Item> = r.items.iter().collect();
        order.sort_by(|a, b| b.place.index.total_cmp(&a.place.index));
        for item in order {
            let css = &item.css;
            let (h, scale) = (css.height.value(), css.scale.value());
            let y = match r.side {
                ToastSide::Top => top + css.y.value(),
                ToastSide::Bottom => r.window.1 - r.offset + css.y.value() - h,
            };
            root = root.child(
                ToastView {
                    data: item.toast.clone(),
                    left: left + css.x.value(),
                    top: y,
                    width,
                    height: h,
                    scale,
                    opacity: css.opacity.value(),
                    content: css.content.value(),
                    corner: if item.gone.is_some() || (item.index != 0 && !open) { 0. } else { css.corner.value() },
                    tint: self.tint,
                    blur: self.blur,
                    render: self.render.clone(),
                    age: item.age,
                }
                .into_element(),
            );
        }
        if r.header_kept() && count > 0 {
            let fade = r.head_fade.value();
            let lift = match r.side {
                ToastSide::Top => top + if fade < 1. { r.head_y.value() } else { 0. },
                ToastSide::Bottom => {
                    let headed = r.head() && r.staying() > 1;
                    let up = if headed { r.stack_height() + (r.staying() as f32 - 1.) * GAP + HEAD - ROW } else { r.held.0 + (r.held.1 - 1.) * GAP + HEAD - ROW };
                    r.window.1 - r.offset - ROW - up + if headed { 0. } else { 8. * (1. - fade) }
                }
            };
            root = root.child(
                ToastHead {
                    left,
                    top: lift,
                    width,
                    fade,
                    shown: r.head() && r.staying() > 1,
                    side: r.side,
                    title: self.title.clone(),
                    less: if self.expanded { None } else { Some(self.less.clone()) },
                    clear: self.clear.clone(),
                    clearing: r.clearing,
                    blur: self.blur,
                    window_width: r.window.0,
                }
                .into_element(),
            );
        }
        root
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/* ── One toast ───────────────────────────────────────────────────────────── */

#[derive(Clone)]
struct ToastView {
    data: ToastData,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    scale: f32,
    opacity: f32,
    content: f32,
    corner: f32,
    tint: f32,
    blur: f32,
    render: Option<Render>,
    age: f32,
}

impl PartialEq for ToastView {
    fn eq(&self, _: &Self) -> bool {
        // Moved by the region every frame it moves.
        false
    }
}

impl Component for ToastView {
    fn render(&self) -> impl IntoElement {
        let handle = consume_context::<Handle>();
        let id = self.data.id;
        let glass = use_glass_layer(GlassLayer::new().tint(self.tint).blur(self.blur).swell(false).optics(optics()));
        let (icon, children) = match &self.render {
            Some(f) => {
                let t = f(&self.data);
                (t.icon, t.elements)
            }
            None => (None, default_content(&self.data)),
        };
        let icon = match icon {
            None => type_icon(self.data.ty, self.age),
            Some(i) => i,
        };
        // What the toast says: measured at its natural height, centred in the toast's own.
        let content = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(12.)
            // `py-3 pr-3 pl-4`, inside the toast's 1 px border (its look before the glass draws, kept in the layout).
            .padding((13., 13., 13., 17.))
            .font_size(14.)
            .maybe_child(icon)
            .children(children)
            .on_sized({
                let handle = handle.clone();
                move |e: Event<SizedEventData>| {
                    let h = e.area.height();
                    let mut r = handle.region.borrow_mut();
                    let Some(item) = r.items.iter_mut().find(|i| i.toast.id == id && !i.leaving && i.height != Some(h)) else { return };
                    item.height = Some(h);
                    {
                        r.layout();
                        drop(r);
                        handle.flush();
                    }
                }
            });
        let host = rect()
            .width(Size::px(self.width))
            .height(Size::px(self.height.max(0.)))
            .corner_radius(22.)
            .overflow(Overflow::Clip)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .main_align(Alignment::center())
                    .opacity(self.content)
                    .child(content),
            );
        let on_down = {
            let handle = handle.clone();
            let dismissible = self.data.dismissible;
            move |e: Event<PointerEventData>| {
                let at = e.global_location();
                let mut r = handle.region.borrow_mut();
                r.down = (at.x as f32, at.y as f32);
                r.moved = 0.;
                if dismissible && e.is_primary() {
                    r.drag = Some(Drag { id, start: (at.x as f32, at.y as f32), samples: vec![(at.x as f32, at.y as f32, Instant::now())], axis: None, refused: false, moved: 0. });
                }
            }
        };
        let on_move = {
            let handle = handle.clone();
            move |e: Event<PointerEventData>| {
                let at = e.global_location();
                let mut r = handle.region.borrow_mut();
                let dirs = directions(r.side, r.align);
                let down = r.down;
                r.moved = r.moved.max((at.x as f32 - down.0).hypot(at.y as f32 - down.1));
                let Some(d) = r.drag.as_mut().filter(|d| d.id == id) else { return };
                let (x, y) = (at.x as f32 - d.start.0, at.y as f32 - d.start.1);
                d.moved = d.moved.max(x.hypot(y));
                if d.refused {
                    return;
                }
                if d.axis.is_none() {
                    match swipe_axis(x, y, &dirs) {
                        None => return,
                        Some(None) => {
                            d.refused = true;
                            return;
                        }
                        Some(Some(axis)) => {
                            d.axis = Some(axis);
                            if let Some(i) = r.items.iter_mut().find(|i| i.toast.id == id) {
                                i.swiping = true;
                            }
                            r.pause("swipe");
                        }
                    }
                }
                let Some(d) = r.drag.as_mut() else { return };
                d.samples.push((at.x as f32, at.y as f32, Instant::now()));
                if d.samples.len() > 2 {
                    d.samples.remove(0);
                }
                let offset = swipe_offset(x, y, d.axis.unwrap_or(true), &dirs);
                if let Some(i) = r.items.iter_mut().find(|i| i.toast.id == id) {
                    i.swipe = offset;
                }
                drop(r);
                e.prevent_default();
                handle.flush();
            }
        };
        let on_up = {
            let handle = handle.clone();
            move |e: Event<PointerEventData>| {
                let at = e.global_location();
                let mut r = handle.region.borrow_mut();
                let Some(d) = r.drag.take_if(|d| d.id == id) else { return };
                let Some(axis) = d.axis else { return };
                let dirs = directions(r.side, r.align);
                let (x, y) = (at.x as f32 - d.start.0, at.y as f32 - d.start.1);
                let (vx, vy) = match (d.samples.first(), d.samples.get(1)) {
                    (Some(a), Some(b)) => {
                        let ms = (b.2.duration_since(a.2).as_secs_f32() * 1000.).max(1.);
                        ((b.0 - a.0) / ms, (b.1 - a.1) / ms)
                    }
                    _ => (0., 0.),
                };
                let dir = swipe_outcome(if axis { x } else { 0. }, if axis { 0. } else { y }, vx, vy, &dirs);
                r.resume("swipe");
                if let Some(i) = r.items.iter_mut().find(|i| i.toast.id == id) {
                    i.swiping = false;
                    match dir {
                        Some(dir) => i.swiped = Some(dir),
                        None => i.swipe = (0., 0.),
                    }
                }
                if dir.is_some() {
                    r.to_close.push(id);
                }
                drop(r);
                handle.flush();
            }
        };
        // A press on the pile opens it: on a toast, not on one of its buttons, not at the end of a swipe.
        let on_press = {
            let handle = handle.clone();
            move |_: Event<PressEventData>| {
                let mut r = handle.region.borrow_mut();
                if r.open() || r.count() < 2 {
                    return;
                }
                if r.moved > 6. {
                    return;
                }
                r.listed = true;
                r.layout();
                drop(r);
                handle.flush();
            }
        };
        let corner = self.corner;
        let close = {
            let handle = handle.clone();
            move |e: Event<PressEventData>| {
                e.stop_propagation();
                handle.close(id);
            }
        };
        rect()
            .position(Position::new_global().left(self.left).top(self.top))
            .width(Size::px(self.width))
            .height(Size::px(self.height.max(0.)))
            .scale((self.scale, self.scale))
            .transform_origin(TransformOrigin { x: OriginValue::Fraction(0.5), y: OriginValue::Fraction(1.) })
            .opacity(self.opacity.clamp(0., 1.))
            .on_pointer_down(on_down)
            .on_capture_global_pointer_move(on_move)
            .on_global_pointer_up(on_up)
            .on_press(on_press)
            // A soft shadow under the glass: the toast stands off the page.
            .child(rect().position(Position::new_absolute()).width(Size::px(self.width)).height(Size::px(self.height.max(0.))).corner_radius(22.).shadow(Shadow::new().y(10.).blur(30.).color(Color::from_argb(26, 0, 0, 0))))
            .child(glass.wrap(host))
            .maybe(corner > 0.001, |el| {
                el.child(
                    rect()
                        .position(Position::new_absolute().left(-6.).top(-6.))
                        .width(Size::px(22.))
                        .height(Size::px(22.))
                        .corner_radius(11.)
                        .center()
                        .opacity(corner)
                        .background((38, 38, 38))
                        .shadow(Shadow::new().spread(0.5).color(Color::from_argb(51, 255, 255, 255)))
                        .shadow(Shadow::new().y(2.).blur(6.).color(Color::from_argb(77, 0, 0, 0)))
                        .cursor(CursorIcon::Pointer)
                        .a11y_role(AccessibilityRole::Button)
                        .a11y_alt("Close")
                        .on_press(close)
                        .child(StrokeIcon::new(&["M6 6l12 12M18 6L6 18"], 10., 2.75).color((212, 212, 212))),
                )
            })
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::U64(self.data.id)
    }
}

fn directions(side: ToastSide, align: ToastAlign) -> Vec<Swipe> {
    let mut d = vec![if side == ToastSide::Top { Swipe::Up } else { Swipe::Down }];
    match align {
        ToastAlign::End => d.push(Swipe::Right),
        ToastAlign::Start => d.push(Swipe::Left),
        ToastAlign::Center => {}
    }
    d
}

/// The toast's parts: the title (14 px semibold), the description (70%), and the action.
fn default_content(t: &ToastData) -> Vec<Element> {
    let mut out = vec![
        rect()
            .width(Size::flex(1.))
            .spacing(2.)
            .padding((2., 0.))
            .child(GlassToastTitle::new(t))
            .child(GlassToastDescription::new(t))
            .into_element(),
    ];
    if let Some(c) = &t.cancel {
        out.push(GlassToastClose::new(t, c.label.clone(), c.on.clone()).into_element());
    }
    out.push(GlassToastAction::new(t).into_element());
    out
}

/// The toast's title (its `title`).
#[derive(Clone, PartialEq)]
pub struct GlassToastTitle(Option<String>);
impl GlassToastTitle {
    pub fn new(t: &ToastData) -> Self {
        Self(t.title.clone())
    }
}
impl Component for GlassToastTitle {
    fn render(&self) -> impl IntoElement {
        // `leading-snug`: 1.375 × 14 px.
        rect().maybe(self.0.is_some(), |el| el.child(label().text(self.0.clone().unwrap_or_default()).font_weight(FontWeight::SEMI_BOLD).line_height(1.375)))
    }
}

/// More detail under the title (its `description`), at 70%.
#[derive(Clone, PartialEq)]
pub struct GlassToastDescription(Option<String>);
impl GlassToastDescription {
    pub fn new(t: &ToastData) -> Self {
        Self(t.description.clone())
    }
}
impl Component for GlassToastDescription {
    fn render(&self) -> impl IntoElement {
        rect().opacity(0.7).maybe(self.0.is_some(), |el| el.child(label().text(self.0.clone().unwrap_or_default()).line_height(1.375)))
    }
}

/// The toast's action (Undo): a soft pill in the toast's own tone. It runs, then closes the toast.
#[derive(Clone)]
pub struct GlassToastAction {
    id: u64,
    action: Option<ToastButton>,
}
impl PartialEq for GlassToastAction {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id && self.action.as_ref().map(|a| &a.label) == o.action.as_ref().map(|a| &a.label)
    }
}
impl GlassToastAction {
    pub fn new(t: &ToastData) -> Self {
        Self { id: t.id, action: t.action.clone() }
    }
}
impl Component for GlassToastAction {
    fn render(&self) -> impl IntoElement {
        let Some(action) = self.action.clone() else { return rect().into_element() };
        let handle = consume_context::<Handle>();
        let id = self.id;
        let mut hover = use_state(|| false);
        button(&action.label, if hover() { 38 } else { 26 }, 14., 1.)
            .on_pointer_enter(move |_| hover.set(true))
            .on_pointer_leave(move |_| hover.set(false))
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                if let Some(f) = &action.on {
                    f();
                }
                handle.close(id);
            })
            .into_element()
    }
}

/// A plain close button beside the action (Dismiss): its own action runs first.
#[derive(Clone)]
pub struct GlassToastClose {
    id: u64,
    label: String,
    on: Option<Rc<dyn Fn()>>,
}
impl PartialEq for GlassToastClose {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id && self.label == o.label
    }
}
impl GlassToastClose {
    pub fn new(t: &ToastData, label: impl Into<String>, on: Option<Rc<dyn Fn()>>) -> Self {
        Self { id: t.id, label: label.into(), on }
    }
}
impl Component for GlassToastClose {
    fn render(&self) -> impl IntoElement {
        let handle = consume_context::<Handle>();
        let (id, on) = (self.id, self.on.clone());
        let mut hover = use_state(|| false);
        // `-mx-1.5 px-2.5 opacity-70 hover:opacity-100`
        button(&self.label, 0, 10., if hover() { 1. } else { 0.7 })
            .margin((0., -6.))
            .on_pointer_enter(move |_| hover.set(true))
            .on_pointer_leave(move |_| hover.set(false))
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                if let Some(f) = &on {
                    f();
                }
                handle.close(id);
            })
            .into_element()
    }
}

/// BUTTON: 32 px tall, 13 px semibold, a pill (`bg-current/10`, `/15` under the pointer).
fn button(text: &str, fill: u8, pad: f32, opacity: f32) -> Rect {
    rect()
        .height(Size::px(32.))
        .padding((0., pad))
        .center()
        .corner_radius(16.)
        .background(Color::from_argb(fill, 255, 255, 255))
        .opacity(opacity)
        .font_size(13.)
        .font_weight(FontWeight::SEMI_BOLD)
        .cursor(CursorIcon::Pointer)
        .a11y_role(AccessibilityRole::Button)
        .child(label().text(text.to_string()).max_lines(1))
}

/// The icon of the toast's type (20 px). A plain toast has none.
fn type_icon(ty: ToastType, age: f32) -> Option<Element> {
    const CIRCLE: &str = "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0";
    let two = |faint: &'static [&'static str], alpha: u8, line: &'static [&'static str], drawn: f32, rotate: f32| {
        rect()
            .width(Size::px(20.))
            .height(Size::px(20.))
            .rotate(rotate)
            .child(rect().position(Position::new_absolute()).child(StrokeIcon::new(faint, 20., 2.).color(Color::from_argb(alpha, 255, 255, 255))))
            .child(rect().position(Position::new_absolute()).child(StrokeIcon::new(line, 20., 2.).color(Color::WHITE).drawn(drawn)))
            .into_element()
    };
    match ty {
        ToastType::Default => None,
        // `glass-draw`: dasharray 25 from offset 25, 0.42 s cubic-bezier(.65,0,.35,1), 0.12 s late; the check is 11.67 long.
        ToastType::Success => {
            let e = cubic_bezier(0.65, 0., 0.35, 1., ((age - 0.12) / 0.42).clamp(0., 1.));
            Some(two(&[CIRCLE], 89, &["M8 12.5l2.75 2.75L16 9.5"], (25. * e / 11.67).min(1.), 0.))
        }
        ToastType::Info => Some(two(&[CIRCLE], 89, &["M12 11v5.5M12 7.75v.01"], 1., 0.)),
        ToastType::Warning => Some(two(&["M12 4.5l8.5 14.5h-17z"], 89, &["M12 10.5v3.75M12 16.9v.01"], 1., 0.)),
        ToastType::Error => Some(two(&[CIRCLE], 89, &["M9 9l6 6M15 9l-6 6"], 1., 0.)),
        // `glass-spin`: a turn every 0.8 s.
        ToastType::Loading => Some(two(&[CIRCLE], 51, &["M21 12a9 9 0 0 0-9-9"], 1., (age / 0.8).fract() * 360.)),
    }
}

/* ── The list's header ───────────────────────────────────────────────────── */

#[derive(Clone, PartialEq)]
struct ToastHead {
    left: f32,
    top: f32,
    width: f32,
    fade: f32,
    shown: bool,
    side: ToastSide,
    title: Option<String>,
    less: Option<String>,
    clear: String,
    clearing: bool,
    blur: f32,
    window_width: f32,
}

impl Component for ToastHead {
    fn render(&self) -> impl IntoElement {
        let handle = consume_context::<Handle>();
        // How far the frost reaches past the row's sides, and how much of that is past the window (`cut`).
        let reach = HAZE.x.max(0.);
        let cut = ((reach - self.left).ceil().max(0.), (reach - (self.window_width - self.left - self.width)).ceil().max(0.));
        let haze = haze_layers(self.blur, cut);
        let chevron: &'static [&'static str] = if self.side == ToastSide::Top { &["M6 15l6-6 6 6"] } else { &["M6 9l6 6 6-6"] };
        let face = |paths: &'static [&'static str], word: &str, shown: bool| GlassReveal::new(StrokeIcon::new(paths, 12., 2.5).color(Color::WHITE), word.to_string(), shown);
        let clearing = self.clearing;
        let less = self.less.clone().map(|less| {
            let handle = handle.clone();
            GlassButton::new()
                .size(GlassButtonSize::Sm)
                .tint(1.)
                .pull(false)
                .on_press(move |_| {
                    handle.region.borrow_mut().listed = false;
                    handle.region.borrow_mut().layout();
                    handle.flush();
                })
                .child(face(chevron, &less, !clearing))
                .into_element()
        });
        let hover = |on: bool| {
            let handle = handle.clone();
            move |_: Event<PointerEventData>| {
                handle.region.borrow_mut().clearing = on;
                handle.flush();
            }
        };
        let clear = GlassButton::new()
            .size(GlassButtonSize::Sm)
            .tint(1.)
            .pull(false)
            .on_press({
                let handle = handle.clone();
                move |_| {
                    let t = handle.region.borrow().toaster.clone();
                    t.dismiss(None);
                }
            })
            .child(face(&["M6 6l12 12M18 6L6 18"], &self.clear, clearing));
        let row = rect()
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(8.)
            .padding((0., 6., 0., 16.))
            .width(Size::fill())
            .height(Size::fill())
            .opacity(self.fade)
            .child(rect().width(Size::flex(1.)).font_size(15.).font_weight(FontWeight::SEMI_BOLD).child(label().text(self.title.clone().unwrap_or_default()).max_lines(1)))
            .maybe_child(less)
            .child(rect().on_pointer_enter(hover(true)).on_pointer_leave(hover(false)).child(clear));
        rect()
            .position(Position::new_global().left(self.left).top(self.top))
            .width(Size::px(self.width))
            .height(Size::px(ROW))
            .interactive(self.shown)
            .child(
                rect()
                    .position(Position::new_absolute().left(cut.0 - reach).top(-HAZE.top))
                    .width(Size::px(self.width + 2. * reach - cut.0 - cut.1))
                    .height(Size::px(ROW + HAZE.top + HAZE.bottom))
                    .interactive(false)
                    .children(haze.into_iter().map(|(blur, l)| -> Element { HazeLayer { blur, mask: l, fade: self.fade, layout: fill() }.into() })),
            )
            .child(row)
    }
}

fn fill() -> LayoutData {
    freya::torin::node::Node { width: Size::fill(), height: Size::fill(), position: Position::new_absolute(), ..Default::default() }.into()
}

/// The ramps of one layer of the header's frost, in px from each edge: (in from the left, the right,
/// the top, the bottom) where it begins, and where it is whole.
type Ramps = [(f32, f32); 4];

/// `hazeLayers`: how blurred each layer is (px), and its mask.
fn haze_layers(blur: f32, cut: (f32, f32)) -> Vec<(f32, Ramps)> {
    let n = HAZE.layers.round().max(1.) as usize;
    let squares = (n * (n + 1) * (2 * n + 1)) as f32 / 6.;
    let most = (blur * HAZE.peak).max(0.);
    (0..n)
        .map(|i| {
            let at = |length: f32, step: usize, less: f32| ((length.max(0.) * step as f32) / n as f32 * 10.).round() / 10. - less;
            let ramps = [
                (at(HAZE.ramp_x, i, cut.0), at(HAZE.ramp_x, i + 1, cut.0)),
                (at(HAZE.ramp_x, i, cut.1), at(HAZE.ramp_x, i + 1, cut.1)),
                (at(HAZE.ramp_top, i, 0.), at(HAZE.ramp_top, i + 1, 0.)),
                (at(HAZE.ramp_bottom, i, 0.), at(HAZE.ramp_bottom, i + 1, 0.)),
            ];
            (((most * (i + 1) as f32) / squares.sqrt() * 100.).round() / 100., ramps)
        })
        .collect()
}

/// One layer of the header's frost: the page behind, blurred, through two gradient masks intersected.
#[derive(Clone, PartialEq)]
struct HazeLayer {
    blur: f32,
    mask: Ramps,
    fade: f32,
    layout: LayoutData,
}

impl From<HazeLayer> for Element {
    fn from(value: HazeLayer) -> Self {
        Element::Element { key: DiffKey::None, element: Rc::new(value), elements: vec![] }
    }
}

impl ElementExt for HazeLayer {
    fn changed(&self, other: &Rc<dyn ElementExt>) -> bool {
        (other.as_ref() as &dyn Any).downcast_ref::<Self>().is_none_or(|o| o != self)
    }

    fn diff(&self, other: &Rc<dyn ElementExt>) -> DiffModifies {
        match (other.as_ref() as &dyn Any).downcast_ref::<Self>() {
            Some(o) if o.layout == self.layout => DiffModifies::STYLE,
            _ => DiffModifies::all(),
        }
    }

    fn layout(&'_ self) -> std::borrow::Cow<'_, LayoutData> {
        std::borrow::Cow::Borrowed(&self.layout)
    }

    fn is_transparent(&self) -> bool {
        true
    }

    fn render(&self, ctx: RenderContext) {
        if self.fade <= 0. || self.blur <= 0. {
            return;
        }
        let s = ctx.scale_factor as f32;
        let a = ctx.layout_node.area;
        let bounds = sk::Rect::new(a.min_x(), a.min_y(), a.max_x(), a.max_y());
        let canvas = ctx.canvas;
        let Some(filter) = image_filters::blur((self.blur * s, self.blur * s), TileMode::Clamp, None, None) else { return };
        let saved = canvas.save();
        canvas.clip_rect(bounds, None, None);
        canvas.save_layer(&SaveLayerRec::default().bounds(&bounds).backdrop(&filter));
        // The masks: `linear-gradient`s from nothing to whole, across and down, kept where both are.
        let [l, r, t, b] = self.mask;
        let (w, h) = (a.width(), a.height());
        let ramp = |p0: sk::Point, p1: sk::Point, len: f32, (s0, s1): (f32, f32), (e0, e1): (f32, f32)| {
            let k = |v: f32| (v / len).clamp(0., 1.);
            let (clear, black) = (sk::Color4f::new(0., 0., 0., 0.), sk::Color4f::new(0., 0., 0., 1.));
            let colors = [clear, black, black, clear];
            let stops = [k(s0), k(s1).max(k(s0)), k(len - e1).max(k(s1)), k(len - e0).max(k(len - e1))];
            let g = gradient::Gradient::new(gradient::Colors::new(&colors, Some(&stops), TileMode::Clamp, None), gradient::Interpolation::default());
            gradient::shaders::linear_gradient((p0, p1), &g, None)
        };
        for shader in [
            ramp((a.min_x(), 0.).into(), (a.max_x(), 0.).into(), w, l, r),
            ramp((0., a.min_y()).into(), (0., a.max_y()).into(), h, t, b),
        ]
        .into_iter()
        .flatten()
        {
            let mut paint = Paint::default();
            paint.set_shader(shader);
            paint.set_blend_mode(BlendMode::DstIn);
            canvas.draw_rect(bounds, &paint);
        }
        // The layer's own fade (300 ms).
        let mut paint = Paint::default();
        paint.set_color(sk::Color::from_argb((self.fade.clamp(0., 1.) * 255.) as u8, 0, 0, 0));
        paint.set_blend_mode(BlendMode::DstIn);
        canvas.draw_rect(bounds, &paint);
        canvas.restore_to_count(saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_is_the_dialogs() {
        // omega 16, zeta 0.6: time = ln 500 / (0.6 × 16) = 0.6474 s; the curve peaks a little past 1.
        let (time, p) = spring_easing(ARRIVE);
        assert!((time - 0.6474).abs() < 1e-3, "{time}");
        assert_eq!(p[0], 0.);
        assert_eq!(p[24], 1.);
        // At t = time / 24: 1 − e^(−0.2589)(cos(0.3452) + 0.75 sin(0.3452)) = 1 − 0.7719 × 1.1949 = 0.0776.
        assert!((p[1] - 0.078).abs() < 1e-3, "{}", p[1]);
        assert!(p.iter().cloned().fold(0., f32::max) > 1.05);
    }

    #[test]
    fn a_swipe_is_read_as_ui_sdk_reads_it() {
        let dirs = [Swipe::Up, Swipe::Right];
        assert_eq!(swipe_axis(3., 4., &dirs), None);
        assert_eq!(swipe_axis(10., 2., &dirs), Some(Some(true)));
        assert_eq!(swipe_axis(-2., 10., &[Swipe::Left]), Some(None));
        // The wrong way, it resists: 4 ln(1 + 40 / 4) = 9.59.
        assert!((swipe_offset(-40., 0., true, &dirs).0 + 9.5916).abs() < 1e-3);
        assert_eq!(swipe_offset(40., 0., true, &dirs).0, 40.);
        assert_eq!(swipe_outcome(40., 0., 0., 0., &dirs), Some(Swipe::Right));
        assert_eq!(swipe_outcome(10., 0., 0.31, 0., &dirs), Some(Swipe::Right));
        assert_eq!(swipe_outcome(8., 0., 1., 0., &dirs), None);
        assert_eq!(swipe_outcome(0., -41., 0., 0., &dirs), Some(Swipe::Up));
    }

    #[test]
    fn the_haze_adds_up_to_the_peak() {
        // blur 10.25 × peak 2 = 20.5; 4 layers: each k × 20.5 / √30.
        let layers = haze_layers(10.25, (0., 0.));
        assert_eq!(layers.len(), 4);
        assert!((layers[0].0 - 3.74).abs() < 0.01);
        assert!((layers[3].0 - 14.97).abs() < 0.01);
        let sum: f32 = layers.iter().map(|l| l.0 * l.0).sum();
        assert!((sum.sqrt() - 20.5).abs() < 0.02);
        // The second layer begins 143 / 4 = 35.75 px in (35.8 written), whole at 71.5.
        assert_eq!(layers[1].1[0], (35.8, 71.5));
    }

    #[test]
    fn the_queue_completes_as_ui_sdk_does() {
        let q = Toaster::with_duration(8000.);
        let id = q.loading("Uploading");
        assert!(q.toasts()[0].duration.is_infinite());
        q.update(id, ToastOptions { ty: Some(ToastType::Success), ..ToastOptions::new("Done") });
        let t = &q.toasts()[0];
        // A new type forgets the old duration.
        assert_eq!((t.ty, t.duration, t.version), (ToastType::Success, 8000., 2));
        let second = q.show("Second");
        assert_eq!(q.toasts()[0].id, second);
        assert!(q.toasts()[0].order > q.toasts()[1].order);
        q.dismiss(None);
        assert!(q.toasts().is_empty());
    }

    #[test]
    fn a_tween_follows_css() {
        let mut t = Tween::at(0.);
        t.go(10., 0.45, 0.1, STACK);
        t.step(0.1);
        assert_eq!(t.value(), 0.);
        t.step(0.45);
        assert!((t.value() - 10.).abs() < 1e-4);
        assert!(!t.running());
    }
}
