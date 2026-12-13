//! Hold: glass-card.tsx. A card made of liquid glass: your content sits on it; its face frosts and
//! tints whatever lies behind the card, so the text stays readable, and its rim pulls it towards
//! the centre. The glass takes the card's corners (28 px unless you give your own) and stays still
//! under the pointer: a card holds content, it is not a button.
//!
//! The card's own glass (CARD_OPTICS): the rim pulls the backdrop towards the centre by 6.5% of the
//! viewport, fading as (1 − d / (0.7 × half))^12; then a 3 px frost over the bent picture, 1.5
//! times as saturated, under an 85% white tint (62% of rgb(40 40 40) on a dark page, with a white
//! line at 45% just inside its rim, 0.95 px wide, and a 0.1 px black outline at 17%). No colour
//! split, no light. The drop shadow is CSS: two soft layers under the card (SHADOW).
//!
//! Not literal: the web's card has no padding of its own; this one keeps 24 px and 10 px between
//! children unless you say otherwise (`padding`, `spacing`), as the crate's card always had.

use freya::prelude::*;

use crate::engine::{
    BendMode,
    DarkOptics,
    GlassLayer,
    GlassOptics,
    use_glass_layer,
};

/// CARD_OPTICS.
pub const CARD_OPTICS: GlassOptics = GlassOptics {
    bend_mode: Some(BendMode::Radial),
    // Light glass has neither line: their colours and widths stay, so an alpha of yours draws one.
    border_color: Some([0., 0., 0.]),
    border_alpha: Some(0.),
    border_width: Some(0.95),
    outline_color: Some([0., 0., 0.]),
    outline_alpha: Some(0.),
    outline_width: Some(0.1),
    frost_mix: Some(1.),
    frost_edge: Some(1.),
    saturation: Some(1.5),
    refraction: Some(1.),
    bend_depth: Some(0.7),
    bend_curve: Some(12.),
    dispersion: Some(0.),
    magnify: Some(0.),
    light: Some(0.),
    cursor_light: Some(false),
    shadow: Some(0.),
    ..EMPTY
};

const EMPTY: GlassOptics = GlassOptics {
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
    shadow_softness: None,
    shadow_offset: None,
    shadow_flush: None,
    dark: None,
};

/// SHADOW: `0 16.5px 36px rgba(0, 0, 0, 0.08), 0 26.4px 55.9px rgba(0, 0, 0, 0.08)`.
const SHADOWS: [(f32, f32); 2] = [(16.5, 36.), (26.4, 55.9)];
const TINT: f32 = 0.85;
/// Dark glass: its own tint colour and cover, a white line just inside the rim and a faint black outline on the very edge.
const DARK: DarkOptics = DarkOptics {
    tint: Some(0.62),
    tint_color: Some([40. / 255., 40. / 255., 40. / 255.]),
    border_color: Some([1., 1., 1.]),
    border_alpha: Some(0.45),
    outline_color: Some([0., 0., 0.]),
    outline_alpha: Some(0.17),
};
const BLUR: f32 = 3.;

#[derive(Clone, PartialEq)]
pub struct GlassCard {
    elements: Vec<Element>,
    width: Size,
    height: Size,
    radius: f32,
    tint: Option<f32>,
    blur: f32,
    padding: Gaps,
    spacing: f32,
    optics: Option<GlassOptics>,
    key: DiffKey,
}

impl GlassCard {
    pub fn new() -> Self {
        Self {
            elements: vec![],
            width: Size::auto(),
            height: Size::auto(),
            radius: 28.,
            tint: None,
            blur: BLUR,
            padding: Gaps::new_all(24.),
            spacing: 10.,
            optics: None,
            key: DiffKey::None,
        }
    }

    pub fn width(mut self, width: impl Into<Size>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Size>) -> Self {
        self.height = height.into();
        self
    }

    /// Corners of your own (default 28 px).
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// How much tint covers the backdrop (0–1). Default 0.85 of white on a light page, 0.62 of a dark grey on a dark one; yours applies to both.
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = Some(tint);
        self
    }

    /// How much the backdrop is frosted, in px like CSS `blur()` (default 3). 0 shows it sharp.
    pub fn blur(mut self, blur: f32) -> Self {
        self.blur = blur;
        self
    }

    pub fn padding(mut self, padding: impl Into<Gaps>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    /// Fine-tuning of the glass, merged over the card's own (fields you set win).
    pub fn optics(mut self, optics: GlassOptics) -> Self {
        self.optics = Some(optics);
        self
    }
}

impl Default for GlassCard {
    fn default() -> Self {
        Self::new()
    }
}

impl ChildrenExt for GlassCard {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.elements
    }
}

impl KeyExt for GlassCard {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// Yours over the card's own: every field you set wins.
fn merged(mine: Option<GlassOptics>, tint: Option<f32>) -> GlassOptics {
    let card = CARD_OPTICS;
    let Some(o) = mine else {
        return GlassOptics { dark: Some(DarkOptics { tint: tint.or(DARK.tint), ..DARK }), ..card };
    };
    macro_rules! pick {
        ($($f:ident),*) => { GlassOptics { $($f: o.$f.or(card.$f),)* dark: None } };
    }
    let mut m = pick!(
        tint_color, border_color, border_alpha, border_width, outline_color, outline_alpha, outline_width, frost_mix, frost_edge, saturation, clear_blur,
        clear_blur_edge, refraction, bend_mode, bend_depth, bend_curve, dispersion, magnify, zoom, rim_shine, light, rim, rim_width, bevel, fresnel, inner,
        reflection, caustic, mirror, cursor_light, shadow, shadow_softness, shadow_offset, shadow_flush
    );
    // Dark glass has its own tint, line and outline; a tint, a line or outline colour, or a line or outline opacity of yours applies to it too.
    let d = o.dark.unwrap_or_default();
    m.dark = Some(DarkOptics {
        tint_color: d.tint_color.or(DARK.tint_color),
        tint: d.tint.or(tint).or(DARK.tint),
        border_color: d.border_color.or(o.border_color).or(DARK.border_color),
        border_alpha: d.border_alpha.or(o.border_alpha).or(DARK.border_alpha),
        outline_color: d.outline_color.or(o.outline_color).or(DARK.outline_color),
        outline_alpha: d.outline_alpha.or(o.outline_alpha).or(DARK.outline_alpha),
    });
    m
}

impl Component for GlassCard {
    fn render(&self) -> impl IntoElement {
        let layer = use_glass_layer(
            GlassLayer::new()
                .tint(self.tint.unwrap_or(TINT))
                .blur(self.blur)
                .swell(false)
                .optics(merged(self.optics, self.tint)),
        );
        let mut host = rect()
            .width(self.width.clone())
            .height(self.height.clone())
            .padding(self.padding)
            .spacing(self.spacing)
            .corner_radius(self.radius);
        // The drop shadow, under the glass: drawn outside the card only.
        for (y, blur) in SHADOWS {
            host = host.shadow(Shadow::new().y(y).blur(blur).color(Color::from_af32rgb(0.08, 0, 0, 0)));
        }
        layer.wrap(host.children(self.elements.clone()))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
