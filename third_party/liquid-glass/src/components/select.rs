//! Stretch / Open: glass-select.tsx. A select whose list is one body of liquid glass with its
//! trigger: it swells out of the whole button, holds on by a neck that thins and snaps, and closes
//! by the same motion played backwards (GlassPopup, `popup.rs`).

use freya::prelude::*;

use super::{
    popup::{CHEVRON_DOWN, GlassPopup, GlassPopupOpening, GlassPopupPlacement, PopupRow},
    shared::key_of,
};
use crate::engine::StrokeIcon;

/// `GlassSelect::new("Choose a speed", ["Standard", "Express"], on_select)`: the first argument is
/// what the button shows until something is chosen (the kit's `placeholder`); `.label("Delivery")`
/// puts the kit's `label` above it.
#[derive(Clone, PartialEq)]
pub struct GlassSelect {
    placeholder: String,
    label: Option<String>,
    options: Vec<String>,
    disabled: Vec<usize>,
    selected: Option<usize>,
    on_select: EventHandler<usize>,
    width: f32,
    menu: bool,
    open: Option<State<bool>>,
    key: DiffKey,
}

impl GlassSelect {
    pub fn new(
        placeholder: impl Into<String>,
        options: impl IntoIterator<Item = impl Into<String>>,
        on_select: impl Into<EventHandler<usize>>,
    ) -> Self {
        Self {
            placeholder: placeholder.into(),
            label: None,
            options: options.into_iter().map(Into::into).collect(),
            disabled: vec![],
            selected: None,
            on_select: on_select.into(),
            // `w-64`.
            width: 256.,
            menu: false,
            open: None,
            key: DiffKey::None,
        }
    }

    /// The name above the button (`SelectLabel`).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    /// An option that cannot be chosen (`disabled: true`).
    pub fn disabled(mut self, option: usize) -> Self {
        self.disabled.push(option);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Open or shut from outside (the kit's controlled `open`).
    pub fn open(mut self, open: State<bool>) -> Self {
        self.open = Some(open);
        self
    }

    /// A menu of actions: the button keeps its label and no option is marked.
    /// Kept for the gallery; [`super::GlassDropdownMenu`] is the kit's menu.
    pub fn menu(mut self) -> Self {
        self.menu = true;
        self
    }
}

impl KeyExt for GlassSelect {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassSelect {
    fn render(&self) -> impl IntoElement {
        let text = match self.selected {
            Some(i) if !self.menu => self.options.get(i).cloned().unwrap_or_default(),
            _ => self.placeholder.clone(),
        };
        let items = self
            .options
            .iter()
            .enumerate()
            .map(|(i, option)| {
                let on_select = self.on_select.clone();
                PopupRow {
                    disabled: self.disabled.contains(&i),
                    // `data-[selected]:font-semibold`, `dark:data-[highlighted]:bg-white/12`.
                    bold: !self.menu && self.selected == Some(i),
                    highlight: 31,
                    on_select: Some(EventHandler::new(move |()| on_select.call(i))),
                    ..PopupRow::new(i, option.clone())
                }
                .into()
            })
            .collect();
        let popup = GlassPopup {
            open: self.open,
            text,
            trailing: Some(StrokeIcon::new(CHEVRON_DOWN, 16., 2.).color((255, 255, 255, 153)).into()),
            width: Some(self.width),
            // `h-12 pr-4 pl-5 justify-between text-[15px] font-medium`.
            height: 48.,
            padding: (20., 16.),
            between: true,
            a11y_name: self.label.clone().unwrap_or_else(|| self.placeholder.clone()),
            items,
            // `sideOffset={12}`, as wide as its anchor (`matchWidth`), `rounded-3xl p-1.5`.
            placement: GlassPopupPlacement::Below(12.),
            ..GlassPopup::new(GlassPopupOpening::Stretch)
        };
        // `flex w-64 flex-col gap-2`, the label `text-sm font-medium`.
        rect()
            .width(Size::px(self.width))
            .spacing(8.)
            .maybe_child(self.label.clone().map(|l| rect().font_size(14.).font_weight(FontWeight::MEDIUM).color(Color::WHITE).child(l)))
            .child(popup)
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
