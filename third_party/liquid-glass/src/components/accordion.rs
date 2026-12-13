//! Part: glass-accordion.tsx. `Pills` (default): a list of glass pills that each open into a card.
//! Press a pill and it grows, in width and height together, into a card that holds its content,
//! while the other pills make room; its label leaves at once, the content arrives once the card has
//! room for it. Up and down buttons step from card to card, and a close button, or Escape, hands the
//! card back to its pill. `Tiles`: a block of glass tiles that lie against each other and part to
//! let one open, its height springing a little past its size.
//!
//! The look and the timings are the web's; the motion runs only while something moves.

use freya::prelude::*;

use super::{GlassButton, GlassButtonSize, shared::key_of};
use crate::engine::{
    BendMode, DarkOptics, GlassLayer, GlassOptics, Spring, StrokeIcon, cubic_bezier, ease_out, lerp,
    use_glass_layer, use_sim, use_spring,
};

/// A pill becomes a card over 450 ms on cubic-bezier(0.645, 0.045, 0.355, 1), width and height
/// together (Chánh Đại's Apple Accordion).
const MORPH: f32 = 0.45;
fn ease(t: f32) -> f32 {
    cubic_bezier(0.645, 0.045, 0.355, 1., t)
}
/// The tiles' spring: stiffness 300 and damping 20 on a mass of 1 (it goes 11% past its size about
/// 240 ms in and has settled by 650 ms); without the bounce, critically damped (35).
const STIFFNESS: f32 = 300.;
const DAMPING: (f32, f32) = (20., 35.);
/// How far the open tile steps away from its neighbours, and how round a tile's free corners are (px).
const GAP: f32 = 10.;
const CORNER: f32 = 18.;
/// The glass of every surface that opens over the page (Dialog's pane, GlassPopup's surfaces): a
/// 60% tint (black on a dark page), a 10.25 px frost, no light of its own.
const TINT: f32 = 0.6;
const BLUR: f32 = 10.25;
/// shortcut: the page under the accordion is the docs' dark tile; pass it in when a light page is ported.
const SURFACE: [f32; 3] = [23. / 255., 23. / 255., 26. / 255.];

fn optics() -> GlassOptics {
    GlassOptics {
        bend_mode: Some(BendMode::Radial),
        border_color: Some([0.; 3]),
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
        dark: Some(DarkOptics { tint: Some(TINT), tint_color: Some([0.; 3]), border_color: Some([1.; 3]), border_alpha: Some(0.79), ..DarkOptics::default() }),
        ..GlassOptics::default()
    }
}

fn surface_layer() -> GlassLayer {
    GlassLayer::new().tint(TINT).blur(BLUR).swell(false).pull(false).optics(optics()).surface(SURFACE)
}

/// Which accordion: pills that open into cards, or tiles that part.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GlassAccordionVariant {
    #[default]
    Pills,
    Tiles,
}

/// `GlassAccordion::new([(title, text)…])`: pills that open into cards (`.tiles()`: tiles that part).
#[derive(Clone, PartialEq)]
pub struct GlassAccordion {
    items: Vec<(String, String)>,
    width: Option<f32>,
    height: Option<f32>,
    variant: GlassAccordionVariant,
    open: Option<usize>,
    bounce: bool,
    controls: bool,
    key: DiffKey,
}

impl GlassAccordion {
    pub fn new(items: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>) -> Self {
        Self {
            items: items.into_iter().map(|(q, a)| (q.into(), a.into())).collect(),
            width: None,
            height: None,
            variant: GlassAccordionVariant::Pills,
            open: None,
            bounce: true,
            controls: true,
            key: DiffKey::None,
        }
    }

    /// The accordion's width: a card is at most 400 px and never wider than this less 80 px; tiles fill it.
    /// Pills: the accordion's height (the demo's `h-[34rem]`): the list is centred in it, and the close button sits in its corner.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The tiles: a block that parts to let one open.
    pub fn tiles(mut self) -> Self {
        self.variant = GlassAccordionVariant::Tiles;
        self
    }

    /// The item open at first (`defaultValue`).
    pub fn open(mut self, item: usize) -> Self {
        self.open = Some(item);
        self
    }

    /// Tiles: whether the height goes a little past its size before it settles (default true).
    pub fn bounce(mut self, bounce: bool) -> Self {
        self.bounce = bounce;
        self
    }

    /// Pills: leave out the up, down and close buttons (Escape and another pill still close a card).
    pub fn no_controls(mut self) -> Self {
        self.controls = false;
        self
    }
}

impl KeyExt for GlassAccordion {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassAccordion {
    fn render(&self) -> impl IntoElement {
        let first = self.open;
        let mut open = use_state(move || first);
        let n = self.items.len();
        if self.variant == GlassAccordionVariant::Tiles {
            let bounce = self.bounce;
            let at = open();
            let tiles = self.items.iter().enumerate().map(|(i, (q, a))| {
                Tile {
                    question: q.clone(),
                    answer: a.clone(),
                    open: at == Some(i),
                    above: i > 0 && at == Some(i - 1),
                    below: at == Some(i + 1),
                    first: i == 0,
                    last: i + 1 == n,
                    damping: if bounce { DAMPING.0 } else { DAMPING.1 },
                    // Pressing an open tile closes it.
                    on_press: EventHandler::new(move |()| open.set(if open() == Some(i) { None } else { Some(i) })),
                }
                .into()
            });
            return rect().width(self.width.map_or(Size::fill(), Size::px)).children(tiles.collect::<Vec<Element>>()).into_element();
        }

        // A card is at most 25rem wide and never wider than the accordion less 5rem.
        let card = self.width.map_or(400., |w| (w - 80.).min(400.));
        let at = open();
        let pills = self.items.iter().enumerate().map(|(i, (title, text))| {
            Pill { title: title.clone(), text: text.clone(), open: at == Some(i), card, on_press: EventHandler::new(move |()| open.set(Some(i))) }.into()
        });
        let list = rect().spacing(12.).children(pills.collect::<Vec<Element>>());
        let shown = at.is_some();
        let step = move |by: isize| {
            move |_: Event<PressEventData>| {
                if let Some(i) = open() {
                    let to = i as isize + by;
                    if to >= 0 && (to as usize) < n {
                        open.set(Some(to as usize));
                    }
                }
            }
        };
        let control = |paths: &'static [&'static str], enabled: bool, on: Box<dyn FnMut(Event<PressEventData>)>| Control { paths, shown, enabled, on_press: EventHandler::new(on) };
        let controls = self.controls.then(|| {
            rect()
                .spacing(20.)
                .child(control(&["m18 15-6-6-6 6"], at.is_some_and(|i| i > 0), Box::new(step(-1))))
                .child(control(&["m6 9 6 6 6-6"], at.is_some_and(|i| i + 1 < n), Box::new(step(1))))
        });
        let close = self.controls.then(|| {
            rect()
                .position(Position::new_absolute().right(16.).top(16.))
                .child(control(&["M18 6 6 18", "M6 6l12 12"], true, Box::new(move |_| open.set(None))))
        });
        rect()
            .horizontal()
            .width(self.width.map_or(Size::auto(), Size::px))
            .height(self.height.map_or(Size::auto(), Size::px))
            .cross_align(Alignment::Center)
            .spacing(24.)
            .padding((0., 16.))
            .color(Color::WHITE)
            // Escape hands the open card back to its pill.
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) && open().is_some() {
                    open.set(None);
                }
            })
            .maybe_child(controls)
            .child(list)
            .maybe_child(close)
            .into_element()
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

// ---------------------------------------------------------------- the pills

/// One side of a pill on its way from one size to another: where it is, `t` seconds into `d`;
/// `k`: how much shorter than MORPH this way is (a CSS transition turned back half way).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Tween {
    from: f32,
    to: f32,
    pub x: f32,
    t: f32,
    d: f32,
    k: f32,
}

impl Tween {
    /// Heads for `to` from `from`. Turned back before it arrived, the way back takes as much less
    /// time as the way it had come was short of the whole, as a reversed CSS transition does.
    fn head(&mut self, from: f32, to: f32) {
        let back = self.t < self.d && (to - self.from).abs() < 0.5;
        let come = if self.d > 0. { ease((self.t / self.d).min(1.)) } else { 1. };
        self.k = if back { (come * self.k + (1. - self.k)).clamp(0., 1.) } else { 1. };
        self.from = from;
        self.x = from;
        self.to = to;
        self.t = 0.;
        self.d = MORPH * self.k;
    }

    fn walk(&mut self, dt: f32) -> bool {
        self.t += dt;
        if self.t >= self.d {
            self.x = self.to;
            return false;
        }
        self.x = self.from + (self.to - self.from) * ease(self.t / self.d);
        true
    }
}

/// A pill's motion: its size on the way, and how long since it opened or closed (its label's and
/// its content's fades run on that).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PillMotion {
    pub open: bool,
    pub moving: bool,
    pub w: Tween,
    pub h: Tween,
    pub since: f32,
    pub label: (f32, f32),
    pub card: (f32, f32),
    met: bool,
}

impl PillMotion {
    /// Opened or closed: heads both sides from what it showed to what it shows now.
    pub fn turn(&mut self, open: bool) {
        if !self.met {
            // A pill met for the first time is where it rests: nothing plays as the page loads.
            self.met = true;
            self.open = open;
            self.since = 1.;
            return;
        }
        if open == self.open {
            return;
        }
        self.open = open;
        self.since = 0.;
        let (to, was) = if open { (self.card, self.label) } else { (self.label, self.card) };
        // (A pill caught half way turns where it is.)
        let from = if self.moving { (self.w.x, self.h.x) } else { was };
        self.w.head(from.0, to.0);
        self.h.head(from.1, to.1);
        self.moving = true;
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.since += dt;
        if self.moving {
            let wide = self.w.walk(dt);
            let tall = self.h.walk(dt);
            self.moving = wide || tall;
        }
        // The label comes back 0.2 s + 0.3 s after a close; the content arrives 0.15 s + 0.4 s after an open.
        self.moving || self.since < 0.55
    }

    /// The pill's size now.
    pub fn size(&self) -> (f32, f32) {
        if self.moving { (self.w.x, self.h.x) } else if self.open { self.card } else { self.label }
    }

    /// The label: it leaves at once (150 ms, a tenth smaller) and comes back over 300 ms once the
    /// card has mostly shrunk (200 ms in). Opacity, scale.
    pub fn label_look(&self) -> (f32, f32) {
        let k = if self.open { 1. - ease_out(self.since / 0.15) } else { ease_out((self.since - 0.2) / 0.3) };
        (k, lerp(0.9, 1., k))
    }

    /// The content: it arrives over 400 ms, rising 16 px, 150 ms after the card began to grow, and
    /// leaves in 150 ms. Opacity, offset.
    pub fn content_look(&self) -> (f32, f32) {
        let k = if self.open { ease_out((self.since - 0.15) / 0.4) } else { 1. - ease_out(self.since / 0.15) };
        (k, 16. * (1. - k))
    }
}

#[derive(Clone, PartialEq)]
struct Pill {
    title: String,
    text: String,
    open: bool,
    card: f32,
    on_press: EventHandler<()>,
}

const PLUS: &[&str] = &["M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0Z", "M8 12h8M12 8v8"];

impl Component for Pill {
    fn render(&self) -> impl IntoElement {
        let layer = use_glass_layer(surface_layer());
        let sim = use_sim(PillMotion::default, |m: &mut PillMotion, dt| m.step(dt));
        if sim.state.peek().open != self.open || !sim.state.peek().met {
            let was = sim.state.peek().open;
            sim.state.clone().write().turn(self.open);
            // A pill that opens is lit softly as it grows (the engine's rule, above GLOW).
            if self.open && !was {
                layer.light(false);
            }
            sim.wake();
        }
        let m = *sim.state.read();
        let (w, h) = m.size();
        let (label_alpha, label_scale) = m.label_look();
        let (content_alpha, content_y) = m.content_look();
        let measured = m.label.0 > 0.;
        let on_press = self.on_press.clone();
        let (sim_l, sim_c) = (sim.clone(), sim.clone());
        // The label: `h-14 ps-3.5 pe-8 gap-3 text-base font-medium`, a plus in a circle (28 px).
        let label = rect()
            .position(Position::new_absolute().left(0.).top(0.))
            .horizontal()
            .height(Size::px(56.))
            .padding((0., 32., 0., 14.))
            .spacing(12.)
            .cross_align(Alignment::Center)
            .font_size(16.)
            .font_weight(FontWeight::MEDIUM)
            .opacity(label_alpha)
            .scale(label_scale)
            .transform_origin((0., 28.))
            .on_sized(move |e: Event<SizedEventData>| {
                let size = (e.area.width(), e.area.height());
                if sim_l.state.peek().label != size {
                    sim_l.state.clone().write().label = size;
                }
            })
            .child(StrokeIcon::new(PLUS, 28., 1.5))
            .child(label().text(self.title.clone()).max_lines(1));
        // The card's content: `p-7 gap-3 text-base`, as wide as the card (`w-max`, at most 400 px).
        let content = rect()
            .position(Position::new_absolute().left(0.).top(content_y))
            .width(Size::px(self.card))
            .padding(28.)
            .font_size(16.)
            .opacity(content_alpha)
            .on_sized(move |e: Event<SizedEventData>| {
                let size = (e.area.width(), e.area.height());
                let card = *sim_c.state.peek();
                if card.card.1 != size.1 {
                    sim_c.state.clone().write().card = (card.card.0.max(size.0), size.1);
                }
            })
            .child(
                paragraph()
                    .width(Size::fill())
                    .line_height(1.5)
                    .span(Span::new(format!("{}.", self.title)).font_weight(FontWeight::MEDIUM))
                    .span(format!(" {}", self.text)),
            );
        layer.wrap(
            rect()
                .width(if measured { Size::px(w) } else { Size::auto() })
                .height(if measured { Size::px(h) } else { Size::px(56.) })
                .corner_radius(28.)
                // What the pill shows is cut to its shape while it grows.
                .overflow(Overflow::Clip)
                .cursor(if self.open { CursorIcon::Default } else { CursorIcon::Pointer })
                .a11y_role(AccessibilityRole::ListItem)
                .a11y_alt(self.title.clone())
                .on_press(move |_| on_press.call(()))
                // (Laid out unseen until it is measured: the label gives the pill its first size.)
                .maybe_child((!measured).then(|| rect().width(Size::px(1.)).height(Size::px(56.))))
                .child(label)
                // (Laid out while closed too, unseen and cut away: the card's size is known before it opens.)
                .child(content),
        )
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::None.or(self.default_key())
    }
}

/// An up, down or close button: the kit's GlassButton as a disc, shown only while a card is open
/// (it fades and grows in: `scale-90 opacity-0`, 150 ms).
#[derive(Clone, PartialEq)]
struct Control {
    paths: &'static [&'static str],
    shown: bool,
    enabled: bool,
    on_press: EventHandler<Event<PressEventData>>,
}

impl Component for Control {
    fn render(&self) -> impl IntoElement {
        let k = use_spring(if self.shown { 1. } else { 0. }, Spring { omega: 28., zeta: 1. }).clamp(0., 1.);
        let on_press = self.on_press.clone();
        let (shown, enabled) = (self.shown, self.enabled);
        rect().opacity(k).scale(lerp(0.9, 1., k)).child(
            // shortcut: the web's disc is 36 px (`size-9`); GlassButton's nearest size is 40.
            GlassButton::new()
                .size(GlassButtonSize::Md)
                .corner_radius(999.)
                .pull(false)
                .disabled(!enabled || !shown)
                .icon(StrokeIcon::new(self.paths, 20., 2.5), 0)
                .on_press(move |e| {
                    if shown && enabled {
                        on_press.call(e)
                    }
                }),
        )
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::None.or(self.default_key())
    }
}

// ---------------------------------------------------------------- the tiles

/// A spring on a mass of 1, stepped in slices of a quarter of a millisecond at most (coarser ones lose some of the bounce).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Mass {
    pub x: f32,
    v: f32,
    pub to: f32,
}

impl Mass {
    fn at(x: f32) -> Self {
        Self { x, v: 0., to: x }
    }

    fn step(&mut self, damping: f32, dt: f32) -> bool {
        if self.x == self.to && self.v == 0. {
            return false;
        }
        let slices = (dt / 0.00025).ceil().max(1.);
        let h = dt / slices;
        for _ in 0..slices as usize {
            self.v += (-STIFFNESS * (self.x - self.to) - damping * self.v) * h;
            self.x += self.v * h;
        }
        if (self.x - self.to).abs() < 0.05 && self.v.abs() < 0.5 {
            self.x = self.to;
            self.v = 0.;
            return false;
        }
        true
    }
}

/// A tile's springs: the panel's height (under 0 it is the space the tile gives up below), the
/// space above and below it, and its top and bottom corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TileMotion {
    pub height: Mass,
    pub top: Mass,
    pub bottom: Mass,
    pub round_top: Mass,
    pub round_bottom: Mass,
    pub content: f32,
    pub damping: f32,
    /// Seconds since it opened or closed: the answer clears over 0.3 s.
    pub since: f32,
    pub open: bool,
    met: bool,
}

impl TileMotion {
    /// Aims every spring at its rest for what is open now.
    pub fn aim(&mut self, open: bool, above: bool, below: bool, first: bool, last: bool) {
        let rest = [
            if open { GAP } else if first || above { 0. } else { -1. },
            if open { GAP } else { 0. },
            if open || first || above { CORNER } else { 0. },
            if open || last || below { CORNER } else { 0. },
            if open { self.content } else { 0. },
        ];
        let springs = [&mut self.top, &mut self.bottom, &mut self.round_top, &mut self.round_bottom, &mut self.height];
        for (s, to) in springs.into_iter().zip(rest) {
            if self.met {
                s.to = to;
            } else {
                // A tile met for the first time is where it rests: nothing plays as the page loads.
                *s = Mass::at(to);
            }
        }
        if open != self.open {
            self.since = 0.;
        }
        self.open = open;
        self.met = true;
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.since += dt;
        let c = self.damping;
        let mut moving = false;
        for s in [&mut self.height, &mut self.top, &mut self.bottom, &mut self.round_top, &mut self.round_bottom] {
            moving |= s.step(c, dt);
        }
        moving || self.since < 0.3
    }
}

#[derive(Clone, PartialEq)]
struct Tile {
    question: String,
    answer: String,
    open: bool,
    above: bool,
    below: bool,
    first: bool,
    last: bool,
    damping: f32,
    on_press: EventHandler<()>,
}

const CHEVRON: &[&str] = &["m6 9 6 6 6-6"];

impl Component for Tile {
    fn render(&self) -> impl IntoElement {
        let layer = use_glass_layer(surface_layer());
        let sim = use_sim(TileMotion::default, |m: &mut TileMotion, dt| m.step(dt));
        let mut hover = use_state(|| false);
        let mut header = use_state(|| 0f32);
        let aim = (self.open, self.above, self.below, self.first, self.last);
        {
            let m = *sim.state.peek();
            let changed = !m.met || m.open != self.open || m.damping != self.damping || m.round_top.to != (if self.open || self.first || self.above { CORNER } else { 0. }) || m.round_bottom.to != (if self.open || self.last || self.below { CORNER } else { 0. });
            if changed {
                // A tile that opens is lit softly as it parts from the others (the engine's rule, above GLOW).
                if m.met && self.open && !m.open {
                    layer.light(false);
                }
                let mut st = sim.state.clone();
                let mut t = st.write();
                t.damping = self.damping;
                t.aim(aim.0, aim.1, aim.2, aim.3, aim.4);
                drop(t);
                sim.wake();
            }
        }
        let m = *sim.state.read();
        // The answer clears as it comes: 0.3 s, cubic-bezier(0.22, 1, 0.36, 1), and back as it goes.
        let k = cubic_bezier(0.22, 1., 0.36, 1., m.since / 0.3);
        let answer_alpha = if m.open { k } else { 1. - k };
        let sim_c = sim.clone();
        let on_press = self.on_press.clone();
        let (rt, rb) = (m.round_top.x.max(0.), m.round_bottom.x.max(0.));
        layer.wrap(
            rect()
                .width(Size::fill())
                // The panel's height, and below nothing the space the tile gives up at its end.
                .height(if header() > 0. { Size::px(header() + m.height.x) } else { Size::auto() })
                .margin((m.top.x, 0., m.bottom.x, 0.))
                .padding((0., 24.))
                .corner_radius((rt, rt, rb, rb))
                .overflow(Overflow::Clip)
                .color(Color::WHITE)
                .child(
                    // `py-2.5 text-base font-semibold`, the chevron `size-4 opacity-60`, turning over (200 ms).
                    rect()
                        .horizontal()
                        .width(Size::fill())
                        .padding((10., 0.))
                        .spacing(16.)
                        .content(Content::flex())
                        .cursor(CursorIcon::Pointer)
                        .a11y_role(AccessibilityRole::Button)
                        .a11y_focusable(true)
                        .on_sized(move |e: Event<SizedEventData>| header.set_if_modified(e.area.height()))
                        .on_pointer_enter(move |_| hover.set(true))
                        .on_pointer_leave(move |_| hover.set(false))
                        .on_press(move |_| on_press.call(()))
                        .child(
                            paragraph()
                                .width(Size::flex(1.))
                                .font_size(16.)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_decoration(if hover() { TextDecoration::Underline } else { TextDecoration::None })
                                .span(self.question.clone()),
                        )
                        .child(rect().margin((4., 0., 0., 0.)).opacity(0.6).child(StrokeIcon::new(CHEVRON, 16., 2.).rotate(if self.open { 180. } else { 0. }))),
                )
                .child(
                    // `pb-2.5 text-base leading-relaxed text-current/70`.
                    rect()
                        .width(Size::fill())
                        .padding((0., 0., 10., 0.))
                        .opacity(0.7 * answer_alpha)
                        .on_sized(move |e: Event<SizedEventData>| {
                            let h = e.area.height();
                            let m = *sim_c.state.peek();
                            if (m.content - h).abs() > 0.5 {
                                let mut st = sim_c.state.clone();
                                let mut t = st.write();
                                t.content = h;
                                if t.open {
                                    t.height.to = h;
                                    if !t.met || t.height.v == 0. && t.height.x == m.content {
                                        t.height.x = h;
                                    }
                                }
                                drop(t);
                                sim_c.wake();
                            }
                        })
                        .child(paragraph().width(Size::fill()).font_size(16.).line_height(1.625).span(self.answer.clone())),
                ),
        )
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::None.or(self.default_key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pill_grows_into_its_card_and_back() {
        let mut m = PillMotion { label: (140., 56.), card: (400., 180.), ..Default::default() };
        m.turn(false);
        m.turn(true);
        let mut t = 0f32;
        while m.step(1. / 60.) {
            t += 1. / 60.;
        }
        assert!((t - 0.55).abs() < 0.05 && m.size() == (400., 180.));
        assert_eq!(m.content_look(), (1., 0.));
        m.turn(false);
        m.step(0.2);
        // Turned back half way, it takes less time back.
        m.turn(true);
        assert!(m.w.d < MORPH);
    }

    #[test]
    fn a_tile_springs_past_its_height_then_settles() {
        let mut m = TileMotion { content: 100., damping: DAMPING.0, ..Default::default() };
        m.aim(false, false, false, true, false);
        m.aim(true, false, false, true, false);
        let (mut peak, mut t) = (0f32, 0f32);
        while m.step(1. / 60.) {
            peak = peak.max(m.height.x);
            t += 1. / 60.;
        }
        assert!(peak > 108. && peak < 114., "about 11% past its size: {peak}");
        assert!(t < 0.9 && m.height.x == 100. && m.top.x == GAP && m.round_bottom.x == CORNER, "{t} {m:?}");
    }
}
