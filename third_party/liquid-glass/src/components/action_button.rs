//! Merge: glass-action-button.tsx, line by line, on GlassLayer ([`use_glass_layer`]: the droplet,
//! hover, press, pull, nod and the success pulse).
//!
//!   idle      [ Deploy ]  ( → )      the arrow floats apart as a droplet
//!   pending   [ Deploying     ◌ ]    merged; a spinner turns where the arrow was
//!   success   [ Deployed      ✓ ]    still merged; a check draws itself in, and the glass
//!                                    swells, stretching the label with it
//!
//! `sweep` is for the one action that turns the whole page: the page leans in towards the button
//! while the action runs, and when it succeeds the wave crosses the screen with the next page
//! behind it (`sweep_page` of the sweep module, called from the button).
//!
//! Not literal: letters and icons come in without their CSS blur (Freya cannot blur text).

use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{
        Poll,
        Waker,
    },
};

use freya::prelude::*;

use crate::engine::{
    GlassDroplet,
    GlassLayer,
    GlassMaterial,
    MAX_GROW_PX,
    Sim,
    StrokeIcon,
    cubic_bezier,
    ease_kit,
    ease_strong,
    icons,
    lerp,
    use_glass_layer,
    use_sim,
};

use super::shared::key_of;
use crate::sweep::{
    Sweep,
    SweepFrom,
    SweepOptions,
    Work,
    follow_keep,
    sweep_from,
    sweep_page,
};

/// The page's turn on a success: `sweep_page`'s own options, with the action as its work
/// (glass-action-button.tsx `GlassActionSweep`).
#[derive(Clone)]
pub struct ActionSweep {
    /// Turns the page as the band leaves. Left out, the band crosses the page as it is.
    pub change: Option<Rc<dyn Fn()>>,
    /// Where the band comes from: a side of the screen, or `Center`, a ring out of the button.
    pub from: Option<SweepFrom>,
    /// Four colours of your own, from the back of the band's wake to its front.
    pub colors: Option<[Color; 4]>,
    /// Numbers of `SWEEP` for this button's turn alone.
    pub tune: Option<Sweep>,
}

impl ActionSweep {
    pub fn new() -> Self {
        Self { change: None, from: None, colors: None, tune: None }
    }
}

impl Default for ActionSweep {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for ActionSweep {
    fn eq(&self, o: &Self) -> bool {
        let change = match (&self.change, &o.change) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        change && self.from == o.from && self.colors == o.colors && self.tune.is_none() && o.tune.is_none()
    }
}

/// What the sweep keeps clear around the button: its box, and the most the glass swells past it
/// (MAX_GROW_PX) with its shadow. The web keeps the button on a layer above the band; natively it
/// is a hole in the band, so the hole must hold all of the glass.
fn kept(area: Area) -> Area {
    let reach = MAX_GROW_PX + 6.;
    area.inflate(reach, reach)
}

/// The action's result, awaited by both the button and the sweep (a JS promise has many readers;
/// a Rust future has one).
#[derive(Default)]
struct Slot {
    result: Option<Result<(), String>>,
    waiting: Vec<Waker>,
}

fn settled(slot: Rc<RefCell<Slot>>) -> impl Future<Output = Result<(), String>> {
    std::future::poll_fn(move |cx| {
        let mut s = slot.borrow_mut();
        match &s.result {
            Some(r) => Poll::Ready(r.clone()),
            None => {
                s.waiting.push(cx.waker().clone());
                Poll::Pending
            }
        }
    })
}

type Action = Rc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), String>>>>>;

/// glass-action-button.tsx
const LETTER: (f32, f32) = (0.25, 0.01); // duration, gap
const RISE: f32 = 0.25;
const CHECK: f32 = 0.54;
const SUCCESS_WAIT: f32 = 0.6;
const MERGED_SHIFT: f32 = 3.;
const SIZE_TIME: f32 = 0.3; // duration-300, ease-[cubic-bezier(.2,.8,.2,1)]

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ActionSize {
    Sm,
    Md,
    Lg,
}

/// `sizes` of glass-action-button.tsx: height, left padding, text size, icon size, apart, merged, cap.
struct Dims {
    h: f32,
    pl: f32,
    text: f32,
    icon: f32,
    apart: f32,
    merged: f32,
    cap: f32,
}

fn dims(size: ActionSize) -> Dims {
    match size {
        ActionSize::Sm => Dims { h: 32., pl: 16., text: 13., icon: 14., apart: 52., merged: 30., cap: 32. },
        ActionSize::Md => Dims { h: 40., pl: 20., text: 14., icon: 16., apart: 65., merged: 36., cap: 40. },
        ActionSize::Lg => Dims { h: 48., pl: 24., text: 15., icon: 18., apart: 78., merged: 42., cap: 48. },
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ActionState {
    Idle,
    Pending,
    Success,
}

#[derive(Clone)]
pub struct GlassActionButton {
    label: String,
    pending_label: Option<String>,
    success_label: Option<String>,
    error_label: Option<String>,
    on_action: Action,
    on_error: Option<EventHandler<String>>,
    reset_key: u64,
    size: ActionSize,
    /// `material="tinted"` with this colour (the host's background); `None` = clear glass.
    tinted: Option<Color>,
    /// Clear glass: how much tint covers the backdrop (0–1; GlassLayer's 0.6).
    tint: Option<f32>,
    color: Color,
    sweep: Option<ActionSweep>,
    key: DiffKey,
}

impl PartialEq for GlassActionButton {
    fn eq(&self, o: &Self) -> bool {
        self.label == o.label
            && self.pending_label == o.pending_label
            && self.success_label == o.success_label
            && self.error_label == o.error_label
            && Rc::ptr_eq(&self.on_action, &o.on_action)
            && self.on_error == o.on_error
            && self.reset_key == o.reset_key
            && self.size == o.size
            && self.tinted == o.tinted
            && self.tint == o.tint
            && self.color == o.color
            && self.sweep == o.sweep
            && self.key == o.key
    }
}

impl GlassActionButton {
    /// `on_action` runs on press; the button stays pending until its future settles.
    pub fn new<F>(label: impl Into<String>, on_action: impl Fn() -> F + 'static) -> Self
    where
        F: Future<Output = Result<(), String>> + 'static,
    {
        Self {
            label: label.into(),
            pending_label: None,
            success_label: None,
            error_label: None,
            on_action: Rc::new(move || Box::pin(on_action())),
            on_error: None,
            reset_key: 0,
            size: ActionSize::Md,
            tinted: None,
            tint: None,
            color: Color::WHITE,
            sweep: None,
            key: DiffKey::None,
        }
    }

    /// Turn the page on a success (see `ActionSweep`). Place one `SweepLayer` at the app's root.
    pub fn sweep(mut self, sweep: ActionSweep) -> Self {
        self.sweep = Some(sweep);
        self
    }

    pub fn pending_label(mut self, l: impl Into<String>) -> Self {
        self.pending_label = Some(l.into());
        self
    }

    pub fn success_label(mut self, l: impl Into<String>) -> Self {
        self.success_label = Some(l.into());
        self
    }

    pub fn error_label(mut self, l: impl Into<String>) -> Self {
        self.error_label = Some(l.into());
        self
    }

    pub fn on_error(mut self, f: impl Into<EventHandler<String>>) -> Self {
        self.on_error = Some(f.into());
        self
    }

    /// Change it to return to idle: the droplet splits off again.
    pub fn reset_key(mut self, key: u64) -> Self {
        self.reset_key = key;
        self
    }

    pub fn size(mut self, size: ActionSize) -> Self {
        self.size = size;
        self
    }

    /// Clear glass: how much tint covers the backdrop (0–1).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = Some(tint);
        self
    }

    /// `material="tinted"`, painted in `background`.
    pub fn tinted(mut self, background: impl Into<Color>) -> Self {
        self.tinted = Some(background.into());
        self
    }

    /// Text and icon colour.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }
}

impl KeyExt for GlassActionButton {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// A CSS transition between two values.
#[derive(Clone, Copy, Default)]
struct Tween {
    from: f32,
    to: f32,
    t: f32,
}

impl Tween {
    fn at(v: f32) -> Self {
        Self { from: v, to: v, t: SIZE_TIME }
    }
    fn value(&self) -> f32 {
        lerp(self.from, self.to, ease_kit(self.t / SIZE_TIME))
    }
    fn go(&mut self, to: f32) {
        if to != self.to {
            self.from = self.value();
            self.to = to;
            self.t = 0.;
        }
    }
    fn step(&mut self, dt: f32) -> bool {
        self.t = (self.t + dt).min(SIZE_TIME);
        self.t < SIZE_TIME
    }
}

/// The button's own CSS, stepped per frame: the label's width and the spacer (transitions), the
/// entrances of a label and an icon that changed, and the spinner's turn.
struct Css {
    label_w: Tween,
    spacer: Tween,
    /// Seconds since the label and the icon last changed (their entrances), and the spinner's turn.
    since: f32,
    spin: f32,
    spinning: bool,
    state: ActionState,
}

fn step_css(l: &mut Css, dt: f32) -> bool {
    let f = l.label_w.step(dt);
    let s = l.spacer.step(dt);
    l.since += dt;
    if l.spinning {
        l.spin = (l.spin + dt / 0.8 * 360.) % 360.;
    }
    // Entrances last at most the check's 0.54 s and a word's letters.
    let entering = l.since < 2.;
    f || s || entering || l.spinning
}

impl Component for GlassActionButton {
    fn render(&self) -> impl IntoElement {
        let dm = dims(self.size);
        let mut state = use_state(|| ActionState::Idle);
        let mut failed = use_state(|| false);
        let mut touched = use_state(|| false);
        let mut run_id = use_state(|| 0u64);
        let mut last_key = use_state(|| self.reset_key);
        let mut host = use_state(Area::default);
        // Counts the successes: each one makes the glass swell once (GlassLayer's `pulse`).
        let mut landed = use_state(|| 0u64);
        let sim: Sim<Css> = use_sim(
            || Css { label_w: Tween::at(0.), spacer: Tween::at(0.), since: 10., spin: 0., spinning: false, state: ActionState::Idle },
            step_css,
        );
        let mut css = sim.state;

        // A new `reset_key` returns to idle from wherever the button is; a running action's result is dropped.
        if *last_key.peek() != self.reset_key {
            last_key.set(self.reset_key);
            *run_id.write() += 1;
            state.set(ActionState::Idle);
            failed.set(false);
        }

        let st = state();
        let label = match st {
            ActionState::Pending => self.pending_label.clone().unwrap_or_else(|| self.label.clone()),
            ActionState::Success => self.success_label.clone().unwrap_or_else(|| self.label.clone()),
            ActionState::Idle if failed() => self.error_label.clone().unwrap_or_else(|| self.label.clone()),
            ActionState::Idle => self.label.clone(),
        };

        // The state drives the spacer and the spinner; a change starts the entrances.
        {
            let c = css.peek();
            let spacer_to = if st == ActionState::Idle { dm.apart - dm.merged } else { 0. };
            let changed = c.state != st || c.spacer.to != spacer_to;
            drop(c);
            if changed {
                let mut c = css.write();
                if c.state != st {
                    c.since = 0.;
                }
                c.state = st;
                c.spinning = st == ActionState::Pending;
                c.spacer.go(spacer_to);
                drop(c);
                sim.wake();
            }
        }

        // How long the success swell holds: the label's entrance (the check's, if longer), then the wait.
        let letters = label.chars().count();
        let entrance = if !touched() { 0. } else { LETTER.0 + LETTER.1 * letters.saturating_sub(1) as f32 };
        let swollen = entrance.max(if touched() { CHECK } else { 0. }) + SUCCESS_WAIT;
        let _ = RISE; // a label in one piece; ours is always text

        let mut glass = GlassLayer::new()
            .material(if self.tinted.is_some() { GlassMaterial::Tinted } else { GlassMaterial::Clear })
            .droplet(if st == ActionState::Idle { GlassDroplet::Apart } else { GlassDroplet::Merged })
            .pulse(landed())
            .pulse_hold(swollen);
        if let Some(t) = self.tint {
            glass = glass.tint(t);
        }
        let layer = use_glass_layer(glass);
        // --glass-bend: the content stretches with the glass while the pulse lasts. (The host
        // itself is scaled by the layer.)
        let host_scale = layer.bend();
        let w = host.read().width();
        let c = css.read();
        let since = c.since;
        let spin = c.spin;
        let label_w = c.label_w.value();
        let spacer_w = c.spacer.value();
        drop(c);

        // Letter by letter: each letter takes 0.25 s on a strong ease-out, 0.01 s after the one before.
        let letter_els = label.chars().enumerate().map(|(i, ch)| {
            let q = if touched() { ease_strong(((since - i as f32 * LETTER.1) / LETTER.0).clamp(0., 1.)) } else { 1. };
            // from { opacity: 0; filter: brightness(0) }
            let c = self.color;
            let dark = |v: u8| (v as f32 * q) as u8;
            rect()
                .opacity(q)
                .color(Color::from_argb(c.a(), dark(c.r()), dark(c.g()), dark(c.b())))
                .child(ch.to_string())
                .into()
        });

        // The icon: arrow, spinner or check, rising in (glass-in: 0.25 s, 4 px, opacity) once touched.
        let rise = if touched() { ease_strong((since / RISE).clamp(0., 1.)) } else { 1. };
        let icon = match st {
            ActionState::Pending => StrokeIcon::new(icons::SPINNER, dm.icon, 2.5).color(self.color).rotate(spin),
            ActionState::Success => {
                let drawn = cubic_bezier(0.65, 0., 0.35, 1., ((since - 0.12) / 0.42).clamp(0., 1.));
                StrokeIcon::new(icons::CHECK, dm.icon, 2.5).color(self.color).drawn(if touched() { drawn } else { 1. })
            }
            ActionState::Idle => StrokeIcon::new(icons::ARROW, dm.icon, 2.).color(self.color),
        };

        let on_action = self.on_action.clone();
        let on_error = self.on_error.clone();
        let turn = self.sweep.clone();
        let clear = self.tinted.is_none();
        let following = self.sweep.is_some();

        let mut root = rect()
                .horizontal()
                .height(Size::px(dm.h))
                .padding((0., dm.merged, 0., dm.pl))
                .corner_radius(999.)
                .cross_align(Alignment::center())
                .font_size(dm.text)
                .font_weight(FontWeight::SEMI_BOLD)
                .color(self.color)
                .cursor(if st == ActionState::Idle { CursorIcon::Pointer } else { CursorIcon::Default })
                .a11y_role(AccessibilityRole::Button)
                .a11y_focusable(true)
                .on_sized(move |e: Event<SizedEventData>| {
                    host.set_if_modified(e.area);
                    // A label that changes size moves the button: the page's lean follows it.
                    if following {
                        follow_keep(kept(e.area));
                    }
                })
                .on_press({
                    move |_| {
                        if *state.peek() != ActionState::Idle {
                            return;
                        }
                        *run_id.write() += 1;
                        let id = *run_id.peek();
                        touched.set(true);
                        failed.set(false);
                        state.set(ActionState::Pending);
                        let work = on_action();
                        let current = move || *run_id.peek() == id;
                        let mut land = {
                            move || {
                                if !current() {
                                    return;
                                }
                                state.set(ActionState::Success);
                                // The pulse: the glass swells once, held until the label is in.
                                *landed.write() += 1;
                            }
                        };
                        let mut fail = {
                            let on_error = on_error.clone();
                            move |error: String| {
                                if current() {
                                    state.set(ActionState::Idle);
                                    failed.set(true);
                                }
                                if let Some(f) = &on_error {
                                    f.call(error);
                                }
                            }
                        };
                        // The action runs once; the button and the sweep both wait on its result.
                        let slot = Rc::new(RefCell::new(Slot::default()));
                        spawn({
                            let slot = slot.clone();
                            async move {
                                let result = work.await;
                                let mut s = slot.borrow_mut();
                                s.result = Some(result);
                                for w in s.waiting.drain(..) {
                                    w.wake();
                                }
                            }
                        });
                        let Some(turn) = turn.clone() else {
                            spawn(async move {
                                match settled(slot).await {
                                    Ok(()) => land(),
                                    Err(e) => fail(e),
                                }
                            });
                            return;
                        };
                        // The page turns on the success: it lands inside the sweep's change, with the
                        // caller's own, so that it is behind the band and not ahead of it.
                        let change: Rc<RefCell<Option<Box<dyn FnOnce()>>>> = Rc::new(RefCell::new(Some(Box::new(move || {
                            land();
                            if let Some(c) = &turn.change {
                                c();
                            }
                        }))));
                        let mut from = sweep_from(kept(*host.peek()), turn.from.unwrap_or(crate::sweep::SWEEP.from));
                        // Clear glass shows the page, so the ring crosses it as it crosses the page.
                        if clear {
                            from.under = None;
                        }
                        let played = sweep_page(SweepOptions {
                            at: from,
                            colors: turn.colors,
                            tune: turn.tune,
                            work: Work::until({
                                let slot = slot.clone();
                                async move { settled(slot).await.is_ok() }
                            }),
                            change: Some(Box::new({
                                let change = change.clone();
                                move || {
                                    if let Some(c) = change.borrow_mut().take() {
                                        c();
                                    }
                                }
                            })),
                        });
                        // A failed action lets the page go by itself (the sweep does that); the button
                        // is told here. No sweep could play: the button behaves as it does without one.
                        spawn(async move {
                            match settled(slot).await {
                                Ok(()) if !played => {
                                    if let Some(c) = change.borrow_mut().take() {
                                        c();
                                    }
                                }
                                Ok(()) => {}
                                Err(e) => fail(e),
                            }
                        });
                    }
                })
                // The label's box springs to the width of the new text; the sizer measures it.
                .child(
                    rect()
                        .width(Size::px(label_w.max(0.)))
                        .height(Size::px(dm.h))
                        .main_align(Alignment::center())
                        .overflow(Overflow::Clip)
                        .scale(host_scale)
                        .child(
                            // The sizer: the label alone, in a box far wider than any label, so it
                            // measures the text's own width (a sizer inside the box it sizes would
                            // wrap to it and shrink it, frame after frame).
                            rect()
                                .position(Position::new_absolute().top(-20000.))
                                .width(Size::px(4000.))
                                .opacity(0.)
                                .interactive(Interactive::No)
                                .child(freya::prelude::label().text(label.clone()).max_lines(1).on_sized({
                                    let sim = sim.clone();
                                    move |e: Event<SizedEventData>| {
                                        let nw = e.area.width();
                                        if css.peek().label_w.to == nw {
                                            return;
                                        }
                                        let first = css.peek().label_w.to == 0.;
                                        let mut c = css.write();
                                        if first {
                                            c.label_w = Tween::at(nw);
                                        } else {
                                            c.label_w.go(nw);
                                        }
                                        drop(c);
                                        sim.wake();
                                    }
                                })),
                        )
                        .child(rect().horizontal().children(letter_els.collect::<Vec<Element>>())),
                )
                .child(rect().width(Size::px(spacer_w.max(0.))).height(Size::px(1.)))
                // The droplet's icon: at the end, as big as the button, 3 px in once merged.
                .child(
                    rect()
                        .position(
                            Position::new_absolute()
                                .left(w - dm.pl - dm.cap - if st == ActionState::Idle { 0. } else { MERGED_SHIFT })
                                .top(0.),
                        )
                        .width(Size::px(dm.cap))
                        .height(Size::px(dm.h))
                        .center()
                        .scale(host_scale)
                        .child(rect().opacity(rise).offset_y(4. * (1. - rise)).child(icon)),
                );
        // Tinted glass takes the host's own background colour.
        if let Some(bg) = self.tinted {
            root = root.background(bg);
        }
        layer.wrap(root)
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
