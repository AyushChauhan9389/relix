//! Rise: glass-dialog.tsx. A pane of glass that rises over the whole page. The page dims and waits
//! behind it; the pane comes up in the middle of the screen, a little past its size, then settled,
//! in Card's glass frosted further, and bends the page it covers. Closing lets it sink back, faster
//! than it came. Inside, it is laid out as Apple's alerts are (Human Interface Guidelines, Alerts).
//!
//!   GlassDialog::new(open)
//!       .child(GlassDialog::title("Rename Board"))
//!       .child(GlassDialog::description("Everyone on the team will see the new name."))
//!       .child(GlassDialog::footer([GlassDialogClose::new("Cancel"), GlassDialogClose::new("Save").solid()]))

use freya::prelude::*;

use super::{popup::surface_card, shared::key_of};
use crate::engine::{ease_out, ease_strong, lerp, use_sim};

/// How dark the page goes behind the dialog (0–1).
const DIM: f32 = 0.3;
/// The pane's glass: a 60% tint (black on a dark page) and a 10.25 px frost (PANE, PANE_DARK: the
/// same values as GlassPopup's surfaces, `surface_card`).
const TINT: f32 = 0.6;
const BLUR: f32 = 10.25;
/// The pane's way in: up from 92% on a spring (omega 16, zeta 0.6, sampled over 0.6 s), as CSS
/// `linear(…)` writes it, while it fades up in 0.2 s (`ease-out`).
const RISE: [f32; 21] = [
    0., 0.094, 0.303, 0.54, 0.752, 0.914, 1.02, 1.076, 1.094, 1.089, 1.07, 1.048, 1.027, 1.011, 1., 0.993, 0.991, 0.991, 0.993, 0.995, 1.,
];
const RISE_TIME: f32 = 0.6;
const FADE_IN: f32 = 0.2;
/// Out: it sinks to 97% and goes, in a quarter of the time (`cubic-bezier(0.23, 1, 0.32, 1)`).
const SINK: f32 = 0.15;
/// The pane's layout, measured on Apple's alert: the title and message 22 px in from the edge,
/// the buttons 14 px (the footer reaches 8 px further out), 48 px tall capsules 10 px apart, and
/// corners of 14 + 24 = 38 px. An alert is 20rem wide, a dialog 28rem.
const RADIUS: f32 = 38.;
const PADDING: (f32, f32, f32, f32) = (23., 22., 14., 22.);
const WIDTH_DIALOG: f32 = 448.;
const WIDTH_ALERT: f32 = 320.;
/// Apple's system colours (iOS 26), dark: systemBlue for the main action, systemRed for a destructive answer.
const BLUE: (u8, u8, u8) = (0, 145, 255);
const RED: (u8, u8, u8) = (255, 66, 69);

/// CSS `linear(…)`: the points evenly spaced over the way.
fn rise(t: f32) -> f32 {
    let x = t.clamp(0., 1.) * (RISE.len() - 1) as f32;
    let i = (x.floor() as usize).min(RISE.len() - 2);
    lerp(RISE[i], RISE[i + 1], x - i as f32)
}

/// The pane's way in and out: its scale, its opacity, and the dim's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Motion {
    pub mounted: bool,
    /// Seconds since it was opened; and since it began to close, with where it closed from.
    pub t: f32,
    pub closing: Option<(f32, f32, f32, f32)>,
}

impl Motion {
    pub fn open(&mut self) {
        // shortcut: opened again while it sinks, it rises from 92% again (CSS would carry on from
        // where the pane is); this is the rare case, and it is over in 0.15 s.
        self.mounted = true;
        self.t = 0.;
        self.closing = None;
    }

    pub fn close(&mut self) {
        if self.mounted && self.closing.is_none() {
            let (s, o, d) = self.values();
            self.closing = Some((0., s, o, d));
        }
    }

    /// Scale, opacity, dim (0–1).
    pub fn values(&self) -> (f32, f32, f32) {
        match self.closing {
            Some((c, s, o, d)) => {
                let k = ease_strong(c / SINK);
                (lerp(s, 0.97, k), lerp(o, 0., k), lerp(d, 0., ease_out(c / SINK)))
            }
            None => (0.92 + 0.08 * rise(self.t / RISE_TIME), ease_out(self.t / FADE_IN), ease_out(self.t / FADE_IN)),
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !self.mounted {
            return false;
        }
        if let Some(c) = self.closing.as_mut() {
            c.0 += dt;
            if c.0 >= SINK {
                self.mounted = false;
                self.closing = None;
                return false;
            }
            return true;
        }
        self.t += dt;
        self.t < RISE_TIME
    }
}

/// What a Close part reaches its dialog by.
#[derive(Clone, Copy)]
struct DialogCtx {
    open: State<bool>,
}

/// A pane of glass over the page, shown while `open` is true.
#[derive(Clone, PartialEq)]
pub struct GlassDialog {
    open: State<bool>,
    elements: Vec<Element>,
    width: Option<f32>,
    alert: bool,
    inline: bool,
    dim: f32,
    tint: f32,
    blur: f32,
    key: DiffKey,
}

impl GlassDialog {
    pub fn new(open: State<bool>) -> Self {
        Self { open, elements: vec![], width: None, alert: false, inline: false, dim: DIM, tint: TINT, blur: BLUR, key: DiffKey::None }
    }

    /// The pane's width (default 28rem, 20rem for an alert; never wider than its frame less 2rem).
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// An alert dialog, for a question that must be answered: a press outside does not close it,
    /// and the pane is narrower.
    pub fn alert(mut self) -> Self {
        self.alert = true;
        self
    }

    /// Keep the dialog and its dim inside its parent (an app preview) instead of over the window.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// How dark the page goes behind it, 0–1 (default 0.3).
    pub fn dim(mut self, dim: f32) -> Self {
        self.dim = dim;
        self
    }

    /// The pane's glass: how much tint covers the page (default 0.6), and its frost in px (default 10.25).
    pub fn glass(mut self, tint: f32, blur: f32) -> Self {
        self.tint = tint;
        self.blur = blur;
        self
    }

    /// GlassDialogTitle: what happened, in two lines at most (`text-[17px] leading-[22px] font-semibold`).
    pub fn title(text: impl Into<String>) -> Element {
        paragraph().width(Size::fill()).font_size(17.).line_height(22. / 17.).font_weight(FontWeight::SEMI_BOLD).span(text.into()).into()
    }

    /// GlassDialogDescription: what the title cannot (`-mt-2.5 text-[15px] leading-5 opacity-70`).
    pub fn description(text: impl Into<String>) -> Element {
        rect()
            .width(Size::fill())
            .margin((-10., 0., 0., 0.))
            .opacity(0.7)
            .child(paragraph().width(Size::fill()).font_size(15.).line_height(20. / 15.).span(text.into()))
            .into()
    }

    /// GlassDialogIcon: an icon over the title, at its leading edge (`-mb-1 size-12 rounded-full bg-current/8`, the icon 24 px).
    pub fn icon(icon: impl Into<Element>) -> Element {
        rect()
            .width(Size::px(48.))
            .height(Size::px(48.))
            .margin((0., 0., -4., 0.))
            .corner_radius(999.)
            .background((255, 255, 255, 20))
            .center()
            .child(icon)
            .into()
    }

    /// GlassDialogFooter: the answers, Cancel first, the main action last. One or two sit side by
    /// side, one width each, the main one trailing; three stack, the main one on top and Cancel at
    /// the bottom (`stack` forces either).
    pub fn footer(buttons: impl IntoIterator<Item = GlassDialogClose>) -> Element {
        let buttons: Vec<GlassDialogClose> = buttons.into_iter().collect();
        Self::footer_stacked(buttons.len() > 2, buttons)
    }

    pub fn footer_stacked(stack: bool, buttons: impl IntoIterator<Item = GlassDialogClose>) -> Element {
        // shortcut: two answers that do not fit side by side wrap on the web (the first to the bottom
        // line); here they stay side by side. Pass `stack: true` for answers that long.
        let mut buttons: Vec<Element> = buttons.into_iter().map(|b| b.into()).collect();
        let row = if stack {
            buttons.reverse();
            rect().spacing(10.).children(buttons.into_iter().map(|b| rect().width(Size::fill()).child(b).into()).collect::<Vec<Element>>())
        } else {
            rect()
                .horizontal()
                .spacing(10.)
                .content(Content::flex())
                .children(buttons.into_iter().map(|b| rect().width(Size::flex(1.)).child(b).into()).collect::<Vec<Element>>())
        };
        // `-mx-2 mt-2.5`.
        row.width(Size::func(|ctx| Some(ctx.parent + 16.))).margin((10., 0., 0., -8.)).into()
    }
}

impl ChildrenExt for GlassDialog {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.elements
    }
}

impl KeyExt for GlassDialog {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassDialog {
    fn render(&self) -> impl IntoElement {
        let mut open = self.open;
        use_provide_context(|| DialogCtx { open });
        let sim = use_sim(Motion::default, |m: &mut Motion, dt| m.step(dt));
        let mut size = use_state(|| (0f32, 0f32));

        // Open or shut from outside (the trigger, a controller): the pane rises or sinks.
        let is_open = open();
        let m = *sim.state.peek();
        if is_open && (!m.mounted || m.closing.is_some()) {
            let mut st = sim.state;
            st.write().open();
            sim.wake();
        } else if !is_open && m.mounted && m.closing.is_none() {
            let mut st = sim.state;
            st.write().close();
            sim.wake();
        }
        let m = sim.state.read();
        if !m.mounted {
            return rect().into_element();
        }
        let (scale, opacity, dim) = m.values();
        drop(m);

        let (w, h) = size();
        let width = self.width.unwrap_or(if self.alert { WIDTH_ALERT } else { WIDTH_DIALOG });
        // The pane's glass, as large as the pane is on its way (it grows about its own middle).
        let mut lens = surface_card(w.max(1.), h.max(1.), RADIUS);
        lens.hx *= scale;
        lens.hy *= scale;
        lens.radius *= scale;
        if let Some(r) = lens.refraction.as_mut() {
            r.frost = self.tint;
            r.blur = Some(self.blur);
        }
        let (sw, sh) = (w * scale, h * scale);
        let around = |ox: f32| Position::new_absolute().left((w - sw) / 2. - PADDING.3 + ox).top((h - sh) / 2. - PADDING.0);
        // The dim: everything but the pane (the glass pictures the page as it is, not its dim), and
        // a deeper shadow than a card's under the pane (`0 28px 70px rgb(0 0 0 / 0.16)`). Both are
        // drawn outside the pane's box only, after its glass.
        // (Drawn inside the pane, it takes the pane's opacity too: that is divided out.)
        let dim_alpha = (255. * self.dim.min(1.) * dim / opacity.max(0.01)).min(255.) as u8;
        let hole = rect()
            .position(around(0.))
            .width(Size::px(sw))
            .height(Size::px(sh))
            .corner_radius(RADIUS * scale)
            .shadow(Shadow::new().spread(4000.).color(Color::from_argb(dim_alpha, 0, 0, 0)));
        let shadow = rect()
            .position(around(0.))
            .width(Size::px(sw))
            .height(Size::px(sh))
            .corner_radius(RADIUS * scale)
            .shadow(Shadow::new().y(28.).blur(70.).color(Color::from_argb(41, 0, 0, 0)));

        let alert = self.alert;
        let pane = lens.wrap(
            rect()
                .width(Size::px(width))
                .max_width(Size::func(|ctx| Some(ctx.parent - 32.)))
                .padding(PADDING)
                .spacing(16.)
                .corner_radius(RADIUS)
                .color(Color::WHITE)
                .font_size(15.)
                .opacity(opacity)
                .a11y_role(if alert { AccessibilityRole::AlertDialog } else { AccessibilityRole::Dialog })
                .on_sized(move |e: Event<SizedEventData>| size.set_if_modified((e.area.width(), e.area.height())))
                // A press on the pane is not a press outside it.
                .on_press(|e: Event<PressEventData>| e.stop_propagation())
                .maybe_child((self.dim > 0.).then_some(hole))
                .child(shadow)
                .child(rect().width(Size::fill()).spacing(16.).scale(scale).children(self.elements.clone())),
        );

        let root = if self.inline {
            rect().position(Position::new_absolute().left(0.).top(0.)).width(Size::fill()).height(Size::fill()).layer(10)
        } else {
            rect()
                .position(Position::new_global().top(0.).left(0.))
                .layer(Layer::Overlay)
                .width(Size::window_percent(100.))
                .height(Size::window_percent(100.))
        };
        root.center()
            // A press outside closes it, except an alert's; Escape (and Command-Period) closes either.
            .on_press(move |_| {
                if !alert {
                    open.set(false);
                }
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                let period = e.modifiers.contains(Modifiers::META) && e.key == Key::Character(".".into());
                if open() && (e.key == Key::Named(NamedKey::Escape) || period) {
                    open.set(false);
                }
            })
            .child(pane)
            .into_element()
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Variant {
    Quiet,
    Solid,
    Destructive,
}

/// A button that closes the dialog (GlassDialogClose); `on_press` runs as it does. `quiet` (the
/// default): a soft button in the pane's tone. `solid`: the main action, in Apple's blue.
/// `destructive`: Apple's red, in words on the soft button.
#[derive(Clone, PartialEq)]
pub struct GlassDialogClose {
    label: String,
    variant: Variant,
    on_press: Option<EventHandler<()>>,
}

impl GlassDialogClose {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), variant: Variant::Quiet, on_press: None }
    }

    pub fn solid(mut self) -> Self {
        self.variant = Variant::Solid;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.variant = Variant::Destructive;
        self
    }

    pub fn on_press(mut self, f: impl Into<EventHandler<()>>) -> Self {
        self.on_press = Some(f.into());
        self
    }
}

impl Component for GlassDialogClose {
    fn render(&self) -> impl IntoElement {
        let ctx = use_try_consume::<DialogCtx>();
        let mut hover = use_state(|| false);
        let mut down = use_state(|| false);
        // `active:scale-[0.97]`, `transition-[scale] duration-150`.
        let scale = crate::engine::use_spring(if down() { 0.97 } else { 1. }, crate::engine::Spring { omega: 30., zeta: 1. });
        let (bg, fg) = match (self.variant, hover()) {
            (Variant::Solid, false) => (Color::from_rgb(BLUE.0, BLUE.1, BLUE.2), Color::WHITE),
            // `hover:brightness-110` on dark glass.
            (Variant::Solid, true) => (Color::from_rgb(0, 160, 255), Color::WHITE),
            (Variant::Quiet, h) => (Color::from_argb(if h { 38 } else { 26 }, 255, 255, 255), Color::WHITE),
            (Variant::Destructive, h) => (Color::from_argb(if h { 38 } else { 26 }, 255, 255, 255), Color::from_rgb(RED.0, RED.1, RED.2)),
        };
        let on_press = self.on_press.clone();
        rect()
            .width(Size::fill())
            .height(Size::px(48.))
            .padding((0., 20.))
            .center()
            .corner_radius(999.)
            .background(bg)
            .color(fg)
            .font_size(15.)
            .font_weight(FontWeight::SEMI_BOLD)
            .scale(scale)
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .on_pointer_enter(move |_| hover.set(true))
            .on_pointer_leave(move |_| {
                hover.set(false);
                down.set_if_modified(false);
            })
            .on_pointer_down(move |_| down.set(true))
            .on_global_pointer_up(move |_| down.set_if_modified(false))
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                // runtime: a press lights the pane where it lands, as a choice in a menu does
                // (`data-glass-pick`: the engine's choice flash on the pane), once the flash is ported.
                if let Some(f) = &on_press {
                    f.call(());
                }
                if let Some(ctx) = ctx {
                    let mut open = ctx.open;
                    open.set(false);
                }
            })
            .child(label().text(self.label.clone()).max_lines(1))
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::None.or(self.default_key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pane_rises_past_its_size_then_settles_and_sinks_faster() {
        let mut m = Motion::default();
        m.open();
        let (s0, o0, _) = m.values();
        assert!((s0 - 0.92).abs() < 1e-4 && o0 == 0.);
        let mut peak = 0f32;
        let mut t = 0.;
        while m.step(1. / 60.) {
            peak = peak.max(m.values().0);
            t += 1. / 60.;
        }
        assert!(peak > 1.005 && peak < 1.01, "a little past its size: {peak}");
        assert!((t - RISE_TIME).abs() < 0.05 && (m.values().0 - 1.).abs() < 1e-4);
        m.close();
        let mut out = 0.;
        while m.step(1. / 60.) {
            out += 1. / 60.;
        }
        assert!(!m.mounted && out <= SINK + 0.02, "gone in a quarter of the time: {out}");
    }
}
