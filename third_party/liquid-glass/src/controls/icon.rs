//! controls/Icon.tsx: the controls' 24 × 24 stroke icons, drawn with the engine's `StrokeIcon`.
//! The web's `<circle>`s are written here as two arcs each.

use crate::engine::StrokeIcon;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconName {
    Sun,
    Moon,
    Plus,
    Minus,
    Check,
    Close,
    Search,
    ArrowRight,
    ChevronDown,
    Settings,
    Bell,
    Volume,
    Sparkle,
}

impl IconName {
    pub fn paths(self) -> &'static [&'static str] {
        match self {
            Self::Sun => &[
                "M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0",
                "M12 2.5v2M12 19.5v2M4.6 4.6l1.4 1.4M18 18l1.4 1.4M2.5 12h2M19.5 12h2M4.6 19.4 6 18M18 6l1.4-1.4",
            ],
            Self::Moon => &["M20.5 14.2A8.5 8.5 0 0 1 9.8 3.5a8.5 8.5 0 1 0 10.7 10.7Z"],
            Self::Plus => &["M12 5v14M5 12h14"],
            Self::Minus => &["M5 12h14"],
            Self::Check => &["m5 12.5 4.5 4.5L19 7.5"],
            Self::Close => &["M6 6l12 12M18 6 6 18"],
            Self::Search => &["M4.5 11a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0 -13 0", "m16 16 4.5 4.5"],
            Self::ArrowRight => &["M4.5 12h15M13.5 6l6 6-6 6"],
            Self::ChevronDown => &["m6 9 6 6 6-6"],
            Self::Settings => &[
                "M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0",
                "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.6 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.6a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z",
            ],
            Self::Bell => &["M18 8.5a6 6 0 1 0-12 0c0 7-3 8.5-3 8.5h18s-3-1.5-3-8.5Z", "M13.7 20.5a2 2 0 0 1-3.4 0"],
            Self::Volume => &["M11 5 6 9H2.5v6H6l5 4V5Z", "M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13"],
            Self::Sparkle => &["M12 3c.6 4.6 2.4 6.4 7 7-4.6.6-6.4 2.4-7 7-.6-4.6-2.4-6.4-7-7 4.6-.6 6.4-2.4 7-7Z"],
        }
    }

    /// `<Icon name size strokeWidth={2}>`.
    pub fn icon(self, size: f32) -> StrokeIcon {
        StrokeIcon::new(self.paths(), size, 2.)
    }
}

#[cfg(test)]
mod tests {
    use super::IconName::*;

    #[test]
    fn every_path_parses() {
        for name in [Sun, Moon, Plus, Minus, Check, Close, Search, ArrowRight, ChevronDown, Settings, Bell, Volume, Sparkle] {
            for d in name.paths() {
                assert!(skia_safe::utils::parse_path::from_svg(d).is_some(), "{name:?}: {d}");
            }
        }
    }
}
