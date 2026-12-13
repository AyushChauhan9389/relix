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

/// What a piece of glass is for: it sets how much of the page shows through.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The top bar and the sidebar: smoky and a little frosted, so links read over any artwork.
    Bar,
    /// A button: clear glass, or glass in the button's colour ([`Kind::button`]).
    Clear,
    Tinted(Rgb),
    /// A panel of text over artwork (the title page's streams and episodes): frosted and dark.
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

/// `el`, with all it holds, as a piece of glass of `radius` corners: the same layout and events,
/// the page behind it bent and tinted where other themes paint a colour. Only with the theme's
/// glass [`on`].
#[cfg(not(target_os = "emscripten"))]
pub fn wrap(el: Rect, kind: Kind, radius: f32) -> Element {
    use liquid_glass::Glass;
    let glass = match kind {
        Kind::Bar => Glass { radius, bevel: 12., refract: 16., frost: 7., tint: (16, 18, 24).into(), tint_amount: 0.34, saturation: 1.3, light: 0.5, ..Glass::default() },
        Kind::Clear => Glass { radius, bevel: 9., refract: 12., frost: 3., tint: (255, 255, 255).into(), tint_amount: 0.1, light: 0.5, ..Glass::default() },
        Kind::Tinted(c) => Glass { radius, bevel: 9., refract: 12., frost: 3., tint: c.into(), tint_amount: 0.78, saturation: 1.2, light: 0.5, ..Glass::default() },
        Kind::Panel => Glass { radius, bevel: 12., refract: 14., frost: 14., tint: (10, 12, 18).into(), tint_amount: 0.5, light: 0.38, shadow: 0., ..Glass::frosted() },
    };
    glass.wrap(el.corner_radius(radius))
}

#[cfg(target_os = "emscripten")]
pub fn wrap(el: Rect, _: Kind, radius: f32) -> Element {
    el.corner_radius(radius).into()
}

#[cfg(test)]
mod tests {
    use freya::prelude::*;
    use freya_testing::prelude::*;

    use super::{Kind, wrap};

    /// A bar, buttons and a panel of glass over colourful artwork.
    fn scene() -> impl IntoElement {
        let art = rect()
            .expanded()
            .background(LinearGradient::new().angle(120.).stop(((255, 94, 58), 0.)).stop(((255, 204, 0), 35.)).stop(((52, 199, 120), 65.)).stop(((10, 132, 255), 100.)))
            .child(rect().position(Position::new_absolute().top(140.).left(60.)).child(label().text("THE ODYSSEY").font_size(64.).font_weight(FontWeight::BOLD).color((20, 20, 30))))
            .children((0..9).map(|i| rect().position(Position::new_absolute().top(20. + 55. * i as f32).left(40. + 95. * i as f32)).width(Size::px(70.)).height(Size::px(70.)).corner_radius(35.).background((255, 255, 255, 0.55)).into_element()));
        let bar = rect().horizontal().cross_align(Alignment::Center).spacing(28.).width(Size::fill()).height(Size::px(54.)).padding(Gaps::new(0., 24., 0., 24.))
            .child(label().text("Home").font_size(15.).font_weight(FontWeight::BOLD))
            .child(label().text("Series").font_size(15.).color((190, 190, 190)))
            .child(label().text("Movies").font_size(15.).color((190, 190, 190)));
        let bar = wrap(bar, Kind::Bar, 27.);
        let panel = rect().width(Size::px(300.)).height(Size::px(220.)).padding(Gaps::new_all(16.)).spacing(8.)
            .child(label().text("Streams").font_size(18.).font_weight(FontWeight::BOLD))
            .child(label().text("Torrentio 4K · 58 GB").font_size(14.).color((200, 200, 200)));
        let panel = wrap(panel, Kind::Panel, 20.);
        rect().expanded().color(Color::WHITE).child(art).child(
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .width(Size::percent(100.))
                .height(Size::percent(100.))
                .padding(Gaps::new_all(24.))
                .spacing(24.)
                .layer(2)
                .child(bar)
                .child(rect().height(Size::px(150.)))
                .child(rect().horizontal().spacing(12.).child(crate::home::play_button("Play".into())).child(crate::home::button("More Info", (109, 109, 110), (255, 255, 255))).child(crate::home::button("Sign in", (10, 132, 255), (255, 255, 255))))
                .child(panel),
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
        t.poll_n(std::time::Duration::from_millis(16), 3);
        t.sync_and_update();
        match std::env::var("RELIX_GLASS_SHOT") {
            Ok(file) => t.render_to_file(file),
            Err(_) => drop(t.render()),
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
