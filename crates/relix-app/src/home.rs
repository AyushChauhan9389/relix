use std::time::Duration;

use freya::animation::*;
use freya::prelude::*;
use freya::router::*;
use relix_proto::addon::{Addon, CatalogResponse, MetaPreview, ResourceRequest};

use crate::focus::{Focusable, Scroller, use_page_scroller, use_scroller};
use crate::motion::{FadeIn, HOVER_MS, Placeholder};
use crate::{Ctx, Route};
use crate::theme::{PHONE_BAR_H, phone, side, theme, top};

/// Poster size: smaller on phones, so three fit across.
fn poster_w() -> f32 {
    if phone() { 108. } else { 150. }
}

fn poster_h() -> f32 {
    poster_w() * 1.5
}

/// The window's height, for the phone hero that has to fit a phone on its side.
fn window_h() -> f32 {
    Platform::get().current_window().root_size.peek().height
}

fn hero_h() -> f32 {
    // Short windows (a TV is 540 points tall) keep the first row in view under it, so arrow keys
    // can reach it: rows off-screen aren't built.
    if phone() {
        (window_h() - TAB_BAR_H).clamp(240., 480.)
    } else {
        600f32.min(window_h() * 0.72)
    }
}
const NAV_H: f32 = 68.;
const FEATURED: usize = 5;
const ROTATE_EVERY: Duration = Duration::from_secs(8);
/// How far a finger moves across the hero to change title (logical pixels).
const SWIPE: f64 = 40.;

/// What each poster in a row's virtual list needs.
type RowData = (Vec<MetaPreview>, Vec<f32>, Scroller, bool, std::collections::HashSet<String>, EventHandler<()>);

#[derive(Clone, PartialEq)]
pub struct Row {
    /// Stable identity, so late catalog answers land in the right row.
    pub id: String,
    pub title: String,
    pub metas: Vec<MetaPreview>,
    /// Watched fraction per poster (Continue Watching only).
    pub progress: Vec<f32>,
    /// Its catalog hasn't answered yet: shows placeholder posters.
    pub loading: bool,
    /// The catalog request to page with `skip` as the row scrolls, if the catalog supports it.
    pub next: Option<(Addon, ResourceRequest)>,
}

/// A vertically virtualized page: item 0 is the hero, the rest are rows.
#[derive(PartialEq)]
pub struct Home;

impl Component for Home {
    fn render(&self) -> impl IntoElement {
        let page = use_scroller();
        use_page_scroller(page);
        let ctx = use_consume::<Ctx>();
        let rows = ctx.rows.read().clone();
        if rows.is_empty() && !*ctx.rows_loading.read() {
            return nothing_to_show(&ctx).into_element();
        }
        // Featured titles come from the first catalog, not Continue Watching or My List.
        let featured: std::rc::Rc<[MetaPreview]> = rows
            .iter()
            .find(|r| !r.id.starts_with("local/"))
            .map(|r| r.metas.iter().filter(|m| m.background.is_some()).take(FEATURED).cloned().collect())
            .unwrap_or_else(|| std::rc::Rc::from([]));
        let loading = *ctx.rows_loading.read();
        // Nothing yet (first start, addons loading): placeholder rows.
        let rows = if rows.is_empty() {
            (0..3).map(|n| Row { id: format!("skeleton/{n}"), title: String::new(), metas: vec![], progress: vec![], loading: true, next: None }).collect()
        } else {
            rows
        };
        let len = rows.len() + 1;
        // Shared, so the per-scroll-frame item builder copies pointers, not whole rows of titles.
        let rows: Vec<std::rc::Rc<Row>> = rows.into_iter().map(std::rc::Rc::new).collect();

        page.wrap(
            VirtualScrollView::new_with_data_controlled(
                (featured, rows, loading),
                |item, (featured, rows, loading)| {
                    if item.index == 0 && !theme().hero {
                        // No featured titles slider: just room under the top bar.
                        rect().height(Size::px(top() - 24.)).into()
                    } else if item.index == 0 {
                        Hero { items: featured.clone(), loading: *loading }.into()
                    } else {
                        PosterRow { row: rows[item.index - 1].clone() }.into()
                    }
                },
                page.controller,
            )
            .scroll_with_arrows(false)
            .drag_scrolling(false)
            .length(len)
            .item_size(ItemSize::Dynamic(Callback::new(|i| if i > 0 { row_h() } else if !theme().hero { top() - 24. } else { hero_h() }))),
        )
        .into_element()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NavLink {
    Home,
    Series,
    Movies,
    MyList,
    Addons,
    Search,
    Settings,
    Account,
    Friends,
}

/// The nav link to highlight on `route`, if it has one.
pub fn active_link(route: &Route) -> Option<NavLink> {
    match route {
        Route::Home => Some(NavLink::Home),
        Route::Browse { kind } | Route::BrowseCatalog { kind, .. } if kind == "series" => Some(NavLink::Series),
        Route::Browse { kind } | Route::BrowseCatalog { kind, .. } if kind == "movie" => Some(NavLink::Movies),
        Route::MyList => Some(NavLink::MyList),
        Route::Addons => Some(NavLink::Addons),
        Route::Search => Some(NavLink::Search),
        Route::Settings | Route::ThemeEditor { .. } => Some(NavLink::Settings),
        Route::Account => Some(NavLink::Account),
        Route::Friends => Some(NavLink::Friends),
        Route::Browse { .. } | Route::BrowseCatalog { .. } | Route::Detail { .. } | Route::Similar { .. } | Route::Downloads => None,
    }
}

/// How the current page's link is marked in the top bar.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Bold,
    /// A rounded patch behind it.
    Chip,
    /// A brighter piece of glass behind it, lit along its top edge.
    Lens,
}

/// Liquid glass, around a finished bar: what's behind blurred, a faint white tint, light catching
/// the top edge and a shadow underneath, so the bar reads as a thick piece of glass floating over
/// the page.
fn liquid_glass(el: Rect, radius: f32) -> Element {
    // The Liquid Glass theme has the real thing: glass that bends the page behind it.
    if crate::glass::on() {
        return crate::glass::wrap(el, crate::glass::Kind::Bar, radius);
    }
    el.corner_radius(radius)
        .backdrop_blur(24.)
        // A smoky body, so white links stay readable over bright artwork.
        .background(LinearGradient::new().angle(0.).stop(((30, 30, 34, 0.32), 0.)).stop(((12, 12, 14, 0.48), 100.)))
        .border(Border::new().fill((255, 255, 255, 0.2)).width(1.))
        // Light catching the top edge, a sheen across the upper half, and a shadow underneath.
        .shadow(Shadow::new().inset().y(1.).color((255, 255, 255, 0.4)))
        .shadow(Shadow::new().inset().y(10.).blur(18.).color((255, 255, 255, 0.07)))
        .shadow(Shadow::new().y(10.).blur(30.).color((0, 0, 0, 0.4)))
        .into()
}

/// A nav link whose colour eases on hover: its text, or its icon for the tools.
#[derive(PartialEq)]
struct NavItem {
    text: &'static str,
    to: Route,
    active: bool,
    /// Drawn as this icon instead of the text.
    icon: Option<&'static str>,
    mark: Mark,
}

impl Component for NavItem {
    fn render(&self) -> impl IntoElement {
        let mut hovered = use_state(|| false);
        let bright = self.active || *hovered.read();
        let color = use_animation_transition(bright, |from, to| {
            let c = |b: bool| if b { (255, 255, 255) } else { (190, 190, 190) };
            AnimColor::new(c(from), c(to)).time(HOVER_MS)
        });
        let to = self.to.clone();
        let c: Color = (&*color.read()).into();
        let face = match self.icon {
            Some(svg) => rect().padding(Gaps::new_all(6.)).child(SvgViewer::new(svg.as_bytes()).width(Size::px(22.)).height(Size::px(22.)).stroke(c)),
            None => rect().child(label().text(self.text).font_size(15.).color(c).maybe(self.active, |el| el.font_weight(FontWeight::BOLD))),
        };
        let patch = || rect().padding(Gaps::new(6., 14., 6., 14.)).corner_radius(16.);
        let face = match self.mark {
            Mark::Bold => face,
            Mark::Chip => patch().maybe(self.active, |el| el.background(theme().raised)).child(face),
            // The Liquid Glass theme: a lens of the kit's clear glass on the page in view.
            Mark::Lens if self.active && crate::glass::on() => rect().child(crate::glass::wrap(patch().child(face), crate::glass::Kind::Clear, 16.)),
            Mark::Lens => patch()
                .maybe(self.active, |el| el.background((255, 255, 255, 0.16)).border(Border::new().fill((255, 255, 255, 0.25)).width(1.)).shadow(Shadow::new().inset().y(1.).color((255, 255, 255, 0.3))))
                .child(face),
        };
        // Focusable rather than a plain link, so a TV remote reaches it too.
        Focusable {
            radius: if self.mark == Mark::Bold { 4. } else { 16. },
            grow: 1.,
            ..Focusable::new(face.on_pointer_enter(move |_| hovered.set(true)).on_pointer_leave(move |_| hovered.set(false)), move |()| drop(RouterContext::get().push(to.clone())))
        }
    }
}

/// One look of the Netflix layout's top bar.
#[derive(Clone, Copy, PartialEq)]
enum Header {
    /// No bar: the page's colour fading out downwards, so artwork runs up under the links.
    SeeThrough,
    /// Two floating rounded bars: the logo and links, and the tools.
    Islands,
    /// One floating capsule of liquid glass, links in its middle.
    Liquid,
}

const STYLES: [(&str, &str, Header); 3] = [("clear", "See-through", Header::SeeThrough), ("islands", "Islands", Header::Islands), ("liquid", "Liquid glass", Header::Liquid)];

/// The top bar looks a theme can have (its `nav`): id and name.
pub fn top_bar_styles() -> impl Iterator<Item = (&'static str, &'static str)> {
    STYLES.iter().map(|(id, name, _)| (*id, *name))
}

/// The theme's nav style, or the one the theme editor is trying out.
fn nav_style(ctx: &Ctx) -> String {
    ctx.nav_draft.read().clone().unwrap_or_else(|| ctx.theme.read().1.nav.clone())
}

/// `compact` (a narrow window) tightens the margins and gaps so every link still fits on one line.
pub fn nav(active: Option<NavLink>, ctx: &Ctx, compact: bool) -> Rect {
    let chosen = nav_style(ctx);
    let style = STYLES.iter().find(|(id, ..)| *id == chosen).map_or(Header::SeeThrough, |(.., h)| *h);
    let mark = match style {
        Header::SeeThrough => Mark::Bold,
        Header::Islands => Mark::Chip,
        Header::Liquid => Mark::Lens,
    };
    let link = move |which: NavLink, text: &'static str, to: Route| NavItem { text, to, active: active == Some(which), icon: None, mark };
    let tool = move |which: NavLink, text: &'static str, svg: &'static str, to: Route| NavItem { text, to, active: active == Some(which), icon: Some(svg), mark: Mark::Bold };
    let side = if compact { 20. } else { 48. };
    let gap = if mark == Mark::Bold { if compact { 14. } else { 28. } } else { 4. };
    let pages = [(NavLink::Home, "Home", Route::Home), (NavLink::Series, "Series", Route::Browse { kind: "series".into() }), (NavLink::Movies, "Movies", Route::Browse { kind: "movie".into() }), (NavLink::Friends, "Friends", Route::Friends)];
    // The Liquid Glass theme: the kit's segmented control, its lens of glass sliding to the page
    // picked. Not on Android: a TV remote's arrows move between Relix's own links (focus.rs).
    let links: Element = if crate::glass::on() && style == Header::Liquid && !cfg!(target_os = "android") {
        let routes: Vec<Route> = pages.iter().map(|(.., to)| to.clone()).collect();
        let on_select = EventHandler::new(move |i: usize| drop(RouterContext::get().push(routes[i].clone())));
        crate::glass::tabs(&pages.clone().map(|(_, text, _)| text), pages.iter().position(|(which, ..)| active == Some(*which)), on_select)
    } else {
        rect().horizontal().cross_align(Alignment::Center).spacing(gap).children(pages.map(|(which, text, to)| link(which, text, to).into_element())).into()
    };
    let tools = rect()
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(8.)
        .child(tool(NavLink::Search, "Search", ICON_SEARCH, Route::Search))
        .child(tool(NavLink::MyList, "My List", ICON_LIBRARY, Route::MyList))
        .child(tool(NavLink::Addons, "Addons", ICON_ADDONS, Route::Addons))
        .maybe(crate::downloads::supported(), |el| el.child(DownloadsButton { size: 38. }))
        .child(ProfileButton { active: matches!(active, Some(NavLink::Account | NavLink::Settings)), rail: false })
        // Android apps are always full screen.
        .maybe_child((!cfg!(target_os = "android")).then(|| fullscreen_button(ctx)));
    let row = || rect().horizontal().content(Content::Flex).cross_align(Alignment::Center);
    let bar = row().position(Position::new_absolute().top(0.).left(0.)).width(Size::fill()).height(Size::px(NAV_H));
    let space = || rect().width(Size::flex(1.));
    match style {
        Header::SeeThrough => {
            let (r, g, b) = theme().bg;
            bar.padding(Gaps::new(0., side, 0., side))
                .background(LinearGradient::new().angle(0.).stop(((r, g, b, 0.92), 0.)).stop(((r, g, b, 0.75), 45.)).stop(((r, g, b, 0.), 100.)))
                .child(Link::new(Route::Home).child(logo(52.)))
                .child(rect().width(Size::px(gap)))
                .child(links)
                .child(space())
                .child(tools)
        }
        Header::Islands => {
            let surface = theme().surface;
            let island = || {
                row()
                    .height(Size::fill())
                    .padding(Gaps::new(0., FLOAT_PAD, 0., FLOAT_PAD))
                    .corner_radius(FLOAT_H / 2.)
                    .background((surface.0, surface.1, surface.2, 0.92))
                    .border(Border::new().fill((255, 255, 255, 0.1)).width(1.))
                    .shadow(Shadow::new().y(6.).blur(18.).color((0, 0, 0, 0.3)))
            };
            float(bar, side)
                .child(island().spacing(10.).child(float_logo()).child(links))
                .child(space())
                .child(island().child(tools))
        }
        Header::Liquid => float(bar, side).child(liquid_glass(
            row().width(Size::fill()).height(Size::fill()).padding(Gaps::new(0., FLOAT_PAD, 0., FLOAT_PAD)).child(float_logo()).child(space()).child(links).child(space()).child(tools),
            FLOAT_H / 2.,
        )),
    }
}

/// The floating top bars: how tall, and the room inside their rounded ends.
const FLOAT_H: f32 = 54.;
const FLOAT_PAD: f32 = 8.;

/// A floating bar's strip: the bar sits under the window's top edge, lined up with the page.
fn float(bar: Rect, side: f32) -> Rect {
    bar.padding(Gaps::new(NAV_H - FLOAT_H - 2., side, 2., side))
}

/// The logo in a floating bar, smaller, with room around it inside the rounded end.
fn float_logo() -> Link {
    Link::new(Route::Home).child(rect().padding(Gaps::new(0., 4., 0., 6.)).child(logo(34.)))
}

/// Featured titles cross-fading every few seconds, Netflix billboard style.
#[derive(PartialEq)]
struct Hero {
    items: std::rc::Rc<[MetaPreview]>,
    /// Catalogs are still answering: the empty hero pulses rather than sitting blank.
    loading: bool,
}

impl Component for Hero {
    fn render(&self) -> impl IntoElement {
        let autoplay = use_consume::<Ctx>().autoplay_title;
        let mut index = use_state(|| 0usize);
        let mut prev = use_state(|| 0usize);
        let len = self.items.len();
        // The ticker outlives this render, and rows arrive after mount, so it reads the count from state.
        let mut count = use_state(|| len);
        count.set_if_modified(len);
        // A swipe moves to the next or previous title and holds off the next automatic turn.
        let mut swiped = use_state(|| false);
        let swipe_from = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(None::<f64>)));

        use_hook(move || {
            let focused = Platform::get().current_window().is_app_focused;
            spawn(async move {
                loop {
                    crate::net::sleep(ROTATE_EVERY).await;
                    let (i, len) = (*index.peek(), *count.peek());
                    if *swiped.peek() {
                        swiped.set(false);
                        continue;
                    }
                    // Behind other windows or minimized, Relix shouldn't spend anything redrawing.
                    if len > 1 && *focused.peek() {
                        prev.set(i);
                        index.set((i + 1) % len);
                    }
                }
            });
        });

        let current = *index.read();
        let fade = use_animation_with_dependencies(&current, |conf, _| {
            conf.on_creation(OnCreation::Finish);
            conf.on_change(OnChange::Rerun);
            AnimNum::new(0., 1.).time(500).ease(Ease::InOut)
        });

        let Some(meta) = self.items.get(current) else {
            // Nothing to feature and nothing coming (offline, or catalogs without art): stay still,
            // since a pulse that never ends keeps the window redrawing.
            if !self.loading {
                return rect().width(Size::fill()).height(Size::px(top() + 40.)).into_element();
            }
            // Featured titles still loading: the hero's shape, pulsing.
            return rect()
                .width(Size::fill())
                .height(Size::px(hero_h()))
                .padding(Gaps::new(top() + 40., side(), if phone() { 48. } else { 110. }, side()))
                .main_align(Alignment::End)
                .spacing(16.)
                .child(Placeholder::new(wide(380.), 90.))
                .child(Placeholder::new(wide(520.), 18.))
                .child(Placeholder::new(wide(460.), 18.))
                .child(rect().horizontal().spacing(12.).child(Placeholder::new(Size::px(110.), 44.)).child(Placeholder::new(Size::px(150.), 44.)))
                .into_element();
        };
        let behind = self.items.get(*prev.read()).filter(|_| *prev.read() != current);

        rect()
            .width(Size::fill())
            .height(Size::px(hero_h()))
            .overflow(Overflow::Clip)
            .on_pointer_down({
                let from = swipe_from.clone();
                move |e: Event<PointerEventData>| {
                    if matches!(e.data(), PointerEventData::Touch(_)) {
                        from.set(Some(e.global_location().x));
                    }
                }
            })
            // Global, so a swipe still counts when the finger ends up outside the hero.
            .on_global_pointer_up(move |e: Event<PointerEventData>| {
                let Some(x) = swipe_from.take() else { return };
                let dx = e.global_location().x - x;
                if dx.abs() > SWIPE && len > 1 {
                    let i = *index.peek();
                    prev.set(i);
                    index.set(if dx < 0. { (i + 1) % len } else { (i + len - 1) % len });
                    swiped.set(true);
                }
            })
            // Freya doesn't order siblings on the same layer, so every stacked piece gets its own.
            .maybe_child(behind.map(|m| backdrop(m.background.as_deref()).layer(1)))
            .child(backdrop(meta.background.as_deref()).layer(2).opacity(fade.get().value()))
            .child(details(meta, autoplay).layer(5))
            .child(dots(len, current).layer(5))
            .into_element()
    }
}

pub fn layer() -> Rect {
    rect().position(Position::new_absolute().top(0.).left(0.)).width(Size::percent(100.)).height(Size::percent(100.))
}

pub fn backdrop(background: Option<&str>) -> Rect {
    match background.and_then(crate::image_url) {
        Some(url) => layer()
            .child(FadeIn::page(
                ImageViewer::new(url)
                    .width(Size::fill())
                    .height(Size::fill())
                    // Fill-sized images decode at their full size otherwise: 33 MB each for 4K art.
                    .decode_mode(DecodeMode::Custom(Size2D::new(1920., 1080.)))
                    .aspect_ratio(AspectRatio::Max)
                    .image_cover(ImageCover::Center)
                    .loading_placeholder(rect())
                    .error_renderer(|_| rect().into()),
            ))
            .child(shade()),
        None => layer().background(theme().border).child(shade()),
    }
}

/// Darkens the left side for text and fades the bottom into the page.
fn shade() -> Rect {
    layer()
        .layer(1)
        .background(LinearGradient::new().angle(270.).stop(((0, 0, 0, 0.85), 0.)).stop(((0, 0, 0, 0.), 60.)))
        .child(layer().layer(1).background(
            LinearGradient::new().angle(0.).stop(((theme().bg.0, theme().bg.1, theme().bg.2, 0.), 65.)).stop((theme().bg, 100.)),
        ))
}

/// A placeholder line `px` wide, or that share of a phone's width.
fn wide(px: f32) -> Size {
    if phone() { Size::percent(px / 5.6) } else { Size::px(px) }
}

/// A phone held sideways.
pub fn short() -> bool {
    phone() && window_h() < 500.
}

fn details(meta: &MetaPreview, autoplay: State<Option<String>>) -> Rect {
    let base = if phone() {
        // Full width over the bottom of the picture.
        rect().position(Position::new_absolute().left(0.).bottom(if short() { 24. } else { 40. })).width(Size::percent(100.)).padding(Gaps::new(0., side(), 0., side()))
    } else {
        rect().position(Position::new_absolute().left(48.).bottom(110.)).width(Size::px(560.))
    };
    base.spacing(if phone() { 12. } else { 16. })
        .child(title_art(meta.logo.as_deref(), &meta.name))
        // A phone on its side has room for the title and buttons only.
        .maybe_child(meta.release_info.clone().filter(|_| !short()).map(|r| label().text(r).font_size(16.).color((70, 211, 105))))
        .maybe_child(meta.description.clone().filter(|_| !short()).map(|d| {
            paragraph().width(Size::fill()).max_lines(3).text_overflow(TextOverflow::Ellipsis).font_size(if phone() { 15. } else { 17. }).span(d)
        }))
        .child(
            rect()
                .horizontal()
                .spacing(12.)
                .child(Focusable::new(play_button("Play".into()), play_title(meta, autoplay)))
                .child(Focusable::new(button("More Info", theme().secondary, (255, 255, 255)), open_title(meta))),
        )
}

/// Navigates to a title's detail page.
pub fn open_title(meta: &MetaPreview) -> EventHandler<()> {
    let route = Route::Detail { kind: meta.r#type.clone(), id: meta.id.clone() };
    EventHandler::new(move |()| {
        let _ = RouterContext::get().push(route.clone());
    })
}

/// Opens a title's page and plays it right away (its remembered stream, or the first playable one).
fn play_title(meta: &MetaPreview, mut autoplay: State<Option<String>>) -> EventHandler<()> {
    let (open, id) = (open_title(meta), meta.id.clone());
    EventHandler::new(move |()| {
        autoplay.set(Some(id.clone()));
        open.call(());
    })
}

/// The title's logo, or its name when the addon has no logo.
pub fn title_art(logo: Option<&str>, name: &str) -> Element {
    let text = |name: String| paragraph().width(Size::fill()).max_lines(2).font_size(if phone() { 34. } else { 56. }).font_weight(FontWeight::BOLD).span(name).into();
    let (w, h) = if phone() { (260., 96.) } else { (420., 150.) };
    match logo.and_then(crate::image_url) {
        Some(url) => {
            let name = name.to_owned();
            ImageViewer::new(url)
                .width(Size::px(w))
                .height(Size::px(h))
                .aspect_ratio(AspectRatio::Min)
                .loading_placeholder(Placeholder::new(Size::px(w * 0.75), h * 0.66))
                .error_renderer(move |_| text(name.clone()))
                .into()
        }
        None => text(name.to_owned()),
    }
}

pub fn button(text: &'static str, bg: impl Into<Color>, fg: impl Into<Color>) -> Rect {
    button_owned(text.to_owned(), bg, fg)
}

pub fn button_owned(text: String, bg: impl Into<Color>, fg: impl Into<Color>) -> Rect {
    rect()
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(10.)
        .padding(if phone() { Gaps::new(9., 18., 9., 18.) } else { Gaps::new(10., 24., 10., 24.) })
        // One line: squeezed into a wrapping row's last gap, a label broke into a word per line.
        .child(label().text(text).font_size(if phone() { 16. } else { 18. }).font_weight(FontWeight::BOLD).color(fg.into()).max_lines(1))
        .map(Some(bg.into()), button_face)
}

/// A finished button's face: the theme's corners and `bg`, or in the Liquid Glass theme a pill of
/// glass (clear for the grey buttons, in `bg`'s colour for the others).
fn button_face(el: Rect, bg: Color) -> Rect {
    if crate::glass::on() {
        // Still a `Rect` for whoever lays the button out: the glass is the one thing in it.
        return rect().child(crate::glass::wrap(el, crate::glass::Kind::button(bg), 22.));
    }
    el.corner_radius(theme().radius.min(8.)).background(bg)
}

/// The Play button: a drawn triangle (font glyphs render lopsided) and the look's Play colours.
pub fn play_button(text: String) -> Rect {
    let (bg, fg) = theme().cta;
    const TRIANGLE: &str = r#"<svg viewBox="0 0 24 24"><path d="M7 4.5v15a1 1 0 0 0 1.5.86l12.5-7.5a1 1 0 0 0 0-1.72L8.5 3.64A1 1 0 0 0 7 4.5z"/></svg>"#;
    rect()
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(10.)
        .padding(if phone() { Gaps::new(9., 20., 9., 16.) } else { Gaps::new(10., 26., 10., 20.) })
        .child(SvgViewer::new(TRIANGLE.as_bytes()).width(Size::px(20.)).height(Size::px(20.)).fill(fg))
        .child(label().text(text).font_size(if phone() { 16. } else { 18. }).font_weight(FontWeight::BOLD).color(fg))
        .map(Some(bg.into()), button_face)
}

pub fn chip(text: String, active: bool) -> Rect {
    // shortcut: width estimated from the text (~8px a character at 14px) because Freya measures a
    // chip at the end of a row against the space left and wraps its text; measure text if that misfits.
    // (A min width came out ~1.5x on a 150% display, so this sets the width itself.)
    let w = text.chars().count() as f32 * 8. + 28.;
    rect()
        .width(Size::px(w))
        .main_align(Alignment::Center)
        .horizontal()
        .padding(Gaps::new(6., 0., 6., 0.))
        .child(label().text(text).font_size(14.).color(if active { (0, 0, 0) } else { (230, 230, 230) }))
        .map(Some(if active { (255, 255, 255) } else { theme().raised }), |el, bg| {
            // The Liquid Glass theme: the kit's tinted glass, in the chip's colour.
            if crate::glass::on() {
                return rect().child(crate::glass::wrap(el, crate::glass::Kind::Chip(bg), 16.));
            }
            el.corner_radius(16.).background(bg)
        })
}

fn dots(len: usize, current: usize) -> Rect {
    rect()
        .position(Position::new_absolute().right(side()).bottom(if phone() { 18. } else { 110. }))
        .horizontal()
        .spacing(6.)
        .children((0..len).map(|i| {
            rect()
                .width(Size::px(if i == current { 22. } else { 8. }))
                .height(Size::px(4.))
                .corner_radius(2.)
                .background(if i == current { (255, 255, 255, 1.) } else { (255, 255, 255, 0.4) })
                .into_element()
        }))
}

pub struct PosterRow {
    pub row: std::rc::Rc<Row>,
}

/// Same row object, same row: comparing whole rows of titles on every scroll frame was the cost.
impl PartialEq for PosterRow {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.row, &other.row)
    }
}

impl Component for PosterRow {
    fn render(&self) -> impl IntoElement {
        let row = use_scroller();
        let ctx = use_consume::<Ctx>();
        let new = ctx.new_episodes.read().clone();
        // Later pages, fetched as the row nears its end: (row id, items, no more pages).
        let mut paged = use_state(|| (String::new(), Vec::<MetaPreview>::new(), false));
        let busy = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
        // The row's task, not the poster's that asked: posters come and go as the row scrolls.
        let scope = use_hook(current_scope_id);
        let mut metas = self.row.metas.clone();
        let (more, done) = {
            let p = paged.read();
            if p.0 == self.row.id { (p.1.clone(), p.2) } else { (vec![], false) }
        };
        metas.extend(more);
        let load_more = EventHandler::new({
            let (id, next, received, base, http) = (self.row.id.clone(), self.row.next.clone(), metas.len(), metas.clone(), ctx.http.clone());
            move |()| {
                let Some((addon, req)) = next.clone() else { return };
                if done || busy.get() {
                    return;
                }
                busy.set(true);
                let (id, http, busy, base) = (id.clone(), http.clone(), busy.clone(), base.clone());
                spawn_in_scope(async move {
                    let url = req.extra("skip", &received.to_string()).url(&addon);
                    let page = crate::get::<CatalogResponse>(http, url).await.map(|r| r.metas).unwrap_or_default();
                    // Addons that ignore `skip` repeat page one: no new ids means the end.
                    let fresh: Vec<_> = page.into_iter().filter(|m| !base.iter().any(|b| b.id == m.id)).collect();
                    let mut p = paged.write();
                    if p.0 != id {
                        *p = (id, vec![], false);
                    }
                    p.2 = fresh.is_empty();
                    p.1.extend(fresh);
                    busy.set(false);
                }, scope);
            }
        });
        let progress = self.row.progress.clone();
        let len = if self.row.loading { 8 } else { metas.len() };
        // The ‹ › arrows show while the pointer is over the row (computers; phones drag).
        let mut hovered = use_state(|| false);
        let x = row.controller.position().x;
        let step = |dir: f32| {
            move |_| {
                let controller = row.controller;
                let from = controller.position().x;
                // Most of a screen's width, so the last poster in view stays in view.
                let width = Platform::get().current_window().root_size.peek().width;
                crate::motion::glide(controller, false, from, from - dir * (width - 2. * side()).max(poster_w()) * 0.85);
            }
        };
        let arrow = |dir: f32| {
            let pos = if dir < 0. { Position::new_absolute().left(0.).top(0.) } else { Position::new_absolute().right(0.).top(0.) };
            // Darkest at the row's edge, clear towards the posters (angle 270 runs left to right).
            let (from, to) = if dir < 0. { ((0, 0, 0, 0.8), (0, 0, 0, 0.)) } else { ((0, 0, 0, 0.), (0, 0, 0, 0.8)) };
            rect()
                .position(pos)
                // Over the posters (which lift themselves when hovered), under the top bar.
                .layer(Layer::OverlayLevel(1))
                .width(Size::px(52.))
                .height(Size::px(poster_h()))
                .center()
                .background(LinearGradient::new().angle(270.).stop((from, 0.)).stop((to, 100.)))
                .on_press(step(dir))
                .child(chevron(dir < 0., 34., Color::WHITE))
        };
        let arrows = !phone() && *hovered.read() && !self.row.loading;
        let loading = self.row.loading;
        rect()
            .height(Size::px(row_h()))
            .padding(Gaps::new(12., side(), 12., side()))
            .spacing(10.)
            .child(if self.row.title.is_empty() {
                Placeholder::new(Size::px(200.), 22.).into_element()
            } else {
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(16.)
                    .child(label().text(self.row.title.clone()).font_size(20.).font_weight(FontWeight::BOLD))
                    .maybe_child(view_all(&ctx, self.row.next.as_ref()))
                    .into_element()
            })
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    // Over the row or any poster in it (enter/leave fire for the element itself only).
                    .on_pointer_over(move |_| hovered.set_if_modified(true))
                    .on_pointer_out(move |_| hovered.set_if_modified(false))
                    .child(row.wrap(
                    VirtualScrollView::new_with_data_controlled(
                        (metas, progress, row, loading, new, load_more),
                        |item, (metas, progress, row, loading, new, load_more): &RowData| {
                            if !*loading && item.index + 6 >= metas.len() {
                                load_more.call(());
                            }
                            let card: Element = if *loading {
                                Placeholder::new(Size::px(poster_w()), poster_h()).into()
                            } else {
                                let m = &metas[item.index];
                                poster(m, progress.get(item.index).copied(), new.contains(&m.id), Some(*row), poster_w())
                            };
                            rect()
                                .key(item.index)
                                .padding(Gaps::new(0., 8., 0., 0.))
                                // A touchpad swipe here scrolls the page (focus::wheel_to_page).
                                .on_wheel(|e: Event<WheelEventData>| {
                                    if crate::focus::wheel_to_page(&e) {
                                        e.stop_propagation();
                                    }
                                })
                                .child(card)
                                .into()
                        },
                        row.controller,
                    )
                    .direction(Direction::Horizontal)
                    .scroll_with_arrows(false)
                    .drag_scrolling(false)
                    // Rows move by their arrows; a scrollbar only covered the progress bars.
                    .show_scrollbar(false)
                    .length(len)
                    .item_size(poster_w() + 8.),
                ))
                    // After the posters, always: shown and hidden in front of them, they shifted the
                    // row's children, and Freya rebuilt every poster (each fading in again: a flicker).
                    // Back only once the row has moved on.
                    .maybe(arrows && x < 0., |el| el.child(arrow(-1.)))
                    // On only while there's more to the right.
                    .maybe(arrows && len as f32 * (poster_w() + 8.) - 8. > Platform::get().current_window().root_size.peek().width - 2. * side() - x + 1., |el| el.child(arrow(1.)))
            )
    }
}

/// "View all" beside a catalog row's title: its catalog in the Movies/Series grid. Search rows
/// (their request carries the query) and catalogs the grid can't browse get none.
fn view_all(ctx: &Ctx, next: Option<&(Addon, ResourceRequest)>) -> Option<Element> {
    let (addon, req) = next.filter(|(_, r)| r.extra.is_empty())?;
    let addons = ctx.all_addons();
    let catalog = relix_proto::addon::discover_catalogs(&addons, &req.r#type)
        .position(|(i, c)| addons[i].manifest.id == addon.manifest.id && c.id == req.id)?;
    let route = Route::BrowseCatalog { kind: req.r#type.clone(), catalog };
    Some(
        Focusable::new(
            label()
                .text("View all ›")
                .font_size(14.)
                .color(theme().muted),
            move |()| drop(RouterContext::get().push(route.clone())),
        )
        .into_element(),
    )
}

/// A poster `w` wide that opens its title; `row` is the horizontal row it scrolls within, if any.
pub fn poster(meta: &MetaPreview, progress: Option<f32>, new_episode: bool, row: Option<Scroller>, w: f32) -> Element {
    let h = w * 1.5;
    // Shown when there's no poster or it fails to load.
    let blank = move |name: String| -> Element {
        rect()
            .width(Size::px(w))
            .height(Size::px(h))
            .padding(Gaps::new_all(8.))
            .background(theme().placeholder)
            .center()
            .child(paragraph().text_align(TextAlign::Center).font_size(15.).span(name))
            .into()
    };
    let name = meta.name.clone();
    let art: Element = rect()
        .corner_radius(theme().radius)
        .overflow(Overflow::Clip)
        .child(match meta.poster.as_deref().and_then(crate::image_url) {
            Some(url) => FadeIn::image(
                ImageViewer::new(url)
                    .width(Size::px(w))
                    .height(Size::px(h))
                    // A soft grey card until the poster arrives.
                    .loading_placeholder(Placeholder::new(Size::px(w), h))
                    .error_renderer(move |_| blank(name.clone())),
            )
            .into(),
            None => blank(name),
        })
        .into();
    // Under the poster, never over it (overlaid, Freya's layers either hid it under the image or let
    // it escape the row's clipping): a "NEW EPISODE" tag, or the progress bar, in a fixed-height strip.
    let strip: Option<Element> = if new_episode {
        Some(label().text("NEW EPISODE").font_size(11.).font_weight(FontWeight::BOLD).color(theme().accent).into())
    } else {
        progress.map(|p| {
            rect()
                .width(Size::fill())
                .height(Size::px(4.))
                .corner_radius(2.)
                .background(theme().track)
                .child(rect().width(Size::percent(p.clamp(0., 1.) * 100.)).height(Size::fill()).corner_radius(2.).background(theme().accent))
                .into()
        })
    };
    let has_strip = strip.is_some();
    let art = rect()
        .width(Size::px(w))
        .spacing(6.)
        .child(rect().width(Size::px(w)).height(Size::px(h)).child(art))
        .maybe(has_strip, |el| el.child(rect().width(Size::fill()).height(Size::px(STRIP_H)).main_align(Alignment::Center).child(strip.unwrap())));
    let card = Focusable { row, radius: theme().radius, grow: 1.08, ..Focusable::new(art, open_title(meta)) };
    if !theme().sidebar {
        return card.into();
    }
    rect()
        .width(Size::px(w))
        .spacing(8.)
        .child(card)
        .child(label().text(meta.name.clone()).font_size(14.).max_lines(1).text_overflow(TextOverflow::Ellipsis))
        .into()
}

/// Under a poster grid: "Loading more…" while a page is coming, "Load more" when there are more.
#[derive(Clone, PartialEq)]
pub struct GridFooter {
    pub loading: bool,
    pub more: bool,
    pub load_more: EventHandler<()>,
}

/// Infinite scroll: the grid only builds the rows on screen, so this mounting means its end came
/// into view; it asks for the next page.
#[derive(PartialEq)]
struct LoadMore(EventHandler<()>);

impl Component for LoadMore {
    fn render(&self) -> impl IntoElement {
        let load = self.0.clone();
        // From a task, not mid-render: loading writes the grid's state.
        use_hook(move || spawn(async move { load.call(()) }));
        rect().height(Size::px(1.))
    }
}

/// A grid's header, always re-rendered with its screen (it holds filters and other live state).
struct GridHeader(Element);

impl PartialEq for GridHeader {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

/// Posters in rows of as many as fit, virtualized: only the rows on screen exist, so a long grid
/// doesn't start every image load and placeholder animation at once. `header` scrolls above the
/// first row; `placeholders` shows two pulsing rows (first load). It fills its parent and scrolls
/// with `page`. Call it unconditionally (it measures the header with a hook).
pub fn poster_grid(
    page: Scroller,
    header: Element,
    metas: std::rc::Rc<Vec<MetaPreview>>,
    new: std::rc::Rc<std::collections::HashSet<String>>,
    placeholders: bool,
    footer: Option<GridFooter>,
) -> Element {
    const GAP: f32 = 8.;
    let header_h = use_state(|| 200f32);
    let cols = ((page.width() + GAP) / (poster_w() + GAP)).floor().max(1.) as usize;
    // Phones: the posters widen to share the whole row, leaving no empty strip at the side.
    let w = if phone() { ((page.width() - GAP * (cols as f32 - 1.)) / cols as f32).floor().max(poster_w()) } else { poster_w() };
    let titled = theme().sidebar;
    // A fixed row height (the Stremio look adds a title line), so the list knows where rows sit.
    let row_h = w * 1.5 + if titled { 30. } else { 0. } + STRIP_H + 6. + 16.;
    let rows = if placeholders { 2 } else { metas.len().div_ceil(cols) };
    let len = 1 + rows + usize::from(footer.is_some());
    page.wrap(
        VirtualScrollView::new_with_data_controlled(
            (GridHeader(header), metas, new, placeholders, footer, cols, rows, w),
            move |item, (header, metas, new, placeholders, footer, cols, rows, w)| {
                if item.index == 0 {
                    let mut measured = header_h;
                    return rect()
                        .width(Size::fill())
                        .on_sized(move |e: Event<SizedEventData>| {
                            if (*measured.peek() - e.area.height()).abs() > 0.5 {
                                measured.set(e.area.height());
                            }
                        })
                        .child(header.0.clone())
                        .into();
                }
                let item_index = item.index - 1;
                if item_index >= *rows {
                    let footer = footer.as_ref();
                    return rect()
                        .padding(Gaps::new(8., 0., 32., 0.))
                        .maybe(footer.is_some_and(|f| f.loading), |el| el.child(crate::motion::busy("Loading more…")))
                        // Keyed by the count: a page that still leaves the end on screen asks again.
                        .maybe_child(footer.filter(|f| f.more && !f.loading).map(|f| rect().key(metas.len()).child(LoadMore(f.load_more.clone()))))
                        .into();
                }
                let cells: Vec<Element> = if *placeholders {
                    (0..*cols).map(|_| Placeholder::new(Size::px(*w), w * 1.5).into_element()).collect()
                } else {
                    metas.iter().skip(item_index * cols).take(*cols).map(|m| poster(m, None, new.contains(&m.id), None, *w)).collect()
                };
                rect().key(item.index).horizontal().spacing(GAP).height(Size::px(row_h)).children(cells).into()
            },
            page.controller,
        )
        .scroll_with_arrows(false)
        .drag_scrolling(false)
        .length(len)
        .item_size(ItemSize::Dynamic(Callback::new(move |i| match i {
            0 => *header_h.peek(),
            i if i <= rows => row_h,
            _ => 96.,
        }))),
    )
    .into()
}

/// Home with no rows once loading is done: no addon offers Home catalogs, or every catalog failed (usually offline).
fn nothing_to_show(ctx: &Ctx) -> Rect {
    let no_addons = ctx.all_addons().iter().all(|a| a.manifest.home_catalogs().next().is_none());
    let (title, text) = if no_addons {
        ("Nothing on Home yet", "Home shows the catalogs your addons offer. Install one with catalogs, like Cinemeta, to fill it.")
    } else {
        ("Couldn't load anything", "None of your addons answered. Check your internet connection and try again.")
    };
    let action = if no_addons {
        Focusable::new(button("Go to Addons", theme().primary.0, theme().primary.1), |()| {
            let _ = RouterContext::get().push(Route::Addons);
        })
    } else {
        let ctx = ctx.clone();
        Focusable::new(button("Try again", theme().primary.0, theme().primary.1), move |()| {
            spawn(crate::load_rows(ctx.clone()));
        })
    };
    rect()
        .expanded()
        .center()
        .spacing(14.)
        .child(label().text(title).font_size(26.).font_weight(FontWeight::BOLD))
        .padding(Gaps::new(0., side(), 0., side()))
        .child(paragraph().width(Size::fill()).max_width(Size::px(460.)).text_align(TextAlign::Center).font_size(16.).color(theme().muted).span(text))
        .child(action)
}

/// The Relix logo, bundled with the app.
fn logo(size: f32) -> ImageViewer {
    const LOGO: &[u8] = include_bytes!("../assets/logo.png");
    ImageViewer::new(LOGO).width(Size::px(size)).height(Size::px(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_page_highlights_its_nav_link() {
        assert_eq!(active_link(&Route::Home), Some(NavLink::Home));
        assert_eq!(active_link(&Route::Browse { kind: "series".into() }), Some(NavLink::Series));
        assert_eq!(active_link(&Route::Browse { kind: "movie".into() }), Some(NavLink::Movies));
        assert_eq!(active_link(&Route::MyList), Some(NavLink::MyList));
        assert_eq!(active_link(&Route::Addons), Some(NavLink::Addons));
        assert_eq!(active_link(&Route::Search), Some(NavLink::Search));
        assert_eq!(active_link(&Route::Account), Some(NavLink::Account));
        assert_eq!(active_link(&Route::Settings), Some(NavLink::Settings));
        assert_eq!(active_link(&Route::Browse { kind: "anime".into() }), None, "no nav link for other types");
        assert_eq!(active_link(&Route::Detail { kind: "movie".into(), id: "tt1".into() }), None);
    }
}

/// A row's height: posters, plus the title under each one in the Stremio look.
fn row_h() -> f32 {
    // Room for the strip under posters (progress bar or "NEW EPISODE") too.
    poster_h() + STRIP_H + 6. + if theme().sidebar { 88. } else { 60. }
}

/// The strip under a poster: progress bar or "NEW EPISODE".
const STRIP_H: f32 = 12.;

/// The Stremio look's top bar: a search field (opening Search) above every page.
pub fn top_bar(ctx: &Ctx) -> Rect {
    rect()
        .position(Position::new_absolute().top(0.).left(0.))
        .width(Size::percent(100.))
        .height(Size::px(64.))
        .padding(Gaps::new(0., 48., 0., 48.))
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .background(theme().bg)
        .child(Focusable {
            radius: 8.,
            grow: 1.,
            ..Focusable::new(
                rect()
                    .width(Size::px(440.))
                    .max_width(Size::percent(100.))
                    .height(Size::px(40.))
                    .padding(Gaps::new(0., 14., 0., 14.))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(10.)
                    .child(
                        SvgViewer::new(ICON_SEARCH.as_bytes())
                            .width(Size::px(18.))
                            .height(Size::px(18.))
                            .stroke(theme().muted),
                    )
                    .child(
                        label()
                            .text("Search movies & series")
                            .font_size(14.)
                            .color(theme().muted),
                    )
                    .map(Some(()), |el, ()| {
                        // The Liquid Glass theme: a capsule of the kit's card glass.
                        if crate::glass::on() {
                            return rect().child(crate::glass::wrap(el, crate::glass::Kind::Panel, 20.));
                        }
                        el.corner_radius(8.).background(theme().surface)
                    }),
                |()| drop(RouterContext::get().push(Route::Search)),
            )
        })
        .child(rect().width(Size::flex(1.)))
        .maybe_child((!cfg!(target_os = "android")).then(|| fullscreen_button(ctx)))
}

/// Enters or leaves fullscreen for the whole app, like Stremio's (F11 does the same).
fn fullscreen_button(ctx: &Ctx) -> Focusable {
    let icon = if *ctx.fullscreen.read() { ICON_EXIT_FULLSCREEN } else { ICON_FULLSCREEN };
    let ctx = ctx.clone();
    Focusable::new(
        rect().padding(Gaps::new_all(6.)).child(SvgViewer::new(icon.as_bytes()).width(Size::px(22.)).height(Size::px(22.)).stroke((230, 230, 230))),
        move |()| ctx.toggle_fullscreen(),
    )
}


/// 24px stroke icons for the Stremio sidebar; SvgViewer tints the root stroke.
const ICON_HOME: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5V21h-6v-6H9v6H3z"/></svg>"#;
const ICON_MOVIES: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="m15.5 8.5-2 5-5 2 2-5z"/></svg>"#;
const ICON_SERIES: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="7" width="18" height="13" rx="2"/><path d="m8 3 4 4 4-4"/></svg>"#;
const ICON_LIBRARY: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12v18l-6-4-6 4z"/></svg>"#;
const ICON_SEARCH: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>"#;
const ICON_ADDONS: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg>"#;
const ICON_SETTINGS: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1"/><circle cx="15" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="17" cy="18" r="2"/></svg>"#;
const ICON_FULLSCREEN: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/></svg>"#;
const ICON_EXIT_FULLSCREEN: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3v3a2 2 0 0 1-2 2H3M21 8h-3a2 2 0 0 1-2-2V3M3 16h3a2 2 0 0 1 2 2v3M16 21v-3a2 2 0 0 1 2-2h3"/></svg>"#;
const ICON_FRIENDS: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c0-3.5 3-5.5 6.5-5.5s6.5 2 6.5 5.5"/><circle cx="17" cy="9" r="2.5"/><path d="M17 14.5c2.5 0 4.5 1.5 4.5 4.5"/></svg>"#;
const ICON_ACCOUNT: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21c0-4 4-6 8-6s8 2 8 6"/></svg>"#;

/// What a sidebar sits on.
#[derive(Clone, Copy, PartialEq)]
enum SideBehind {
    /// The page's colour.
    Page,
    /// The page's colour, a line along its right edge.
    Line,
    /// The cards' colour.
    Card,
    Liquid,
}

/// How a sidebar link is laid out.
#[derive(Clone, Copy, PartialEq)]
enum SideItems {
    /// The icon over its name.
    Stacked,
    Icons,
}

/// How the current page's link is marked.
#[derive(Clone, Copy, PartialEq)]
enum SideMark {
    /// A grey patch.
    Pill,
    /// An accent bar on its left edge.
    Bar,
    /// A brighter piece of glass.
    Lens,
}

/// One look of the Stremio layout's sidebar.
struct Side {
    id: &'static str,
    name: &'static str,
    /// Its own width; floating ones keep a margin on each side too.
    width: f32,
    /// Inset from the window's edges with rounded corners.
    floating: bool,
    /// Only as tall as its links, in the middle of the window's height.
    dock: bool,
    behind: SideBehind,
    items: SideItems,
    mark: SideMark,
}

const SIDES: [Side; 5] = [
    Side { id: "rail", name: "Classic", width: 80., floating: false, dock: false, behind: SideBehind::Page, items: SideItems::Stacked, mark: SideMark::Pill },
    Side { id: "edge", name: "Accent edge", width: 80., floating: false, dock: false, behind: SideBehind::Line, items: SideItems::Stacked, mark: SideMark::Bar },
    Side { id: "floating", name: "Floating", width: 76., floating: true, dock: false, behind: SideBehind::Card, items: SideItems::Stacked, mark: SideMark::Pill },
    Side { id: "liquid-rail", name: "Liquid glass", width: 76., floating: true, dock: false, behind: SideBehind::Liquid, items: SideItems::Stacked, mark: SideMark::Lens },
    Side { id: "dock", name: "Dock", width: 64., floating: true, dock: true, behind: SideBehind::Liquid, items: SideItems::Icons, mark: SideMark::Lens },
];

/// The gap around a floating sidebar.
const SIDE_MARGIN: f32 = 12.;

/// The sidebar looks a theme can have (its `nav`): id and name.
pub fn sidebar_styles() -> impl Iterator<Item = (&'static str, &'static str)> {
    SIDES.iter().map(|s| (s.id, s.name))
}

fn side_style(ctx: &Ctx) -> &'static Side {
    let chosen = nav_style(ctx);
    SIDES.iter().find(|s| s.id == chosen).unwrap_or(&SIDES[0])
}

/// The room the sidebar takes at the window's left, pages start after it.
pub fn sidebar_w(ctx: &Ctx) -> f32 {
    let s = side_style(ctx);
    s.width + if s.floating { 2. * SIDE_MARGIN } else { 0. }
}

/// The Stremio layout's sidebar: the logo, then its links, in the theme's sidebar style.
pub fn sidebar(active: Option<NavLink>, ctx: &Ctx) -> Rect {
    let s = side_style(ctx);
    let item = move |which: NavLink, icon: &'static str, text: &'static str, to: Route| SideItem { icon, text, to, active: active == Some(which), items: s.items, mark: s.mark };
    let line = |fill: Color| Border::new().fill(fill).width(BorderWidth { top: 0., right: 1., bottom: 0., left: 0. });
    let surface = theme().surface;
    let panel = rect()
        .width(Size::px(s.width))
        .height(if s.dock { Size::auto() } else { Size::fill() })
        .maybe(s.dock, |el| el.padding(Gaps::new(12., 0., 12., 0.)))
        .spacing(4.)
        .cross_align(Alignment::Center)
        .maybe(s.floating, |el| el.corner_radius(if s.dock { s.width / 2. } else { 22. }));
    let panel = match s.behind {
        SideBehind::Page => panel.background(theme().bg),
        SideBehind::Line => panel.background(theme().bg).border(line(theme().border.into())),
        SideBehind::Card if s.floating => panel.background(surface).border(Border::new().fill((255, 255, 255, 0.08)).width(1.)).shadow(Shadow::new().y(8.).blur(24.).color((0, 0, 0, 0.45))),
        SideBehind::Card => panel.background(surface),
        // Its glass goes round the finished panel, below.
        SideBehind::Liquid => panel,
    };
    let panel = panel
        // The dock has no room for the logo: it sits in the window's corner instead.
        .maybe(!s.dock, |el| {
            el.child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(64.))
                    .center()
                    .child(Link::new(Route::Home).child(logo(46.))),
            )
        })
        .child(item(NavLink::Home, ICON_HOME, "Board", Route::Home))
        .child(item(NavLink::Movies, ICON_MOVIES, "Movies", Route::Browse { kind: "movie".into() }))
        .child(item(NavLink::Series, ICON_SERIES, "Series", Route::Browse { kind: "series".into() }))
        .child(item(NavLink::MyList, ICON_LIBRARY, "Library", Route::MyList))
        .child(item(NavLink::Friends, ICON_FRIENDS, "Friends", Route::Friends))
        .child(item(NavLink::Addons, ICON_ADDONS, "Addons", Route::Addons));
    let panel: Element = match s.behind {
        SideBehind::Liquid => liquid_glass(panel, if s.dock { s.width / 2. } else { 22. }),
        _ => panel.into(),
    };
    let area = rect().position(Position::new_absolute().top(0.).left(0.)).width(Size::px(sidebar_w(ctx))).height(Size::percent(100.));
    if s.dock {
        return area
            .padding(Gaps::new_all(SIDE_MARGIN))
            .main_align(Alignment::Center)
            .child(rect().position(Position::new_absolute().top(SIDE_MARGIN).left(SIDE_MARGIN)).child(Link::new(Route::Home).child(logo(40.))))
            .child(panel);
    }
    area.maybe(s.floating, |el| el.padding(Gaps::new_all(SIDE_MARGIN))).child(panel)
}

/// Opens Downloads, and shows how they're going: the running one's percent, "!" when one failed.
#[derive(PartialEq)]
pub struct DownloadsButton {
    pub size: f32,
}

impl Component for DownloadsButton {
    fn render(&self) -> impl IntoElement {
        use crate::downloads::Status;
        let list = use_consume::<Ctx>().downloads.read().clone();
        let size = self.size;
        let on_page = RouterContext::get().current::<Route>() == Route::Downloads;
        let running = list.iter().find(|d| d.status == Status::Running);
        let failed = list.iter().any(|d| matches!(d.status, Status::Failed(_)));
        let busy = running.is_some() || list.iter().any(|d| d.status == Status::Queued);
        let text = match running.and_then(|d| Some((d.done, d.size.filter(|s| *s > 0)?))) {
            Some((done, total)) => Some(format!("{:.0}%", (done as f64 / total as f64 * 100.).min(100.))),
            None if failed => Some("!".to_owned()),
            None => None,
        };
        let colour = if failed && running.is_none() { crate::theme::ERROR.into() } else if on_page || busy { Color::WHITE } else { Color::from((200, 200, 200)) };
        Focusable {
            radius: size / 2.,
            ..Focusable::new(
                rect()
                    .width(Size::px(size))
                    .height(Size::px(size))
                    .center()
                    .corner_radius(size / 2.)
                    .background(if on_page { theme().raised } else { theme().surface })
                    // The accent ring: something is downloading or waiting to.
                    .border(Border::new().fill(if busy { theme().accent } else { theme().border }).width(if busy { 2. } else { 1. }))
                    .child(match text {
                        Some(text) => label().text(text).font_size(size * 0.3).font_weight(FontWeight::BOLD).color(colour).into_element(),
                        None => SvgViewer::new(crate::detail::ICON_DOWNLOAD.as_bytes()).width(Size::px(size / 2.)).height(Size::px(size / 2.)).stroke(colour).into_element(),
                    }),
                |()| drop(RouterContext::get().push(Route::Downloads)),
            )
        }
    }
}

/// The profile button and its menu to the account and the settings: at the right end of the
/// Netflix look's top bar, opening downwards; at the foot of the Stremio look's sidebar, opening upwards.
#[derive(PartialEq)]
pub struct ProfileButton {
    /// On the Account or Settings page.
    pub active: bool,
    /// In the Stremio look's sidebar; otherwise in the top bar.
    pub rail: bool,
}

impl Component for ProfileButton {
    fn render(&self) -> impl IntoElement {
        let mut open = use_state(|| false);
        // Going to another page (a link elsewhere, Back) closes the menu.
        let route = RouterContext::get().current::<Route>();
        let mut seen = use_state(|| route.clone());
        if *seen.peek() != route {
            seen.set(route);
            open.set(false);
        }
        let ctx = use_consume::<Ctx>();
        let me = ctx.me.read().clone();
        // Worth offering once there's another profile to go to, or a PIN to lock this one behind.
        let switch = me.pin.is_some() || crate::profiles::list(&ctx.store, &ctx.main).len() > 1;
        let (rail, size) = (self.rail, if self.rail { 44. } else { 38. });
        let side = side_style(&ctx);
        let margin = if side.floating { SIDE_MARGIN } else { 0. };
        let rail_w = sidebar_w(&ctx);
        let left = (rail_w - size) / 2.;
        // `to`: the page it opens; none is Switch profile.
        let entry = move |icon: &'static str, text: &'static str, to: Option<Route>| Focusable {
            radius: 8.,
            grow: 1.,
            ..Focusable::new(
                rect()
                    .width(Size::px(180.))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(12.)
                    .padding(Gaps::new(10., 14., 10., 14.))
                    .corner_radius(8.)
                    .child(SvgViewer::new(icon.as_bytes()).width(Size::px(20.)).height(Size::px(20.)).stroke((230, 230, 230)))
                    .child(label().text(text).font_size(15.)),
                {
                    let ctx = ctx.clone();
                    move |()| {
                        open.set(false);
                        match &to {
                            Some(to) => drop(RouterContext::get().push(to.clone())),
                            None => ctx.lock(),
                        }
                    }
                },
            )
        };
        let bright = self.active || *open.read();
        let menu = rect()
            .padding(Gaps::new_all(6.))
            .corner_radius(12.)
            .background(theme().surface)
            .border(Border::new().fill(theme().border).width(1.))
            .maybe(switch, |el| el.child(entry(ICON_FRIENDS, "Switch profile", None)))
            .child(entry(ICON_ACCOUNT, "Account", Some(Route::Account)))
            .child(entry(ICON_SETTINGS, "Settings", Some(Route::Settings)));
        let button = Focusable {
            radius: size / 2.,
            rail,
            ..Focusable::new(
                rect()
                    .width(Size::px(size))
                    .height(Size::px(size))
                    .center()
                    .corner_radius(size / 2.)
                    .background(if bright { theme().raised } else { theme().surface })
                    .border(Border::new().fill(theme().border).width(1.))
                    // Whose profile this is.
                    .child(crate::profiles::avatar(&me, size - 6.)),
                move |()| open.toggle(),
            )
        };
        if !rail {
            // The menu hangs under the button, right edges lined up, over the page.
            return rect()
                .child(button)
                .maybe(*open.read(), |el| el.child(rect().position(Position::new_absolute().top(size + 8.).right(0.)).layer(Layer::OverlayLevel(3)).child(menu)));
        }
        rect()
            .position(Position::new_absolute().left(left).bottom(16. + margin + if side.dock { 0. } else { 4. }))
            .layer(Layer::OverlayLevel(2))
            .spacing(8.)
            // Beside the sidebar, over the page: inside it, the panel's glass covered half of it.
            .maybe(*open.read(), |el| {
                el.child(rect().position(Position::new_absolute().left(rail_w - left + 8.).bottom(0.)).layer(Layer::OverlayLevel(3)).child(menu))
            })
            .maybe(crate::downloads::supported(), |el| el.child(DownloadsButton { size }))
            .child(button)
    }
}

/// A chevron pointing left or right, drawn: the ‹ › glyphs sit off-centre in a round button.
pub fn chevron(left: bool, size: f32, colour: impl Into<Color>) -> SvgViewer {
    const LEFT: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M15 5l-7 7 7 7"/></svg>"#;
    const RIGHT: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5l7 7-7 7"/></svg>"#;
    SvgViewer::new(if left { LEFT } else { RIGHT }.as_bytes()).width(Size::px(size)).height(Size::px(size)).stroke(colour)
}

const ICON_MENU: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round"><path d="M4 7h16M4 12h16M4 17h16"/></svg>"#;

/// The phone layout's top bar: the menu button (opens [`NavSheet`]), the logo, and Account.
pub fn phone_top_bar(active: Option<NavLink>, mut menu: State<bool>, me: &crate::profiles::Info) -> Rect {
    let on_account = active == Some(NavLink::Account);
    let icon = |svg: &'static str, colour| rect().padding(Gaps::new_all(8.)).child(SvgViewer::new(svg.as_bytes()).width(Size::px(24.)).height(Size::px(24.)).stroke(colour));
    rect()
        .position(Position::new_absolute().top(0.).left(0.))
        .width(Size::percent(100.))
        .height(Size::px(PHONE_BAR_H))
        .padding(Gaps::new(0., 10., 0., 6.))
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(8.)
        .background(theme().bg)
        .child(Focusable::new(icon(ICON_MENU, (230, 230, 230)), move |()| menu.set(true)))
        .child(Link::new(Route::Home).child(logo(36.)))
        .child(rect().width(Size::flex(1.)))
        // The profile's avatar is the way to the account.
        .child(Link::new(Route::Account).child(
            rect().padding(Gaps::new_all(5.)).child(rect().padding(Gaps::new_all(2.)).corner_radius(17.).border(Border::new().fill(if on_account { (255, 255, 255, 1.) } else { (255, 255, 255, 0.) }).width(1.)).child(crate::profiles::avatar(me, 28.))),
        ))
}

pub const SHEET_W: f32 = 280.;

/// The phone's side sheet: the pages that don't fit the bottom tabs, sliding in from the left
/// over a dimmed screen; tapping outside or picking a page closes it.
#[derive(PartialEq)]
pub struct NavSheet {
    pub open: State<bool>,
    pub active: Option<NavLink>,
    /// The status bar's height, kept clear above the first entry.
    pub top: f32,
    /// A sideways phone's notch on the left, kept clear beside the entries.
    pub left: f32,
}

impl Component for NavSheet {
    fn render(&self) -> impl IntoElement {
        let mut open = self.open;
        let t = use_animation(|conf| {
            conf.on_creation(OnCreation::Run);
            AnimNum::new(0., 1.).time(220).ease(Ease::Out).function(Function::Cubic)
        });
        let v = t.get().value();
        let active = self.active;
        let ctx = use_consume::<Ctx>();
        let switch = ctx.me.read().pin.is_some() || crate::profiles::list(&ctx.store, &ctx.main).len() > 1;
        // `to`: the page it opens; none is Switch profile.
        let entry = move |which: Option<NavLink>, svg: &'static str, text: &'static str, to: Option<Route>| {
            let ctx = ctx.clone();
            let on = which.is_some() && which == active;
            let c: Color = if on { Color::WHITE } else { Color::from((200, 200, 200)) };
            Focusable {
                width: Some(Size::fill()),
                ..Focusable::new(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .spacing(16.)
                        .padding(Gaps::new(14., 16., 14., 16.))
                        .corner_radius(10.)
                        .maybe(on, |el| el.background(theme().raised))
                        .child(SvgViewer::new(svg.as_bytes()).width(Size::px(22.)).height(Size::px(22.)).stroke(c))
                        .child(label().text(text).font_size(16.).color(c).maybe(on, |el| el.font_weight(FontWeight::BOLD))),
                    move |()| {
                        open.set(false);
                        match &to {
                            Some(to) => drop(RouterContext::get().push(to.clone())),
                            None => ctx.lock(),
                        }
                    },
                )
            }
        };
        let w = SHEET_W + self.left;
        // Scrolls: a sideways phone is too short for every entry.
        let entries = ScrollView::new()
            .width(Size::fill())
            .height(Size::flex(1.))
            .spacing(4.)
            .child(entry(Some(NavLink::Home), ICON_HOME, "Home", Some(Route::Home)))
            .child(entry(Some(NavLink::Series), ICON_SERIES, "Series", Some(Route::Browse { kind: "series".into() })))
            .child(entry(Some(NavLink::Movies), ICON_MOVIES, "Movies", Some(Route::Browse { kind: "movie".into() })))
            .child(entry(Some(NavLink::MyList), ICON_LIBRARY, "My List", Some(Route::MyList)))
            .child(entry(Some(NavLink::Friends), ICON_FRIENDS, "Friends", Some(Route::Friends)))
            .maybe(crate::downloads::supported(), |el| el.child(entry(None, crate::detail::ICON_DOWNLOAD, "Downloads", Some(Route::Downloads))))
            .child(rect().width(Size::fill()).height(Size::px(1.)).margin(Gaps::new(8., 0., 8., 0.)).background(theme().border))
            .child(entry(Some(NavLink::Account), ICON_ACCOUNT, "Account", Some(Route::Account)))
            .child(entry(Some(NavLink::Settings), ICON_SETTINGS, "Settings", Some(Route::Settings)))
            .maybe(switch, |el| el.child(entry(None, ICON_FRIENDS, "Switch profile", None)));
        let panel = rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::px(w))
            .height(Size::percent(100.))
            .padding(Gaps::new(self.top + 12., 12., 12., 12. + self.left))
            .content(Content::Flex)
            .background(theme().surface)
            .border(Border::new().fill(theme().border).width(BorderWidth { top: 0., right: 1., bottom: 0., left: 0. }))
            // Taps on the panel itself don't reach the dimmed backdrop's close.
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .child(rect().padding(Gaps::new(0., 8., 16., 8.)).child(logo(40.)))
            .child(entries);
        rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .layer(Layer::OverlayLevel(3))
            .background((0, 0, 0, 0.55 * v))
            .on_press(move |_| open.set(false))
            // An offset moves what's inside a rect, not the rect: this one carries the whole panel in.
            .child(layer().offset_x(-w * (1. - v)).child(panel))
    }
}

/// The phone layout's bottom tabs, in both looks.
pub fn tab_bar(active: Option<NavLink>) -> Rect {
    let item = move |which: NavLink, icon: &'static str, text: &'static str, to: Route| SideItem { icon, text, to, active: active == Some(which), items: SideItems::Stacked, mark: SideMark::Pill };
    rect()
        .width(Size::fill())
        .height(Size::px(TAB_BAR_H))
        .horizontal()
        .main_align(Alignment::SpaceEvenly)
        .cross_align(Alignment::Center)
        .background(theme().bg)
        .border(Border::new().fill(theme().border).width(BorderWidth { top: 1., right: 0., bottom: 0., left: 0. }))
        .child(item(NavLink::Home, ICON_HOME, "Home", Route::Home))
        .child(item(NavLink::Search, ICON_SEARCH, "Search", Route::Search))
        .child(item(NavLink::MyList, ICON_LIBRARY, "My List", Route::MyList))
        .child(item(NavLink::Addons, ICON_ADDONS, "Addons", Route::Addons))
        .child(item(NavLink::Settings, ICON_SETTINGS, "Settings", Route::Settings))
}

pub const TAB_BAR_H: f32 = 60.;

/// A sidebar link, drawn as the sidebar style says; lighter on hover.
#[derive(PartialEq)]
struct SideItem {
    icon: &'static str,
    text: &'static str,
    to: Route,
    active: bool,
    items: SideItems,
    mark: SideMark,
}

impl Component for SideItem {
    fn render(&self) -> impl IntoElement {
        let mut hovered = use_state(|| false);
        let (on, mark) = (self.active, self.mark);
        let accent: Color = theme().accent.into();
        let color = use_animation_transition(self.active || *hovered.read(), |from, to| {
            let c = |bright: bool| if bright { (255, 255, 255) } else { theme().muted };
            AnimColor::new(c(from), c(to)).time(HOVER_MS)
        });
        let c: Color = (&*color.read()).into();
        let to = self.to.clone();
        let icon = SvgViewer::new(self.icon.as_bytes()).width(Size::px(22.)).height(Size::px(22.)).stroke(c);
        let face = match self.items {
            SideItems::Stacked => rect()
                .width(Size::px(64.))
                .padding(Gaps::new(9., 0., 7., 0.))
                .spacing(5.)
                .cross_align(Alignment::Center)
                .child(icon)
                .child(label().text(self.text).font_size(11.).color(c).maybe(on, |el| el.font_weight(FontWeight::BOLD))),
            SideItems::Icons => rect().width(Size::px(48.)).height(Size::px(48.)).center().child(icon),
        };
        let face = match mark {
            SideMark::Pill => face.corner_radius(12.).maybe(on, |el| el.background(theme().raised)),
            SideMark::Lens if on && crate::glass::on() => rect().child(crate::glass::wrap(face, crate::glass::Kind::Clear, 14.)),
            SideMark::Lens => face.corner_radius(14.).maybe(on, |el| el.background((255, 255, 255, 0.16)).border(Border::new().fill((255, 255, 255, 0.25)).width(1.)).shadow(Shadow::new().inset().y(1.).color((255, 255, 255, 0.3)))),
            // A 3px accent bar against its left edge.
            SideMark::Bar => rect().horizontal().cross_align(Alignment::Center).child(rect().width(Size::px(3.)).height(Size::px(28.)).corner_radius(2.).background(if on { accent } else { Color::TRANSPARENT })).child(face),
        };
        Focusable {
            radius: 12.,
            grow: 1.,
            rail: true,
            ..Focusable::new(face.on_pointer_enter(move |_| hovered.set(true)).on_pointer_leave(move |_| hovered.set(false)), move |()| drop(RouterContext::get().push(to.clone())))
        }
    }
}
