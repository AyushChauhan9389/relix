//! Share: glass-button-group.tsx. Related actions in one body of liquid glass: the buttons share
//! a single lens; point at any of them and the whole body swells, press one and it grows. The glass
//! is Button's ([`use_glass_layer`]), tinted white unless you colour it (`tinted`), or `clear`.
//! An item that is an icon can show its word under the pointer (`GroupItem::reveal`): the icon
//! stays, the word comes in beside it and the body grows with it (GlassReveal).
//!
//! Not literal: UI SDK's Toolbar (roving focus, arrow keys, ARIA) is plain focusable items; nested
//! groups are yours to lay out (a row of `GlassButtonGroup`s with 8 px between them, as the web's
//! outer group does); a touch keeps a revealed word as a hover does (no TOUCH_HOLD).

use freya::prelude::*;

use super::shared::key_of;
use crate::engine::{
    GLASS_REVEAL_TIME,
    GlassLayer,
    GlassMaterial,
    GlassOptics,
    GlassReveal,
    GlassSwap,
    Sim,
    glass_reveal_ease,
    lerp,
    use_glass_layer,
    use_sim,
};

/// glass-button-group.tsx `GlassButtonGroupSize`: a row 32, 40 or 48 px tall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupSize {
    Sm,
    #[default]
    Md,
    Lg,
}

/// `items`: an item's height (and least width), gap, padding at each end, text size.
fn item_of(size: GroupSize) -> (f32, f32, f32, f32) {
    match size {
        GroupSize::Sm => (28., 6., 12., 13.),
        GroupSize::Md => (32., 8., 14., 14.),
        GroupSize::Lg => (40., 8., 18., 15.),
    }
}

/// `bodies`: the body's padding, and its corners when stacked. `rules`: a separator's length in a row.
fn body_of(size: GroupSize) -> (f32, f32, f32) {
    match size {
        GroupSize::Sm => (2., 16., 14.),
        GroupSize::Md => (4., 20., 16.),
        GroupSize::Lg => (4., 24., 20.),
    }
}

/// The glass sizes its shadow by its height. A stack is several items tall: bring the shadow back to about one item's.
const STACKED: GlassOptics = GlassOptics {
    shadow_offset: Some(0.35),
    shadow_softness: Some(0.35),
    tint_color: None,
    border_color: None,
    border_alpha: None,
    border_width: None,
    outline_color: None,
    outline_alpha: None,
    outline_width: None,
    frost_mix: None,
    frost_edge: None,
    saturation: None,
    clear_blur: None,
    clear_blur_edge: None,
    refraction: None,
    bend_mode: None,
    bend_depth: None,
    bend_curve: None,
    dispersion: None,
    magnify: None,
    zoom: None,
    rim_shine: None,
    light: None,
    rim: None,
    rim_width: None,
    bevel: None,
    fresnel: None,
    inner: None,
    reflection: None,
    caustic: None,
    mirror: None,
    cursor_light: None,
    shadow: None,
    shadow_flush: None,
    dark: None,
};

/// One thing in the group: an item (a word, an icon, or an icon that reveals its word), a
/// separator (`GlassButtonGroupSeparator`) or text that is not a button (`GlassButtonGroupText`).
#[derive(Clone, PartialEq)]
pub struct GroupItem {
    label: Option<String>,
    icon: Option<(Element, u64)>,
    reveal: bool,
    open: bool,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Item,
    Separator,
    Text,
}

impl GroupItem {
    pub fn label(label: impl Into<String>) -> Self {
        Self { label: Some(label.into()), icon: None, reveal: false, open: false, kind: Kind::Item }
    }
    /// An icon (`look` says when it is another icon).
    pub fn icon(icon: impl Into<Element>, look: u64) -> Self {
        Self { label: None, icon: Some((icon.into(), look)), reveal: false, open: false, kind: Kind::Item }
    }
    /// An icon that shows its word under the pointer (`reveal`).
    pub fn reveal(icon: impl Into<Element>, word: impl Into<String>) -> Self {
        Self { label: Some(word.into()), icon: Some((icon.into(), 0)), reveal: true, open: false, kind: Kind::Item }
    }
    /// With `reveal`: the word shown whatever the pointer does (`--glass-open: 1`).
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// An icon beside the label.
    pub fn with_icon(mut self, icon: impl Into<Element>, look: u64) -> Self {
        self.icon = Some((icon.into(), look));
        self
    }
    pub fn separator() -> Self {
        Self { label: None, icon: None, reveal: false, open: false, kind: Kind::Separator }
    }
    /// Text that is not a button: a unit, a count, a label for the items next to it.
    pub fn text(text: impl Into<String>) -> Self {
        Self { label: Some(text.into()), icon: None, reveal: false, open: false, kind: Kind::Text }
    }
}

impl<S: Into<String>> From<S> for GroupItem {
    fn from(s: S) -> Self {
        GroupItem::label(s)
    }
}

#[derive(Clone, PartialEq)]
pub struct GlassButtonGroup {
    items: Vec<GroupItem>,
    on_press: EventHandler<usize>,
    size: GroupSize,
    vertical: bool,
    material: GlassMaterial,
    fill: Option<Color>,
    color: Option<Color>,
    tint: Option<f32>,
    key: DiffKey,
}

impl GlassButtonGroup {
    /// The items, and what to do when the item at an index is pressed.
    pub fn new(items: impl IntoIterator<Item = impl Into<GroupItem>>, on_press: impl Into<EventHandler<usize>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            on_press: on_press.into(),
            size: GroupSize::Md,
            vertical: false,
            material: GlassMaterial::Tinted,
            fill: None,
            color: None,
            tint: None,
            key: DiffKey::None,
        }
    }

    pub fn size(mut self, size: GroupSize) -> Self {
        self.size = size;
        self
    }

    /// Stacked (`orientation="vertical"`).
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    /// Tinted glass in your colour (a `bg-*` class), with the items' colour.
    pub fn tinted(mut self, fill: impl Into<Color>, color: impl Into<Color>) -> Self {
        self.material = GlassMaterial::Tinted;
        self.fill = Some(fill.into());
        self.color = Some(color.into());
        self
    }

    /// Clear glass (`material="clear"`): it bends the page behind it.
    pub fn clear(mut self) -> Self {
        self.material = GlassMaterial::Clear;
        self
    }

    /// Clear glass: how much tint covers the backdrop (0–1).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = Some(tint);
        self
    }

    /// The items' colour.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl KeyExt for GlassButtonGroup {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// An item whose word comes in (`reveal`): its padding at each end goes from none to its own, with
/// the word (GLASS_REVEAL's timing).
#[derive(Clone, PartialEq)]
struct RevealItem {
    item: GroupItem,
    size: GroupSize,
    on_press: EventHandler<()>,
}

struct Opening {
    open: bool,
    from: f32,
    t: f32,
}

impl Component for RevealItem {
    fn render(&self) -> impl IntoElement {
        let (h, gap, pad, _) = item_of(self.size);
        let sim: Sim<Opening> = use_sim(
            || Opening { open: false, from: 0., t: GLASS_REVEAL_TIME },
            |o: &mut Opening, dt| {
                o.t = (o.t + dt).min(GLASS_REVEAL_TIME);
                o.t < GLASS_REVEAL_TIME
            },
        );
        let state = sim.state;
        let open = self.item.open || state.read().open;
        let k = {
            let o = state.read();
            let to = if o.open || self.item.open { 1. } else { 0. };
            lerp(o.from, to, glass_reveal_ease(o.t / GLASS_REVEAL_TIME))
        };
        let turn = move |next: bool, sim: &Sim<Opening>| {
            let mut state = sim.state;
            if state.peek().open == next {
                return;
            }
            let mut o = state.write();
            let to_was = if o.open { 1. } else { 0. };
            o.from = lerp(o.from, to_was, glass_reveal_ease(o.t / GLASS_REVEAL_TIME));
            o.open = next;
            o.t = 0.;
            drop(o);
            sim.wake();
        };
        let (icon, _) = self.item.icon.clone().expect("a reveal item has an icon");
        let on_press = self.on_press.clone();
        rect()
            .height(Size::px(h))
            .min_width(Size::px(h))
            .padding((0., pad * k))
            .center()
            .corner_radius(999.)
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .on_pointer_enter({
                let sim = sim.clone();
                move |_| turn(true, &sim)
            })
            .on_pointer_leave({
                let sim = sim.clone();
                move |_| turn(false, &sim)
            })
            .on_press(move |_| on_press.call(()))
            .child(GlassReveal::new(icon, self.item.label.clone().unwrap_or_default(), open).keep(true).gap(gap))
    }
}

impl Component for GlassButtonGroup {
    fn render(&self) -> impl IntoElement {
        let (h, gap, pad, text) = item_of(self.size);
        let (body_pad, stacked, rule) = body_of(self.size);
        let mut layer = GlassLayer::new().material(self.material);
        if let Some(t) = self.tint {
            layer = layer.tint(t);
        }
        if self.vertical {
            layer = layer.optics(STACKED);
        }
        let layer = use_glass_layer(layer);
        // Tinted glass with no colour of your own is white, with dark text, in light and dark.
        let white = self.material == GlassMaterial::Tinted && self.fill.is_none();
        let fill = self.fill.or(white.then_some(Color::WHITE));
        let color = self.color.or(white.then_some(Color::from_rgb(23, 23, 23)));
        let mut children: Vec<Element> = vec![];
        for (i, item) in self.items.iter().enumerate() {
            let on_press = self.on_press.clone();
            match item.kind {
                // A hairline between two items. It turns with the group.
                Kind::Separator => children.push(if self.vertical {
                    rect().width(Size::fill()).height(Size::px(1.)).margin((2., 10.)).background(color.unwrap_or(Color::WHITE)).opacity(0.2).into()
                } else {
                    rect().width(Size::px(1.)).height(Size::px(rule)).margin((0., 2.)).background(color.unwrap_or(Color::WHITE)).opacity(0.2).into()
                }),
                Kind::Text => children.push(
                    rect()
                        .height(Size::px(h))
                        .min_width(Size::px(h))
                        .padding((0., pad))
                        .center()
                        .horizontal()
                        .spacing(gap)
                        .font_weight(FontWeight::MEDIUM)
                        .opacity(0.7)
                        .maybe_child(item.icon.clone().map(|(e, _)| e))
                        .child(item.label.clone().unwrap_or_default())
                        .into(),
                ),
                Kind::Item if item.reveal => children.push(
                    RevealItem { item: item.clone(), size: self.size, on_press: EventHandler::new(move |_| on_press.call(i)) }.into(),
                ),
                // One action of the group: a plain button that lies in the group's glass.
                Kind::Item => children.push(
                    rect()
                        .height(Size::px(h))
                        .min_width(Size::px(h))
                        .padding((0., pad))
                        .center()
                        .horizontal()
                        .spacing(gap)
                        .corner_radius(999.)
                        .cursor(CursorIcon::Pointer)
                        .a11y_role(AccessibilityRole::Button)
                        .a11y_focusable(true)
                        .on_press(move |_| on_press.call(i))
                        .maybe_child(item.icon.clone().map(|(e, look)| GlassSwap::piece(e, look).into_element()))
                        .maybe_child(item.label.clone().map(|l| {
                            let mut s = GlassSwap::text(l);
                            if let Some(c) = color {
                                s = s.color(c);
                            }
                            s.into_element()
                        }))
                        .into(),
                ),
            }
        }
        // Clear glass keeps the 1 px border of its CSS look (transparent once the glass draws): the body is that much larger.
        let border = if self.material == GlassMaterial::Clear { 1. } else { 0. };
        let mut host = rect()
            .padding(body_pad + border)
            .corner_radius(if self.vertical { stacked } else { 999. })
            .font_size(text)
            .font_weight(FontWeight::SEMI_BOLD)
            .cross_align(Alignment::center());
        host = if self.vertical { host.vertical() } else { host.horizontal() };
        if let Some(f) = fill {
            host = host.background(f);
        }
        if let Some(c) = color {
            host = host.color(c);
        }
        layer.wrap(host.children(children))
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
