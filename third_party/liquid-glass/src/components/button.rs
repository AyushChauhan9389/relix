//! Press: glass-button.tsx. A button made of liquid glass: it swells under the pointer and grows
//! when pressed; held and dragged away, it follows a little way, stretched like gel (`pull(false)`
//! keeps it in its place). Clear glass bends the page behind it; tinted glass is the button's own
//! colour (`tinted(color)`). The glass is GlassLayer's ([`use_glass_layer`]); a label or an icon that
//! changes comes in as GlassSwap brings it.
//!
//! Not literal: UI SDK's Button (a pending Promise, ARIA) is Freya's own pressable rect; a label
//! colour that follows the glass's tone is yours to give (`color`).

use freya::prelude::*;

use crate::engine::{
    GLASS_REVEAL_TIME,
    GlassLayer,
    GlassMaterial,
    GlassSwap,
    glass_reveal_ease,
    lerp,
    use_glass_layer,
    use_sim,
};

/// glass-button.tsx `GlassButtonSize`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassButtonSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

/// `sizes`: height, gap, padding at each end, text size, icon size (px).
fn size_of(size: GlassButtonSize) -> (f32, f32, f32, f32, f32) {
    match size {
        GlassButtonSize::Sm => (32., 6., 16., 13., 14.),
        GlassButtonSize::Md => (40., 8., 20., 14., 16.),
        GlassButtonSize::Lg => (48., 8., 24., 15., 18.),
        GlassButtonSize::Xl => (64., 10., 32., 18., 20.),
    }
}

#[derive(Clone, PartialEq)]
pub struct GlassButton {
    elements: Vec<Element>,
    label: Option<String>,
    icon: Option<(Element, u64)>,
    icon_start: bool,
    on_press: Option<EventHandler<Event<PressEventData>>>,
    size: GlassButtonSize,
    material: GlassMaterial,
    fill: Option<Color>,
    tint: Option<f32>,
    pull: bool,
    corner: Option<f32>,
    color: Option<Color>,
    disabled: bool,
    width: Option<f32>,
    padding_x: Option<f32>,
    gap: Option<f32>,
    key: DiffKey,
}

impl GlassButton {
    pub fn new() -> Self {
        Self {
            elements: vec![],
            label: None,
            icon: None,
            icon_start: false,
            on_press: None,
            size: GlassButtonSize::Md,
            material: GlassMaterial::Clear,
            fill: None,
            tint: None,
            pull: true,
            corner: None,
            color: None,
            disabled: false,
            width: None,
            padding_x: None,
            gap: None,
            key: DiffKey::None,
        }
    }

    pub fn size(mut self, size: GlassButtonSize) -> Self {
        self.size = size;
        self
    }

    /// The web kit's `size="xl"`.
    pub fn large(self) -> Self {
        self.size(GlassButtonSize::Xl)
    }

    pub fn on_press(mut self, f: impl Into<EventHandler<Event<PressEventData>>>) -> Self {
        self.on_press = Some(f.into());
        self
    }

    /// Tinted glass in this colour (`material="tinted"` with a `bg-*` class).
    pub fn tinted(mut self, color: impl Into<Color>) -> Self {
        self.material = GlassMaterial::Tinted;
        self.fill = Some(color.into());
        self
    }

    /// Clear glass: how much tint covers the backdrop (0–1; default 0.6).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = Some(tint);
        self
    }

    /// The label, as text: it changes letter by letter (GlassSwap).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// An icon, at the end (or the start, `icon_start`). `look` says when it is another icon (GlassSwap).
    pub fn icon(mut self, icon: impl Into<Element>, look: u64) -> Self {
        self.icon = Some((icon.into(), look));
        self
    }

    pub fn icon_start(mut self) -> Self {
        self.icon_start = true;
        self
    }

    /// `pull={false}`: the button stays in its place when held and dragged.
    pub fn pull(mut self, pull: bool) -> Self {
        self.pull = pull;
        self
    }

    /// Corners of your own (a `rounded-*` class): the glass takes them. Default: a pill.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.corner = Some(radius);
        self
    }

    /// The label's colour.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// A width of your own, the label centred in it (`className="w-20 px-0"`).
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Padding at each end of your own (`px-2.5!`), in place of the size's. A change follows
    /// GLASS_REVEAL's timing (`transition-[padding] GLASS_REVEAL`).
    pub fn padding_x(mut self, padding: f32) -> Self {
        self.padding_x = Some(padding);
        self
    }

    /// The space between the icon and the label (`gap-0!`), in place of the size's.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = Some(gap);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Default for GlassButton {
    fn default() -> Self {
        Self::new()
    }
}

impl ChildrenExt for GlassButton {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.elements
    }
}

impl KeyExt for GlassButton {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassButton {
    fn render(&self) -> impl IntoElement {
        let (h, gap, pad, text, _icon) = size_of(self.size);
        let gap = self.gap.unwrap_or(gap);
        // The padding, as a CSS transition of it: (from, to, seconds since it changed).
        let target = self.padding_x.unwrap_or(pad);
        let moving = use_sim(
            || (target, target, GLASS_REVEAL_TIME),
            |t: &mut (f32, f32, f32), dt| {
                t.2 = (t.2 + dt).min(GLASS_REVEAL_TIME);
                t.2 < GLASS_REVEAL_TIME
            },
        );
        let mut tween = moving.state;
        let now = {
            let t = tween.read();
            lerp(t.0, t.1, glass_reveal_ease(t.2 / GLASS_REVEAL_TIME))
        };
        if tween.peek().1 != target {
            *tween.write() = (now, target, 0.);
            moving.wake();
        }
        let pad = now;
        let mut layer = GlassLayer::new().material(self.material).pull(self.pull).inert(self.disabled);
        if let Some(t) = self.tint {
            layer = layer.tint(t);
        }
        let layer = use_glass_layer(layer);
        let on_press = self.on_press.clone();
        let disabled = self.disabled;
        // Clear glass keeps the 1 px border of its CSS look (transparent once the glass draws):
        // inside the height, outside the padding.
        let border = if self.material == GlassMaterial::Clear { 1. } else { 0. };
        let mut host = rect()
            .height(Size::px(h))
            .padding((0., pad + border))
            .corner_radius(self.corner.unwrap_or(999.))
            .center()
            .horizontal()
            .spacing(gap)
            .font_size(text)
            .font_weight(FontWeight::SEMI_BOLD)
            .cursor(if disabled { CursorIcon::Default } else { CursorIcon::Pointer })
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(!disabled)
            .opacity(if disabled { 0.4 } else { 1. })
            .on_press(move |e: Event<PressEventData>| {
                if disabled {
                    return;
                }
                if let Some(f) = &on_press {
                    f.call(e);
                }
            });
        if let Some(w) = self.width {
            host = host.width(Size::px(w)).padding(0.);
        }
        if let Some(fill) = self.fill {
            host = host.background(fill);
        }
        if let Some(c) = self.color {
            host = host.color(c);
        }
        // A label or an icon that changes comes in out of a blur, as in every glass button (GlassSwap).
        let icon = self.icon.clone().map(|(el, look)| GlassSwap::piece(el, look).into_element());
        let label = self.label.clone().map(|l| {
            let mut s = GlassSwap::text(l);
            if let Some(c) = self.color {
                s = s.color(c);
            }
            s.into_element()
        });
        if self.icon_start
            && let Some(i) = icon.clone()
        {
            host = host.child(i);
        }
        if let Some(l) = label {
            host = host.child(l);
        }
        host = host.children(self.elements.clone());
        if !self.icon_start
            && let Some(i) = icon
        {
            host = host.child(i);
        }
        layer.wrap(host)
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
