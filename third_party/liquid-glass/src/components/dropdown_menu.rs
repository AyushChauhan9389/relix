//! Stretch / Open: glass-dropdown-menu.tsx. A menu of actions that is one body of liquid glass with
//! the control that opens it: the list swells out of the control on a neck that thins and snaps
//! (GlassPopup, `popup.rs`), or with `over` the control itself unfolds into the menu.

use freya::prelude::*;

use super::{
    menu::{GlassMenuEntry, entries},
    popup::{GlassPopup, GlassPopupFrom, GlassPopupOpening, GlassPopupPlacement},
    shared::key_of,
};

/// The control unfolds into the menu (Popover's opening): it lies around the control.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlassDropdownOver {
    Center,
}

/// A dropdown menu: `GlassDropdownMenu::new("Options").trailing(chevron).item(GlassMenuItem::new("Rename"))`.
#[derive(Clone, PartialEq)]
pub struct GlassDropdownMenu {
    label: String,
    leading: Option<Element>,
    trailing: Option<Element>,
    entries: Vec<GlassMenuEntry>,
    over: Option<GlassDropdownOver>,
    from: GlassPopupFrom,
    open: Option<State<bool>>,
    key: DiffKey,
}

impl GlassDropdownMenu {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            leading: None,
            trailing: None,
            entries: vec![],
            over: None,
            from: GlassPopupFrom::Top,
            open: None,
            key: DiffKey::None,
        }
    }

    pub fn leading(mut self, icon: impl Into<Element>) -> Self {
        self.leading = Some(icon.into());
        self
    }

    pub fn trailing(mut self, icon: impl Into<Element>) -> Self {
        self.trailing = Some(icon.into());
        self
    }

    pub fn item(mut self, item: impl Into<GlassMenuEntry>) -> Self {
        self.entries.push(item.into());
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(GlassMenuEntry::Separator);
        self
    }

    /// The control itself unfolds into the menu (`over="center"`). Left out, the list swells out of
    /// the control on a neck.
    pub fn over(mut self, over: GlassDropdownOver) -> Self {
        self.over = Some(over);
        self
    }

    /// With `over`: which way the menu comes into place (default `Top`).
    pub fn from(mut self, from: GlassPopupFrom) -> Self {
        self.from = from;
        self
    }

    pub fn open(mut self, open: State<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl KeyExt for GlassDropdownMenu {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassDropdownMenu {
    fn render(&self) -> impl IntoElement {
        let over = self.over.is_some();
        GlassPopup {
            from: self.from,
            open: self.open,
            leading: self.leading.clone(),
            text: self.label.clone(),
            trailing: self.trailing.clone(),
            // With `over` the label leaves, and its text comes back letter by letter.
            spell: over,
            // The demo's `h-12 px-6 text-[15px]` on `font-semibold gap-2`.
            height: 48.,
            padding: (24., 24.),
            font_weight: FontWeight::SEMI_BOLD,
            a11y_name: self.label.clone(),
            items: entries(&self.entries),
            // `sideOffset={over ? 0 : 12}` (centred over the control with `over`), `min-w-44 rounded-3xl p-1.5`.
            placement: if over { GlassPopupPlacement::Over } else { GlassPopupPlacement::Below(12.) },
            list_width: Some(176. - 12.),
            ..GlassPopup::new(if over { GlassPopupOpening::Morph } else { GlassPopupOpening::Stretch })
        }
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
