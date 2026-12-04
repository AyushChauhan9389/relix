//! Themes in Settings: picking one, and the editor for the viewer's own ([`Custom`]).

use freya::prelude::*;
use freya::router::*;

use crate::focus::{Field, Focusable, use_page_scroller, use_scroller};
use crate::home::button;
use crate::theme::{self, Custom, Look, MAX_BG, Rgb, theme};
use crate::{Ctx, Route};

/// The colours an editor offers: name, and whether text sits on it (so it must stay dark).
const SLOTS: [(&str, bool); 10] = [
    ("Background", true),
    ("Cards", true),
    ("Buttons and chips", true),
    ("Lines", true),
    ("Dim text", false),
    ("Accent", false),
    ("Play button", false),
    ("Play button text", false),
    ("Main buttons", false),
    ("Main button text", false),
];

fn slot(t: &mut Custom, i: usize) -> &mut Rgb {
    match i {
        0 => &mut t.bg,
        1 => &mut t.surface,
        2 => &mut t.raised,
        3 => &mut t.border,
        4 => &mut t.muted,
        5 => &mut t.accent,
        6 => &mut t.cta.0,
        7 => &mut t.cta.1,
        8 => &mut t.primary.0,
        _ => &mut t.primary.1,
    }
}

/// `c`, darkened to the limit when text sits on slot `i`.
fn fit(i: usize, c: Rgb) -> Rgb {
    let (h, s, v) = theme::rgb_to_hsv(c);
    if SLOTS[i].1 && v > MAX_BG { theme::hsv_to_rgb((h, s, MAX_BG)) } else { c }
}

fn dot(c: Rgb, size: f32) -> Rect {
    rect().width(Size::px(size)).height(Size::px(size)).corner_radius(size / 2.).background(c).border(Border::new().fill((255, 255, 255, 0.25)).width(1.))
}

/// Settings' Themes tab: every theme as a card with a preview in its own colours and layout.
/// Built-in ones first, then the viewer's own, which can be edited, duplicated and deleted.
#[derive(PartialEq)]
pub struct Gallery;

impl Component for Gallery {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let mut rev = use_state(|| 0u32);
        // The own theme whose Delete was pressed once.
        let mut sure = use_state(|| None::<String>);
        let _ = rev.read();
        let (current, _) = ctx.theme.read().clone();
        let phone = theme::phone();
        let edit = |id: String| EventHandler::new(move |()| drop(RouterContext::get().push(Route::ThemeEditor { id: id.clone() })));
        let small = |text: &'static str, fg: Color, on_press: EventHandler<()>| Focusable {
            radius: 6.,
            ..Focusable::new(rect().padding(Gaps::new(6., 12., 6., 12.)).corner_radius(6.).background(theme().raised).child(label().text(text).font_size(13.).font_weight(FontWeight::BOLD).color(fg)), on_press)
        };
        let card = |id: &str, t: &Custom, own: bool| {
            let on = id == current;
            let (use_ctx, copy_ctx, del_ctx) = (ctx.clone(), ctx.clone(), ctx.clone());
            let (use_id, del_id, copy) = (id.to_owned(), id.to_owned(), t.clone());
            let asked = sure.read().as_deref() == Some(id);
            let actions = rect()
                .horizontal()
                .spacing(6.)
                .child(if on {
                    rect().padding(Gaps::new(6., 12., 6., 12.)).corner_radius(6.).background((255, 255, 255)).child(label().text("In use").font_size(13.).font_weight(FontWeight::BOLD).color((0, 0, 0))).into_element()
                } else {
                    small("Use", Color::WHITE, EventHandler::new(move |()| use_ctx.set_theme(&use_id))).into_element()
                })
                .maybe(own, |el| el.child(small("Edit", Color::WHITE, edit(id.to_owned()))))
                // A copy to change: the way to start from a built-in theme.
                .child(small("Duplicate", Color::WHITE, EventHandler::new(move |()| {
                    let id = crate::profiles::new_id("c");
                    let name: String = format!("{} copy", copy.name).chars().take(30).collect();
                    copy_ctx.save_theme(&id, Some(&Custom { name, ..copy.clone() }));
                    drop(RouterContext::get().push(Route::ThemeEditor { id }));
                })))
                .maybe(own, |el| el.child(small(if asked { "Really delete" } else { "Delete" }, theme::ERROR.into(), EventHandler::new(move |()| {
                    if !asked {
                        return sure.set(Some(del_id.clone()));
                    }
                    del_ctx.save_theme(&del_id, None);
                    sure.set(None);
                    rev.with_mut(|mut r| *r += 1);
                }))));
            rect()
                .width(if phone { Size::fill() } else { Size::px(300.) })
                .padding(Gaps::new_all(12.))
                .spacing(10.)
                .corner_radius(theme().radius.max(8.))
                .background(theme().surface)
                .border(Border::new().fill(if on { (255, 255, 255, 1.) } else { (255, 255, 255, 0.) }).width(2.))
                .child(preview(t))
                .child(label().text(t.name.clone()).font_size(16.).font_weight(FontWeight::BOLD).max_lines(1))
                .child(actions)
                .into_element()
        };
        let grid = |themes: Vec<Element>| rect().width(Size::fill()).spacing(12.).children(themes.chunks(if phone { 1 } else { 3 }).map(|row| rect().horizontal().spacing(12.).children(row.to_vec()).into_element()));
        let heading = |text: &'static str| label().text(text).font_size(12.).font_weight(FontWeight::BOLD).color(theme().muted).margin(Gaps::new(16., 0., 0., 0.));
        let own = ctx.custom_themes();
        rect()
            .width(Size::fill())
            .spacing(12.)
            .child(heading("BUILT IN"))
            .child(grid(theme::built_in().iter().map(|(id, t)| card(id, t, false)).collect()))
            .child(heading("YOUR THEMES"))
            .maybe(own.is_empty(), |el| el.child(label().text("None yet. Make one from the theme in use, or duplicate a built-in one.").font_size(13.).color(theme().muted)))
            .child(grid(own.iter().map(|(id, t)| card(id, t, true)).collect()))
            .child(rect().child(Focusable::new(button("New theme", theme().primary.0, theme().primary.1), edit("new".into()))))
    }
}

/// A small screen in the draft's colours: nav, a title with its buttons, posters and a card.
fn preview(t: &Custom) -> Rect {
    let p = t.palette();
    let small = |text: &'static str, bg: Color, fg: Color| rect().padding(Gaps::new(5., 10., 5., 10.)).corner_radius(p.radius.min(8.)).background(bg).child(label().text(text).font_size(11.).font_weight(FontWeight::BOLD).color(fg));
    let nav = if p.sidebar {
        rect().width(Size::px(34.)).height(Size::fill()).cross_align(Alignment::Center).padding(Gaps::new(10., 0., 0., 0.)).spacing(8.).children((0..4).map(|i| {
            rect().width(Size::px(22.)).height(Size::px(22.)).corner_radius(7.).background(if i == 0 { p.raised } else { p.bg }).center().child(rect().width(Size::px(10.)).height(Size::px(10.)).corner_radius(5.).background(if i == 0 { (255, 255, 255) } else { p.muted })).into_element()
        }))
    } else {
        rect().width(Size::fill()).horizontal().cross_align(Alignment::Center).spacing(10.).padding(Gaps::new(8., 12., 8., 12.)).border(Border::new().fill(p.border).width(BorderWidth { top: 0., right: 0., bottom: 1., left: 0. }))
            .child(label().text("Home").font_size(11.).font_weight(FontWeight::BOLD))
            .child(label().text("Series").font_size(11.).color(p.muted))
            .child(label().text("Movies").font_size(11.).color(p.muted))
    };
    let body = rect()
        .width(Size::flex(1.))
        .padding(Gaps::new_all(12.))
        .spacing(10.)
        .child(label().text("A Title").font_size(18.).font_weight(FontWeight::BOLD))
        .child(label().text("2024 · Drama · 2 h 10 min").font_size(11.).color(p.muted))
        .child(
            rect().horizontal().spacing(6.)
                .child(small("Play", p.cta.0.into(), p.cta.1.into()))
                .child(small("My List", p.secondary.into(), Color::WHITE))
                .child(small("Sign in", p.primary.0.into(), p.primary.1.into())),
        )
        .child(rect().horizontal().spacing(6.).children((0..4).map(|i| {
            rect().width(Size::px(46.)).height(Size::px(68.)).corner_radius(p.radius).background(p.placeholder).main_align(Alignment::End).overflow(Overflow::Clip)
                .maybe(i == 0, |el| el.child(rect().width(Size::fill()).height(Size::px(3.)).background(p.track).child(rect().width(Size::percent(60.)).height(Size::fill()).background(p.accent))))
                .into_element()
        })))
        .child(
            rect().width(Size::fill()).padding(Gaps::new_all(10.)).spacing(6.).corner_radius(p.radius).background(p.surface)
                .child(label().text("A card").font_size(12.).font_weight(FontWeight::BOLD))
                .child(label().text("Addons, streams and settings sit on these.").font_size(11.).color(p.muted))
                .child(rect().padding(Gaps::new(4., 10., 4., 10.)).corner_radius(12.).background(p.raised).child(label().text("Chip").font_size(11.))),
        );
    let screen = rect().width(Size::fill()).corner_radius(12.).overflow(Overflow::Clip).background(p.bg).color(Color::WHITE).border(Border::new().fill((255, 255, 255, 0.2)).width(1.)).content(Content::Flex);
    // The same height in both layouts, so a row of them lines up.
    let screen = screen.height(Size::px(316.));
    if p.sidebar { screen.horizontal().child(nav).child(body) } else { screen.child(nav).child(body) }
}

/// A slider under a strip showing what it runs through.
fn slide(name: &'static str, strip: LinearGradient, value: f32, on_moved: impl Into<EventHandler<f64>>) -> Rect {
    rect()
        .width(Size::fill())
        .spacing(4.)
        .child(label().text(name).font_size(12.).color(theme().muted))
        .child(rect().width(Size::fill()).height(Size::px(10.)).corner_radius(5.).background(strip))
        .child(Slider::new(on_moved).value(value as f64).size(Size::fill()))
}

/// Left to right through `colours`.
fn strip(colours: &[Rgb]) -> LinearGradient {
    let last = (colours.len() - 1).max(1) as f32;
    colours.iter().enumerate().fold(LinearGradient::new().angle(270.), |g, (i, c)| g.stop((*c, i as f32 / last * 100.)))
}

const SWATCHES: [Rgb; 12] = [
    (229, 9, 20), (255, 107, 53), (255, 176, 32), (52, 199, 120), (0, 191, 165), (56, 152, 255),
    (123, 91, 245), (236, 72, 153), (255, 255, 255), (170, 170, 170), (30, 30, 30), (0, 0, 0),
];

/// The page for one of the viewer's own themes; `id` "new" starts one from the theme in use.
#[derive(PartialEq)]
pub struct ThemeEditor {
    pub id: String,
}

impl Component for ThemeEditor {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let new = self.id == "new";
        let start = use_hook(|| {
            if new {
                Some(Custom { name: "My theme".into(), ..ctx.theme.peek().1.clone() })
            } else {
                ctx.store.get::<Option<Custom>>(&ctx.profile(), "themes", &self.id).ok().flatten().flatten()
            }
        });
        let Some(start) = start else {
            return rect()
                .expanded()
                .padding(Gaps::new(theme::top(), theme::side(), 0., theme::side()))
                .spacing(16.)
                .child(label().text("This theme was deleted.").font_size(20.))
                .child(Focusable::new(button("‹ Back", theme().raised, (255, 255, 255)), |()| RouterContext::get().go_back()))
                .into_element();
        };
        let (save_ctx, del_ctx, id) = (ctx.clone(), ctx.clone(), self.id.clone());
        let del_id = id.clone();
        Editor {
            start,
            new,
            on_save: EventHandler::new(move |t: Custom| {
                let id = if new { crate::profiles::new_id("c") } else { id.clone() };
                save_ctx.save_theme(&id, Some(&t));
                save_ctx.set_theme(&id);
                RouterContext::get().go_back();
            }),
            on_delete: EventHandler::new(move |()| {
                del_ctx.save_theme(&del_id, None);
                RouterContext::get().go_back();
            }),
        }
        .into_element()
    }
}

/// The theme editor itself. The app takes the colours on Save: until then they show in the preview.
#[derive(PartialEq)]
struct Editor {
    start: Custom,
    new: bool,
    on_save: EventHandler<Custom>,
    on_delete: EventHandler<()>,
}

impl Component for Editor {
    fn render(&self) -> impl IntoElement {
        let page = use_scroller();
        use_page_scroller(page);
        let phone = theme::phone();
        let new = self.new;
        let start = self.start.clone();
        let mut draft = use_state(|| start);
        let name = use_state(|| draft.peek().name.clone());
        // The real top bar or sidebar tries out the style being picked, until the editor closes.
        let ctx = use_consume::<Ctx>();
        let mut nav_draft = ctx.nav_draft;
        use_drop(move || nav_draft.set(None));
        let app_look = *ctx.look.read();
        let mut sel = use_state(|| 5usize);
        let first = *slot(&mut draft.peek().clone(), 5);
        let mut hsv = use_state(|| theme::rgb_to_hsv(first));
        let mut code = use_state(|| theme::hex(first));
        // A colour typed as a hex code.
        use_side_effect(move || {
            let typed = theme::parse_hex(&code.read()).map(|c| fit(*sel.peek(), c));
            let mut t = draft.peek().clone();
            let c = slot(&mut t, *sel.peek());
            if let Some(typed) = typed.filter(|typed| typed != c) {
                *c = typed;
                hsv.set(theme::rgb_to_hsv(typed));
                draft.set(t);
            }
        });
        let t = draft.read().clone();
        let chosen = *sel.read();
        // Sets the chosen colour from the sliders or a swatch.
        let mut put = move |c: Rgb, keep_hsv: bool| {
            let c = fit(*sel.peek(), c);
            let mut t = draft.peek().clone();
            *slot(&mut t, *sel.peek()) = c;
            draft.set(t);
            if !keep_hsv {
                hsv.set(theme::rgb_to_hsv(c));
            }
            code.set(theme::hex(c));
        };
        let (h, s, v) = *hsv.read();
        let dark = SLOTS[chosen].1;
        let top = if dark { MAX_BG } else { 1. };
        let mut slid = move |next: (f32, f32, f32)| {
            hsv.set(next);
            put(theme::hsv_to_rgb(next), true);
        };
        let picker = rect()
            .width(Size::fill())
            .padding(Gaps::new(4., 12., 14., 12.))
            .spacing(12.)
            // Phones: the preview sits with the sliders, not at the top of a long page.
            .maybe(phone, |el| el.child(preview(&t)))
            .child(slide("Colour", strip(&[(255, 0, 0), (255, 255, 0), (0, 255, 0), (0, 255, 255), (0, 0, 255), (255, 0, 255), (255, 0, 0)]), h / 3.6, move |x: f64| slid((x as f32 * 3.6, s, v))))
            .child(slide("Strength", strip(&[theme::hsv_to_rgb((h, 0., v)), theme::hsv_to_rgb((h, 1., v))]), s * 100., move |x: f64| slid((h, x as f32 / 100., v))))
            .child(slide(if dark { "Brightness (kept dark: text sits on this)" } else { "Brightness" }, strip(&[(0, 0, 0), theme::hsv_to_rgb((h, s, top))]), v / top * 100., move |x: f64| slid((h, s, x as f32 / 100. * top))))
            .child(
                rect().horizontal().cross_align(Alignment::Center).spacing(10.)
                    .child(label().text("Hex").font_size(12.).color(theme().muted))
                    .child(Field(Input::new(code).width(Size::px(120.)).placeholder("#e50914"))),
            )
            .children(SWATCHES.chunks(if phone { 6 } else { 12 }).map(|row| {
                rect().horizontal().spacing(8.).children(row.iter().map(|c| {
                    let c = *c;
                    Focusable { radius: 13., ..Focusable::new(dot(fit(chosen, c), 26.), move |()| put(c, false)) }.into_element()
                })).into_element()
            }));
        let colours = rect().width(Size::fill()).corner_radius(theme().radius).background(theme().surface).padding(Gaps::new_all(6.)).children(SLOTS.iter().enumerate().map(|(i, (title, _))| {
            let c = *slot(&mut t.clone(), i);
            let on = i == chosen;
            let row = Focusable {
                radius: 8.,
                width: Some(Size::fill()),
                ..Focusable::new(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::Flex)
                        .cross_align(Alignment::Center)
                        .spacing(12.)
                        .padding(Gaps::new(10., 12., 10., 12.))
                        .corner_radius(8.)
                        .maybe(on, |el| el.background(theme().raised))
                        .child(dot(c, 22.))
                        .child(label().width(Size::flex(1.)).text(*title).font_size(15.).maybe(on, |el| el.font_weight(FontWeight::BOLD)))
                        .child(label().text(theme::hex(c)).font_size(13.).color(theme().muted)),
                    move |()| {
                        sel.set(i);
                        hsv.set(theme::rgb_to_hsv(c));
                        code.set(theme::hex(c));
                    },
                )
            };
            // The selector opens under the colour it changes.
            rect().width(Size::fill()).child(row).maybe(on, |el| el.child(picker.clone())).into_element()
        }));
        let layout = |look: Look, text: &'static str| {
            let on = t.layout == look;
            Focusable {
                radius: 6.,
                ..Focusable::new(
                    rect().padding(Gaps::new(8., 18., 8., 18.)).corner_radius(6.).maybe(on, |el| el.background((255, 255, 255))).child(label().text(text).font_size(14.).font_weight(FontWeight::BOLD).color(if on { (0, 0, 0) } else { theme().muted })),
                    move |()| {
                        let mut d = draft.write();
                        if d.layout != look {
                            d.layout = look;
                            // Its first style: the other layout's ids mean nothing here.
                            d.nav = String::new();
                            nav_draft.set(None);
                        }
                    },
                )
            }
        };
        let styles: Vec<(&'static str, &'static str)> = if t.layout == Look::Stremio { crate::home::sidebar_styles().collect() } else { crate::home::top_bar_styles().collect() };
        let current_style = styles.iter().find(|(id, _)| *id == t.nav).map_or(styles[0].0, |(id, _)| id);
        let style_chip = |(id, title): &(&'static str, &'static str)| {
            let (on, id, layout) = (*id == current_style, *id, t.layout);
            Focusable {
                radius: 8.,
                ..Focusable::new(
                    rect().padding(Gaps::new(8., 14., 8., 14.)).corner_radius(8.).background(if on { Color::WHITE } else { theme().raised.into() }).child(label().text(*title).font_size(14.).font_weight(FontWeight::BOLD).color(if on { (0, 0, 0) } else { (225, 225, 225) })),
                    move |()| {
                        draft.write().nav = id.to_owned();
                        // Shown live when the app wears this layout already.
                        nav_draft.set((layout == app_look).then(|| id.to_owned()));
                    },
                )
            }
            .into_element()
        };
        let style_rows = styles.chunks(if phone { 2 } else { 5 }).map(|row| rect().horizontal().spacing(6.).children(row.iter().map(style_chip)).into_element()).collect::<Vec<_>>();
        let heading = |text: &'static str| label().text(text).font_size(12.).font_weight(FontWeight::BOLD).color(theme().muted).margin(Gaps::new(8., 0., 0., 0.));
        let (on_save, on_delete) = (self.on_save.clone(), self.on_delete.clone());
        let save = move |()| {
            let mut t = draft.peek().clone();
            let typed = name.peek().trim().to_owned();
            t.name = if typed.is_empty() { "My theme".into() } else { typed.chars().take(30).collect() };
            on_save.call(t);
        };
        let controls = rect()
            .width(if phone { Size::fill() } else { Size::flex(1.) })
            .max_width(Size::px(560.))
            .spacing(10.)
            .child(heading("NAME"))
            .child(Field(Input::new(name).width(Size::fill()).placeholder("My theme")))
            .child(heading("LAYOUT"))
            .child(
                rect().horizontal().padding(Gaps::new_all(3.)).spacing(3.).corner_radius(8.).background(theme().raised)
                    .child(layout(Look::Netflix, "Top bar"))
                    .child(layout(Look::Stremio, "Sidebar")),
            )
            .child(heading(if t.layout == Look::Stremio { "SIDEBAR STYLE" } else { "TOP BAR STYLE" }))
            .maybe(t.layout != app_look, |el| el.child(label().text("Save to see it: the app has the other layout right now.").font_size(13.).color(theme().muted)))
            .children(style_rows)
            .child(heading("HOME"))
            .child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(12.)
                    .child(Switch::new(WritableSetter::new(Readable::from_value(t.hero()), move |on: bool| draft.write().hero = Some(on))))
                    .child(rect().spacing(2.).child(label().text("Featured titles slider").font_size(15.)).child(label().text("The big rotating titles at the top of Home. Off: Home starts with its rows.").font_size(13.).color(theme().muted))),
            )
            .child(heading("COLOURS"))
            .child(colours)
            .child(heading("CORNERS"))
            .child(Slider::new(move |x: f64| draft.write().radius = (x as f32 / 100. * 24.).round()).value((t.radius / 24. * 100.) as f64).size(Size::fill()))
            .child(
                rect().horizontal().spacing(8.).margin(Gaps::new(12., 0., 0., 0.))
                    .child(Focusable::new(button("Save and use", theme().primary.0, theme().primary.1), save))
                    .child(Focusable::new(button("Cancel", theme().secondary, (255, 255, 255)), |()| RouterContext::get().go_back()))
                    .maybe(!new, |el| el.child(Focusable::new(button("Delete", theme().secondary, theme::ERROR), move |()| on_delete.call(())))),
            );
        let shown = rect().width(Size::px(360.)).spacing(8.).child(heading("PREVIEW")).child(preview(&t));
        let both = if phone { rect().width(Size::fill()).child(controls) } else { rect().width(Size::fill()).horizontal().content(Content::Flex).spacing(32.).child(controls).child(shown) };
        page.wrap(
            ScrollView::new_controlled(page.controller).scroll_with_arrows(false).drag_scrolling(false).child(
                rect()
                    .width(Size::fill())
                    .padding(Gaps::new(theme::top(), theme::side(), 48., theme::side()))
                    .spacing(12.)
                    .child(label().text(if new { "New theme" } else { "Edit theme" }).font_size(32.).font_weight(FontWeight::BOLD))
                    .child(both),
            ),
        )
        .into_element()
    }
}
