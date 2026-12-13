//! Morph: glass-popover.tsx. A small surface its button unfolds into, right where the button is:
//! round all the way, a little past it, then settled; the button lets go of its label, the content
//! fades up and comes into focus inside. Closing: the content goes first, the surface slides back
//! into the button, and its label comes back letter by letter (GlassPopup with `Morph`, `popup.rs`).

use freya::prelude::*;

use super::{
    popup::{GlassPopup, GlassPopupFrom, GlassPopupOpening, GlassPopupPlacement, PopupRow},
    shared::key_of,
};

/// A button that closes the popover (GlassPopoverClose, `variant="quiet"`): `on_press` runs as it does.
#[derive(Clone, PartialEq)]
pub struct GlassPopoverClose {
    icon: Option<Element>,
    label: String,
    on_press: Option<EventHandler<()>>,
}

impl GlassPopoverClose {
    pub fn new(label: impl Into<String>) -> Self {
        Self { icon: None, label: label.into(), on_press: None }
    }

    pub fn icon(mut self, icon: impl Into<Element>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn on_press(mut self, f: impl Into<EventHandler<()>>) -> Self {
        self.on_press = Some(f.into());
        self
    }
}

/// `GlassPopover::new("Remind me").title(..).description(..).close(GlassPopoverClose::new(..))`.
#[derive(Clone, PartialEq)]
pub struct GlassPopover {
    leading: Option<Element>,
    label: String,
    title: String,
    description: String,
    closes: Vec<GlassPopoverClose>,
    from: GlassPopupFrom,
    open: Option<State<bool>>,
    key: DiffKey,
}

impl GlassPopover {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            leading: None,
            label: label.into(),
            title: String::new(),
            description: String::new(),
            closes: vec![],
            from: GlassPopupFrom::Bottom,
            open: None,
            key: DiffKey::None,
        }
    }

    /// The button's icon, before its label.
    pub fn leading(mut self, icon: impl Into<Element>) -> Self {
        self.leading = Some(icon.into());
        self
    }

    /// Names the popover (GlassPopoverTitle).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Says what it is for (GlassPopoverDescription).
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn close(mut self, close: GlassPopoverClose) -> Self {
        self.closes.push(close);
        self
    }

    /// Which way it comes into place (default `Bottom`: the button is thrown up).
    pub fn from(mut self, from: GlassPopupFrom) -> Self {
        self.from = from;
        self
    }

    pub fn open(mut self, open: State<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl KeyExt for GlassPopover {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for GlassPopover {
    fn render(&self) -> impl IntoElement {
        // Title `px-1 text-base font-semibold tracking-tight`, description `-mt-2 px-1 text-sm leading-relaxed opacity-70`.
        let head = rect()
            .width(Size::fill())
            .padding((0., 4.))
            .spacing(4.)
            .child(rect().font_size(16.).font_weight(FontWeight::SEMI_BOLD).child(self.title.clone()))
            .child(paragraph().width(Size::fill()).font_size(14.).line_height(1.625).color((255, 255, 255, 179)).span(self.description.clone()));
        // `flex flex-col gap-1.5` of `justify-start px-4` quiet buttons.
        let buttons = rect().width(Size::fill()).spacing(6.).children(
            self.closes
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    PopupRow { leading: c.icon.clone(), pill: true, on_select: c.on_press.clone(), ..PopupRow::new(i, c.label.clone()) }.into()
                })
                .collect::<Vec<Element>>(),
        );
        GlassPopup {
            from: self.from,
            open: self.open,
            leading: self.leading.clone(),
            text: self.label.clone(),
            spell: true,
            // `h-12 px-5 text-[15px] font-medium gap-2`.
            height: 48.,
            padding: (20., 20.),
            a11y_name: self.label.clone(),
            items: vec![head.into(), buttons.into()],
            // Centred over the button (`over="center"`), `w-72 rounded-[26px] p-4`, `flex flex-col gap-3`.
            placement: GlassPopupPlacement::Over,
            list_width: Some(288. - 32.),
            list_gap: 12.,
            surface_padding: 16.,
            radius: 26.,
            ..GlassPopup::new(GlassPopupOpening::Morph)
        }
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
