//! The Liquid Glass theme's glass: bars, buttons and panels drawn as glass that bends the page
//! behind them (the `liquid-glass` crate, third_party/liquid-glass), where other themes paint a
//! colour. The web version has no such glass: there the theme keeps its painted look.

use std::sync::atomic::{AtomicU8, Ordering};

use freya::prelude::*;

use crate::theme::{Rgb, rgb_to_hsv, theme};

/// Whether the theme in use draws its surfaces as glass: its theme, on a GPU. Until the first
/// frame has told which ([`Probe`]), and on software OpenGL, the theme keeps its painted look.
pub fn on() -> bool {
    theme().glass && GPU.load(Ordering::Relaxed) == HARDWARE
}

/// What draws the window: not known before the first frame, then a GPU or software OpenGL.
static GPU: AtomicU8 = AtomicU8::new(0);
const HARDWARE: u8 = 1;
const SOFTWARE: u8 = 2;

/// Finds out, with the first frame, whether a GPU draws the window, and says so through `found`
/// (true: glass can be drawn). On software OpenGL (no working driver) the glass's shaders take
/// minutes to compile, on the UI thread: Relix sat on a black window.
#[cfg(not(target_os = "emscripten"))]
pub fn probe(found: tokio::sync::mpsc::UnboundedSender<bool>) -> Element {
    use freya_core::elements::rect::RectElement;
    let Element::Element { key, element, elements } = rect().width(Size::px(1.)).height(Size::px(1.)).position(Position::new_absolute().top(0.).left(0.)).into() else {
        unreachable!("rect() is an element")
    };
    let rect: RectElement = Rect::try_downcast(element.as_ref()).expect("rect() is a RectElement");
    Element::Element { key, element: std::rc::Rc::new(Probe { rect, found }), elements }
}

#[cfg(not(target_os = "emscripten"))]
#[derive(Clone)]
struct Probe {
    rect: freya_core::elements::rect::RectElement,
    found: tokio::sync::mpsc::UnboundedSender<bool>,
}

#[cfg(not(target_os = "emscripten"))]
impl PartialEq for Probe {
    fn eq(&self, other: &Self) -> bool {
        self.rect == other.rect
    }
}

#[cfg(not(target_os = "emscripten"))]
impl freya_core::element::ElementExt for Probe {
    fn changed(&self, other: &std::rc::Rc<dyn freya_core::element::ElementExt>) -> bool {
        (other.as_ref() as &dyn std::any::Any).downcast_ref::<Self>().is_none_or(|o| o != self)
    }

    fn diff(&self, other: &std::rc::Rc<dyn freya_core::element::ElementExt>) -> freya_core::tree::DiffModifies {
        match (other.as_ref() as &dyn std::any::Any).downcast_ref::<Self>() {
            Some(o) => self.rect.diff(&(std::rc::Rc::new(o.rect.clone()) as std::rc::Rc<dyn freya_core::element::ElementExt>)),
            None => freya_core::tree::DiffModifies::all(),
        }
    }

    fn layout(&'_ self) -> std::borrow::Cow<'_, LayoutData> {
        self.rect.layout()
    }

    fn style(&'_ self) -> std::borrow::Cow<'_, StyleState> {
        self.rect.style()
    }

    fn render(&self, _: RenderContext) {
        if GPU.load(Ordering::Relaxed) != 0 {
            return;
        }
        // The window's OpenGL context is current while it draws.
        let renderer = crate::video::gl_renderer();
        let hardware = !renderer.is_empty() && !crate::video::is_software(&renderer);
        crate::log!("glass: GPU {renderer}{}", if hardware { "" } else { "; software rendering, so the Liquid Glass theme is painted" });
        GPU.store(if hardware { HARDWARE } else { SOFTWARE }, Ordering::Relaxed);
        let _ = self.found.send(hardware);
    }
}

/// What a piece of glass is for: the kit's component it is made as.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The top bar and the sidebar: the kit's card, thinner, so artwork shows through it.
    Bar,
    /// A button of clear glass, or of glass in the button's colour ([`Kind::button`]): the kit's
    /// button, which swells under the pointer, grows when pressed and follows a held drag.
    Clear,
    Tinted(Rgb),
    /// A chip in a row of many: the kit's tinted button, kept in its place when dragged.
    Chip(Rgb),
    /// A sheet that holds text (the title page's streams and episodes, the search field): the
    /// kit's card.
    Panel,
}

impl Kind {
    /// A button painted `bg` in other themes: the greys (My List, Cancel) become clear glass, the
    /// colours and white (Play, Sign in) glass of that colour.
    pub fn button(bg: Color) -> Self {
        let c = (bg.r(), bg.g(), bg.b());
        let (_, s, v) = rgb_to_hsv(c);
        if s < 0.25 && v < 0.6 { Kind::Clear } else { Kind::Tinted(c) }
    }
}

/// `el`, with all it holds, as a piece of the kit's glass with `radius` corners: the same layout
/// and events, drawn and moved by the kit ([`Piece`]). Only with the theme's glass [`on`].
#[cfg(not(target_os = "emscripten"))]
pub fn wrap(el: Rect, kind: Kind, radius: f32) -> Element {
    Piece { host: Host(el.corner_radius(radius)), kind }.into_element()
}

#[cfg(target_os = "emscripten")]
pub fn wrap(el: Rect, _: Kind, radius: f32) -> Element {
    el.corner_radius(radius).into()
}

/// A rect handed to a component: compared as the element it makes.
#[cfg(not(target_os = "emscripten"))]
#[derive(Clone)]
struct Host(Rect);

#[cfg(not(target_os = "emscripten"))]
impl PartialEq for Host {
    fn eq(&self, other: &Self) -> bool {
        Element::from(self.0.clone()) == Element::from(other.0.clone())
    }
}

/// A host on the kit's glass layer (`use_glass_layer`), with the optics of the kit's own
/// components: its button's for [`Kind::Clear`] and the tinted kinds, its card's (GlassCard,
/// CARD_OPTICS with its dark glass) for bars and panels.
#[cfg(not(target_os = "emscripten"))]
#[derive(PartialEq)]
struct Piece {
    host: Host,
    kind: Kind,
}

#[cfg(not(target_os = "emscripten"))]
impl Component for Piece {
    fn render(&self) -> impl IntoElement {
        use liquid_glass::{CARD_OPTICS, DarkOptics, GlassLayer, GlassOptics, use_glass_layer};
        // The page is the theme's, always dark: left to read it from what's behind, the kit makes
        // light glass over bright artwork, and Relix's text is white.
        let (r, g, b) = theme().bg;
        let page = [r as f32 / 255., g as f32 / 255., b as f32 / 255.];
        // glass-card.tsx's dark glass, under a tint of ours: a card is 62 % covered.
        let card = |tint: f32, blur: f32| {
            let dark = DarkOptics { tint: Some(tint), tint_color: Some([40. / 255.; 3]), border_color: Some([1.; 3]), border_alpha: Some(0.45), outline_color: Some([0.; 3]), outline_alpha: Some(0.17) };
            GlassLayer::new().tint(tint).blur(blur).swell(false).pull(false).optics(GlassOptics { dark: Some(dark), ..CARD_OPTICS }).surface(page)
        };
        let mut host = self.host.0.clone();
        let layer = match self.kind {
            Kind::Bar => card(0.42, 8.),
            Kind::Panel => card(0.62, 6.),
            Kind::Clear => GlassLayer::new().surface(page),
            Kind::Tinted(c) => {
                host = host.background(c);
                GlassLayer::new().tinted()
            }
            Kind::Chip(c) => {
                host = host.background(c);
                GlassLayer::new().tinted().pull(false)
            }
        };
        if matches!(self.kind, Kind::Bar | Kind::Panel) {
            // glass-card.tsx SHADOW, under the glass.
            for (y, blur) in [(16.5, 36.), (26.4, 55.9)] {
                host = host.shadow(Shadow::new().y(y).blur(blur).color(Color::from_af32rgb(0.16, 0, 0, 0)));
            }
        }
        use_glass_layer(layer).wrap(host)
    }
}

/// The top bar's links as the kit's segmented control: the selection slides between them as a
/// lens of glass (GlassTabs, its dark look). `selected`: the page in view, if it is one of them.
#[cfg(not(target_os = "emscripten"))]
pub fn tabs(labels: &[&'static str], selected: Option<usize>, on_select: EventHandler<usize>) -> Element {
    use liquid_glass::{GlassTabs, GlassTabsSize};
    let tabs = GlassTabs::new(labels.iter().copied(), on_select).size(GlassTabsSize::Lg).dark().a11y_name("Pages");
    match selected {
        Some(i) => tabs.selected(i),
        None => tabs.none_selected(),
    }
    .into_element()
}

#[cfg(target_os = "emscripten")]
pub fn tabs(_: &[&'static str], _: Option<usize>, _: EventHandler<usize>) -> Element {
    rect().into()
}

#[cfg(test)]
mod tests {
    use freya::prelude::*;
    use freya_testing::prelude::*;

    use super::{Kind, wrap};

    /// A page as the theme draws it: a sidebar, the search capsule, the links' lens, chips, buttons
    /// and a panel, all of the kit's glass, over colourful artwork.
    fn scene() -> impl IntoElement {
        let art = rect()
            .expanded()
            .background(LinearGradient::new().angle(120.).stop(((255, 94, 58), 0.)).stop(((255, 204, 0), 35.)).stop(((52, 199, 120), 65.)).stop(((10, 132, 255), 100.)))
            .child(rect().position(Position::new_absolute().top(250.).left(140.)).child(label().text("THE ODYSSEY").font_size(64.).font_weight(FontWeight::BOLD).color((20, 20, 30))))
            .children((0..9).map(|i| rect().position(Position::new_absolute().top(20. + 55. * i as f32).left(40. + 95. * i as f32)).width(Size::px(70.)).height(Size::px(70.)).corner_radius(35.).background((255, 255, 255, 0.55)).into_element()));
        let item = |text: &'static str| rect().width(Size::px(64.)).padding(Gaps::new(9., 0., 7., 0.)).cross_align(Alignment::Center).child(label().text(text).font_size(11.));
        let side = rect().width(Size::px(76.)).height(Size::fill()).spacing(4.).cross_align(Alignment::Center).padding(Gaps::new(16., 0., 0., 0.))
            .child(item("Board"))
            .child(rect().child(wrap(item("Movies"), Kind::Clear, 14.)))
            .child(item("Series"));
        let search = rect().width(Size::px(300.)).height(Size::px(40.)).padding(Gaps::new(0., 14., 0., 14.)).horizontal().cross_align(Alignment::Center).child(label().text("Search movies & series").font_size(14.).color((190, 190, 190)));
        let bar = rect().horizontal().cross_align(Alignment::Center).spacing(16.).width(Size::fill()).height(Size::px(54.)).padding(Gaps::new(0., 8., 0., 8.))
            .child(super::tabs(&["Home", "Series", "Movies", "Friends"], Some(2), EventHandler::new(|_| {})))
            .child(rect().child(wrap(search, Kind::Panel, 20.)));
        let panel = rect().width(Size::px(300.)).height(Size::px(190.)).padding(Gaps::new_all(16.)).spacing(8.)
            .child(label().text("Streams").font_size(18.).font_weight(FontWeight::BOLD))
            .child(label().text("Torrentio 4K · 58 GB").font_size(14.).color((200, 200, 200)));
        let page = rect()
            .width(Size::flex(1.))
            .height(Size::fill())
            .spacing(20.)
            .child(wrap(bar, Kind::Bar, 27.))
            .child(rect().horizontal().spacing(8.).children(["All", "Action", "Adventure", "Comedy"].into_iter().enumerate().map(|(i, t)| crate::home::chip(t.into(), i == 0).into_element())))
            .child(rect().height(Size::px(110.)))
            .child(rect().horizontal().spacing(12.).child(crate::home::play_button("Play".into())).child(crate::home::button("More Info", (109, 109, 110), (255, 255, 255))).child(crate::home::button("Sign in", (10, 132, 255), (255, 255, 255))))
            .child(wrap(panel, Kind::Panel, 20.));
        rect().expanded().color(Color::WHITE).child(art).child(
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .width(Size::percent(100.))
                .height(Size::percent(100.))
                .padding(Gaps::new_all(16.))
                .spacing(16.)
                .horizontal()
                .content(Content::Flex)
                .layer(2)
                .child(wrap(side, Kind::Bar, 22.))
                .child(page),
        )
    }

    /// The glass's shaders compile and a frame draws (a shader that doesn't compile panics, and a
    /// theme that panics would do so at every start). `RELIX_GLASS_SHOT=<file.png>` keeps the frame.
    #[test]
    fn the_glass_theme_draws() {
        let glass = crate::theme::built_in().into_iter().find(|(id, _)| *id == "glass").expect("the Liquid Glass theme").1;
        assert!(glass.glass && glass.palette().glass);
        crate::theme::set_palette(glass.palette());
        super::GPU.store(super::HARDWARE, std::sync::atomic::Ordering::Relaxed);
        assert!(super::on());
        let (mut t, _) = TestingRunner::new(scene, Size2D::new(900., 560.), |_| {}, 1.);
        t.sync_and_update();
        // The glass measures its host, then its springs settle.
        t.poll_n(std::time::Duration::from_millis(16), 40);
        t.sync_and_update();
        let still = t.render();
        if let Ok(file) = std::env::var("RELIX_GLASS_SHOT") {
            std::fs::write(&file, still.as_bytes()).expect("writing the frame");
        }
        // The kit's motion is there: under the pointer the Play button swells and lights up.
        t.move_cursor((168., 288.));
        t.poll_n(std::time::Duration::from_millis(16), 12);
        t.sync_and_update();
        let hovered = t.render();
        assert!(hovered.as_bytes() != still.as_bytes(), "glass under the pointer looks as it did at rest");
        if let Ok(file) = std::env::var("RELIX_GLASS_SHOT") {
            std::fs::write(file.replace(".png", "-hover.png"), hovered.as_bytes()).expect("writing the frame");
        }
    }

    #[test]
    fn grey_buttons_are_clear_glass_and_coloured_ones_keep_their_colour() {
        assert!(Kind::button((60, 60, 60).into()) == Kind::Clear);
        assert!(Kind::button((109, 109, 110).into()) == Kind::Clear);
        assert!(Kind::button((255, 255, 255).into()) == Kind::Tinted((255, 255, 255)));
        assert!(Kind::button((10, 132, 255).into()) == Kind::Tinted((10, 132, 255)));
    }
}
