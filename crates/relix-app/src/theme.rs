//! Relix's themes, picked in Settings: a layout (Netflix: top bar and hero; Stremio: icon sidebar
//! and titled posters) and its colours. Built-in ones, and the viewer's own ([`Custom`]).

use std::cell::Cell;

use freya::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Netflix,
    Stremio,
}

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Rgb,
    /// Cards: addons, streams, account boxes.
    pub surface: Rgb,
    /// Secondary buttons and inactive chips.
    pub raised: Rgb,
    pub border: Rgb,
    /// Image placeholders.
    pub placeholder: Rgb,
    /// Progress bar track.
    pub track: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    /// The title page's episodes/streams panel.
    pub panel: (u8, u8, u8, f32),
    /// The main call to action (Play): background and text.
    pub cta: (Rgb, Rgb),
    /// Other main buttons (Sign in, Install): background and text.
    pub primary: (Rgb, Rgb),
    /// The button beside Play (My List, More Info).
    pub secondary: (u8, u8, u8, f32),
    /// Poster and card corners.
    pub radius: f32,
    /// Space above page content (the top bar floats over it).
    pub top: f32,
    /// Stremio layout: icon sidebar plus a search bar on top, titles under posters.
    pub sidebar: bool,
    /// Home opens with the featured titles slider.
    pub hero: bool,
    /// Bars, buttons and panels are glass over the page (glass.rs), not painted.
    pub glass: bool,
}

const NETFLIX: Palette = Palette {
    bg: (20, 20, 20),
    surface: (32, 32, 32),
    raised: (60, 60, 60),
    border: (40, 40, 40),
    placeholder: (38, 38, 38),
    track: (90, 90, 90),
    muted: (170, 170, 170),
    accent: (229, 9, 20),
    panel: (12, 12, 12, 0.82),
    cta: ((255, 255, 255), (0, 0, 0)),
    primary: ((229, 9, 20), (255, 255, 255)),
    secondary: (109, 109, 110, 0.7),
    radius: 4.,
    top: 100.,
    sidebar: false,
    hero: true,
    glass: false,
};

/// Black and greys; Stremio's purple only on Play and progress.
const STREMIO: Palette = Palette {
    bg: (0, 0, 0),
    surface: (22, 22, 22),
    raised: (40, 40, 40),
    border: (28, 28, 28),
    placeholder: (26, 26, 26),
    track: (64, 64, 64),
    muted: (150, 150, 150),
    accent: (123, 91, 245),
    panel: (16, 16, 16, 0.88),
    cta: ((123, 91, 245), (255, 255, 255)),
    primary: ((255, 255, 255), (0, 0, 0)),
    secondary: (40, 40, 40, 1.),
    radius: 10.,
    top: 88.,
    sidebar: true,
    hero: false,
    glass: false,
};

/// Errors and the 18+ badge, in every look.
pub const ERROR: Rgb = (229, 9, 20);

thread_local! {
    static CURRENT: Cell<Palette> = const { Cell::new(NETFLIX) };
    static PHONE: Cell<bool> = const { Cell::new(false) };
}

/// Whether a window of this size (logical pixels) gets the phone layout: any phone, either way up.
pub fn is_phone_size(w: f32, h: f32) -> bool {
    w < 700. || h < 500.
}

/// The phone layout: bottom tabs, small posters, stacked pages. Shell sets it from the window size
/// and remounts every page when it changes, so reading it while rendering is always current.
pub fn phone() -> bool {
    PHONE.with(Cell::get)
}

pub fn set_phone(phone: bool) {
    PHONE.with(|p| p.set(phone));
}

/// The phone layout's top bar height.
pub const PHONE_BAR_H: f32 = 52.;

/// Pages' left and right margin.
pub fn side() -> f32 {
    if phone() { 16. } else { 48. }
}

/// Space above page content, under the top bar that floats over it.
pub fn top() -> f32 {
    if phone() { PHONE_BAR_H + 12. } else { theme().top }
}

/// The theme in use. Shell remounts every page when it changes, so reading it while rendering is
/// always current.
pub fn theme() -> Palette {
    CURRENT.with(Cell::get)
}

pub fn palette(look: Look) -> Palette {
    match look {
        Look::Netflix => NETFLIX,
        Look::Stremio => STREMIO,
    }
}

pub fn set_palette(p: Palette) {
    CURRENT.with(|c| c.set(p));
}

/// Freya's built-in widgets (inputs, switches, sliders) in the theme's colours.
pub fn widgets(p: &Palette) -> Theme {
    let mut t = dark_theme();
    t.colors.primary = p.accent.into();
    t.colors.background = p.bg.into();
    t
}

/// A theme of the viewer's own: a layout and the colours they picked (Settings, themes.rs). Saved
/// under "themes" and synced. The minor colours follow from these ([`Custom::palette`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Custom {
    pub name: String,
    pub layout: Look,
    pub bg: Rgb,
    pub surface: Rgb,
    pub raised: Rgb,
    pub border: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub cta: (Rgb, Rgb),
    pub primary: (Rgb, Rgb),
    pub radius: f32,
    /// How its top bar or sidebar looks (home::top_bar_styles, home::sidebar_styles); empty is
    /// the layout's first style.
    #[serde(default)]
    pub nav: String,
    /// The featured titles slider on Home; unset is the layout's way (top bar: on, sidebar: off).
    #[serde(default)]
    pub hero: Option<bool>,
    /// Liquid Glass: its bars, buttons and panels are glass (glass.rs). A copy of that theme keeps it.
    #[serde(default)]
    pub glass: bool,
}

/// Text is white everywhere, so the colours behind it stay at most this bright (HSV value).
pub const MAX_BG: f32 = 0.32;

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

impl Custom {
    /// A look's colours, as the starting point of a new theme.
    pub fn of(name: &str, p: &Palette) -> Self {
        let layout = if p.sidebar { Look::Stremio } else { Look::Netflix };
        Custom { name: name.to_owned(), layout, bg: p.bg, surface: p.surface, raised: p.raised, border: p.border, muted: p.muted, accent: p.accent, cta: p.cta, primary: p.primary, radius: p.radius, nav: String::new(), hero: None, glass: false }
    }

    pub fn palette(&self) -> Palette {
        let base = palette(self.layout);
        Palette {
            bg: self.bg,
            surface: self.surface,
            raised: self.raised,
            border: self.border,
            placeholder: mix(self.surface, self.raised, 0.25),
            track: mix(self.raised, (255, 255, 255), 0.15),
            muted: self.muted,
            accent: self.accent,
            panel: { let c = mix(self.bg, (0, 0, 0), 0.4); (c.0, c.1, c.2, base.panel.3) },
            cta: self.cta,
            primary: self.primary,
            secondary: (self.raised.0, self.raised.1, self.raised.2, base.secondary.3),
            radius: self.radius.clamp(0., 24.),
            top: base.top,
            sidebar: base.sidebar,
            hero: self.hero(),
            glass: self.glass,
        }
    }

    /// Whether Home opens with the featured titles slider.
    pub fn hero(&self) -> bool {
        self.hero.unwrap_or(self.layout == Look::Netflix)
    }
}

/// The built-in themes: id, name, and what they look like. The first two are the layouts' own.
pub fn built_in() -> Vec<(&'static str, Custom)> {
    let dark = |name: &str, layout, bg, surface, raised, border, accent: Rgb| Custom {
        bg, surface, raised, border, accent,
        cta: (accent, (255, 255, 255)),
        primary: (accent, (255, 255, 255)),
        ..Custom::of(name, &palette(layout))
    };
    let nav = |t: Custom, nav: &str| Custom { nav: nav.into(), ..t };
    vec![
        ("netflix", nav(Custom::of("Netflix", &NETFLIX), "clear")),
        ("stremio", nav(Custom::of("Stremio", &STREMIO), "rail")),
        ("ocean", nav(dark("Ocean", Look::Netflix, (10, 18, 30), (18, 30, 48), (34, 52, 78), (26, 40, 62), (56, 152, 255)), "liquid")),
        ("forest", nav(dark("Forest", Look::Stremio, (10, 20, 14), (18, 32, 24), (34, 56, 42), (26, 42, 32), (52, 199, 120)), "floating")),
        ("midnight", nav(dark("Midnight", Look::Netflix, (0, 0, 0), (14, 14, 14), (34, 34, 34), (24, 24, 24), (255, 176, 32)), "islands")),
        // Glass over the artwork: a white Play, everything else clear, rounder corners.
        ("glass", Custom {
            glass: true,
            cta: ((255, 255, 255), (0, 0, 0)),
            radius: 14.,
            ..nav(dark("Liquid Glass", Look::Netflix, (8, 10, 16), (20, 24, 34), (44, 50, 64), (30, 35, 48), (10, 132, 255)), "liquid")
        }),
    ]
}

/// A theme's full colours: the two layouts' own themes are exactly their palettes.
pub fn palette_for(id: &str, t: &Custom) -> Palette {
    match id {
        "netflix" => NETFLIX,
        "stremio" => STREMIO,
        // A copy of a built-in may differ only in the slider; it keeps the built-in's exact colours.
        _ => t.palette(),
    }
}

/// The theme saved as `id`: a built-in, or the viewer's own (`custom` looks it up). An unknown id
/// (a theme deleted on another device) falls back to `look`'s own colours.
pub fn resolve(id: &str, look: Look, custom: impl FnOnce(&str) -> Option<Custom>) -> (String, Custom) {
    if let Some((id, t)) = built_in().into_iter().find(|(b, _)| *b == id) {
        return (id.to_owned(), t);
    }
    match custom(id) {
        Some(t) => (id.to_owned(), t),
        None => {
            let id = if look == Look::Stremio { "stremio" } else { "netflix" };
            (id.to_owned(), Custom::of(if look == Look::Stremio { "Stremio" } else { "Netflix" }, &palette(look)))
        }
    }
}

pub fn rgb_to_hsv((r, g, b): Rgb) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255., g as f32 / 255., b as f32 / 255.);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0. {
        0.
    } else if max == r {
        60. * ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        60. * ((b - r) / d + 2.)
    } else {
        60. * ((r - g) / d + 4.)
    };
    (h, if max == 0. { 0. } else { d / max }, max)
}

pub fn hsv_to_rgb((h, s, v): (f32, f32, f32)) -> Rgb {
    let c = v * s;
    let x = c * (1. - ((h / 60.).rem_euclid(2.) - 1.).abs());
    let (r, g, b) = match (h.rem_euclid(360.) / 60.) as u8 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let to = |f: f32| ((f + v - c) * 255.).round() as u8;
    (to(r), to(g), to(b))
}

/// "#1a2b3c" or "1a2b3c".
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

pub fn hex((r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_hsv_and_hex() {
        for c in [(229, 9, 20), (0, 0, 0), (255, 255, 255), (18, 30, 48), (123, 91, 245), (52, 199, 120)] {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(c)), c);
            assert_eq!(parse_hex(&hex(c)), Some(c));
        }
        assert_eq!(parse_hex("E50914"), Some((229, 9, 20)));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
    }

    #[test]
    fn themes_resolve_and_fall_back() {
        assert_eq!(resolve("ocean", Look::Stremio, |_| None).1.name, "Ocean");
        let mine = Custom { name: "Mine".into(), ..Custom::of("", &STREMIO) };
        assert_eq!(resolve("c1", Look::Netflix, |_| Some(mine.clone())), ("c1".to_owned(), mine));
        // Deleted on another device: the layout's own colours.
        assert_eq!(resolve("gone", Look::Stremio, |_| None).0, "stremio");
        // The built-in layouts' themes are exactly their palettes.
        assert_eq!(built_in()[0].1.palette().accent, NETFLIX.accent);
        assert!(built_in().iter().all(|(_, t)| rgb_to_hsv(t.bg).2 <= MAX_BG && rgb_to_hsv(t.raised).2 <= MAX_BG));
    }
}
