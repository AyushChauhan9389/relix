//! controls/glass/tokens.ts: theme colours shared by every canvas glass control; light/dark
//! match the hero slider.

/// `GlassThemeName`. The web follows the page (`data-theme`, `class="dark"`); natively there is no
/// page theme, so each control takes one (dark by default, as this crate's pages are).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GlassTheme {
    Light,
    #[default]
    Dark,
}

/// `GlassTokens`, as 0xRRGGBB (and `well` with its alpha, 0..1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GlassTokens {
    /// Page colour the glass refracts where nothing is drawn beneath it.
    pub surface: u32,
    pub track: u32,
    pub accent: u32,
    pub accent_deep: u32,
    pub frost_center: u32,
    pub frost_edge: u32,
    pub text: u32,
    pub text_muted: u32,
    pub well: (u32, f32),
}

pub const LIGHT: GlassTokens = GlassTokens {
    surface: 0xdedfe2,
    track: 0xc6c5c9,
    accent: 0x3291ff,
    accent_deep: 0x02458f,
    frost_center: 0xf9fafc,
    frost_edge: 0xe2e4e9,
    text: 0x1d1d1f,
    text_muted: 0x6e6e75,
    well: (0x000000, 0.055),
};

pub const DARK: GlassTokens = GlassTokens {
    surface: 0x17181c,
    track: 0x34353b,
    accent: 0x3291ff,
    accent_deep: 0x02458f,
    frost_center: 0x2a2c31,
    frost_edge: 0x1c1d21,
    text: 0xf5f5f7,
    text_muted: 0x8d8d95,
    well: (0xffffff, 0.06),
};

pub fn glass_tokens(theme: GlassTheme) -> &'static GlassTokens {
    match theme {
        GlassTheme::Light => &LIGHT,
        GlassTheme::Dark => &DARK,
    }
}

/// `hexToRgb`: 0..1 channels.
pub fn hex_to_rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 255) as f32 / 255., ((hex >> 8) & 255) as f32 / 255., (hex & 255) as f32 / 255.]
}
