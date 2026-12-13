//! Grow: glass-menu.tsx. A menu its button grows into: pressed, the button's outline pours towards
//! where the menu lies, the label goes, and the items show as the glass opens over them. Closing
//! runs the same path back (GlassPopup with `Grow`, `popup.rs`).

use freya::prelude::*;

use super::{
    popup::{CHEVRON_RIGHT, GlassPopup, GlassPopupOpening, GlassPopupPlacement, PopupCtx, PopupRow, separator, surface_card},
    shared::key_of,
};
use crate::engine::{Spring, StrokeIcon, use_spring};

/// An action in a menu (GlassMenuItem, GlassDropdownMenuItem): pressing it runs `on_select` and
/// closes the menu. With `.sub(..)` it is a submenu's row (GlassMenuSubTrigger) instead.
#[derive(Clone, PartialEq)]
pub struct GlassMenuItem {
    icon: Option<Element>,
    label: String,
    destructive: bool,
    disabled: bool,
    on_select: Option<EventHandler<()>>,
    sub: Vec<GlassMenuItem>,
}

impl GlassMenuItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self { icon: None, label: label.into(), destructive: false, disabled: false, on_select: None, sub: vec![] }
    }

    /// Its leading icon (16 px: a [`StrokeIcon`]).
    pub fn icon(mut self, icon: impl Into<Element>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Paints it red.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    pub fn on_select(mut self, f: impl Into<EventHandler<()>>) -> Self {
        self.on_select = Some(f.into());
        self
    }

    /// The submenu this row opens, on hover (GlassMenuSub).
    pub fn sub(mut self, items: impl IntoIterator<Item = GlassMenuItem>) -> Self {
        self.sub = items.into_iter().collect();
        self
    }

    pub(crate) fn row(&self, index: usize) -> Element {
        if !self.sub.is_empty() {
            return SubRow { index, item: self.clone() }.into();
        }
        PopupRow {
            leading: self.icon.clone(),
            destructive: self.destructive,
            disabled: self.disabled,
            on_select: self.on_select.clone(),
            ..PopupRow::new(index, self.label.clone())
        }
        .into()
    }
}

/// What a menu's list holds: items and hairlines.
#[derive(Clone, PartialEq)]
pub enum GlassMenuEntry {
    Item(GlassMenuItem),
    Separator,
}

impl From<GlassMenuItem> for GlassMenuEntry {
    fn from(item: GlassMenuItem) -> Self {
        Self::Item(item)
    }
}

pub(crate) fn entries(entries: &[GlassMenuEntry]) -> Vec<Element> {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| match e {
            GlassMenuEntry::Item(item) => item.row(i),
            GlassMenuEntry::Separator => separator(),
        })
        .collect()
}

/// A menu its button's glass grows into. The button's face is `icon` (round it for a single icon:
/// the default, `w-12 px-0`) or a label.
#[derive(Clone, PartialEq)]
pub struct GlassMenu {
    icon: Option<Element>,
    label: String,
    a11y_name: String,
    entries: Vec<GlassMenuEntry>,
    open: Option<State<bool>>,
    key: DiffKey,
}

impl GlassMenu {
    /// `a11y_name`: what the button is called (`aria-label`).
    pub fn new(a11y_name: impl Into<String>) -> Self {
        Self { icon: None, label: String::new(), a11y_name: a11y_name.into(), entries: vec![], open: None, key: DiffKey::None }
    }

    pub fn icon(mut self, icon: impl Into<Element>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// A label on the button instead of (or beside) its icon.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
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

    pub fn open(mut self, open: State<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl KeyExt for GlassMenu {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassMenu {
    fn render(&self) -> impl IntoElement {
        let round = self.label.is_empty();
        GlassPopup {
            open: self.open,
            leading: self.icon.clone(),
            text: self.label.clone(),
            // `h-12 px-5 text-[15px] font-medium`; `w-12 px-0` for a single icon.
            width: round.then_some(48.),
            height: 48.,
            padding: if round { (0., 0.) } else { (20., 20.) },
            a11y_name: self.a11y_name.clone(),
            items: entries(&self.entries),
            // `side="bottom" sideOffset={8}`, the demo's `align="center"`, `min-w-44 rounded-3xl p-1.5`.
            placement: GlassPopupPlacement::Below(8.),
            list_width: Some(176. - 12.),
            ..GlassPopup::new(GlassPopupOpening::Grow)
        }
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

/// A submenu's row and, while the pointer is on it or in it, the card beside it: the same glass
/// as the menu's (`SURFACE_CARD`), fading in where it lies.
#[derive(Clone, PartialEq)]
struct SubRow {
    index: usize,
    item: GlassMenuItem,
}

impl Component for SubRow {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<PopupCtx>();
        let index = self.index;
        let mine = (index + 1) * 1000;
        let shown = (ctx.open)() && (ctx.hovered)().is_some_and(|h| h == index || h / 1000 == index + 1);
        // shortcut: the card's CSS transition (150 ms in, 100 ms out, cubic-bezier(0.23, 1, 0.32, 1))
        // is a critically damped spring of about the same time.
        let t = use_spring(if shown { 1. } else { 0. }, Spring { omega: if shown { 30. } else { 45. }, zeta: 1. });
        let row = PopupRow {
            leading: self.item.icon.clone(),
            trailing: Some(rect().opacity(0.5).child(StrokeIcon::new(CHEVRON_RIGHT, 16., 2.)).into()),
            held: shown,
            closes: false,
            on_select: None,
            ..PopupRow::new(index, self.item.label.clone())
        };
        let rows = self
            .item
            .sub
            .iter()
            .enumerate()
            .map(|(i, item)| {
                PopupRow {
                    leading: item.icon.clone(),
                    destructive: item.destructive,
                    disabled: item.disabled,
                    on_select: item.on_select.clone(),
                    ..PopupRow::new(mine + i, item.label.clone())
                }
                .into()
            })
            .collect::<Vec<Element>>();
        let mut stay = ctx.hovered;
        // `p-1.5` around its rows of 40 px: the card's height, which its lens is drawn for.
        let height = rows.len() as f32 * 40. + 12.;
        // `sideOffset={14} alignOffset={-6}`: 8 px clear of the menu's edge, the first rows level.
        let card = surface_card(176., height, 24.).wrap(
            rect()
                .position(Position::new_absolute().left(164. + 14.).top(-6.))
                .width(Size::px(176.))
                .height(Size::px(height))
                .padding(6.)
                .corner_radius(24.)
                .opacity(t.clamp(0., 1.))
                .scale(0.97 + 0.03 * t.clamp(0., 1.))
                .color(Color::WHITE)
                .on_pointer_enter(move |_| stay.set(Some(mine)))
                .children(rows),
        );
        rect().width(Size::fill()).child(row).maybe_child((t > 0.01).then_some(card))
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::None.or(self.default_key())
    }
}
