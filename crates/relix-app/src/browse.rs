use std::collections::HashSet;
use std::rc::Rc;

use freya::prelude::*;
use relix_proto::addon::{Catalog, CatalogResponse, ExtraProp, MetaPreview, discover_catalogs};
use crate::net::Tasks as JoinSet;

use crate::filter::{Filter, Sort, apply, year_bounds};
use crate::focus::{Focusable, Scroller, use_page_scroller, use_scroller};
use crate::home::{GridFooter, chip, poster_grid};
use crate::theme::theme;
use crate::{Ctx, get};


/// Discover: one catalog of a type at a time, narrowed by genres (several, all or any), years,
/// rating and watched state, and sorted; loads a page at a time.
#[derive(PartialEq)]
pub struct Browse {
    pub kind: String,
}

impl Component for Browse {
    fn render(&self) -> impl IntoElement {
        browse(&self.kind, 0)
    }
}

/// The same screen opened on one catalog: a Home row's "View all".
#[derive(PartialEq)]
pub struct BrowseCatalog {
    pub kind: String,
    /// Its index among `discover_catalogs` for `kind` (not counting TMDB).
    pub catalog: usize,
}

impl Component for BrowseCatalog {
    fn render(&self) -> impl IntoElement {
        // TMDB, when this build has it, is the first chip.
        browse(&self.kind, self.catalog + usize::from(crate::tmdb::enabled()))
    }
}

/// What a Browse screen had when it was left: opening a title unmounts it, and Back should return
/// to the same catalog, filters, loaded titles and scroll position, without loading again.
#[derive(Clone, Default)]
struct Remembered {
    picked: usize,
    filter: Filter,
    items: Rc<Vec<MetaPreview>>,
    skips: Vec<usize>,
    more: bool,
    scroll_y: i32,
}

thread_local! {
    /// Keyed by the route's (type, catalog).
    static REMEMBERED: std::cell::RefCell<std::collections::HashMap<(String, usize), Remembered>> = Default::default();
}

fn browse(kind_name: &String, start: usize) -> impl IntoElement + use<> {
    {
        let ctx = use_consume::<Ctx>();
        // Pages load as tasks of this screen: the footer that asks for one is gone by the time it lands.
        let scope = use_hook(current_scope_id);
        let page = use_scroller();
        let (catalog_row, genre_row) = (use_scroller(), use_scroller());
        use_page_scroller(page);
        // Movies <-> Series reuses this component with a new `kind`.
        let kind = use_reactive(kind_name);
        let mut last_kind = use_state(|| kind_name.clone());
        let route = (kind_name.clone(), start);
        let saved = use_hook({
            let route = route.clone();
            move || REMEMBERED.with(|r| r.borrow().get(&route).cloned())
        });
        // Back from a title: the titles are already here, so the first load is skipped.
        let restored = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(saved.as_ref().is_some_and(|s| !s.items.is_empty()))));
        let mut picked = use_state(|| saved.as_ref().map_or(start, |s| s.picked));
        let mut filter = use_state(|| saved.as_ref().map(|s| s.filter.clone()).unwrap_or_default());
        let mut items = use_state(|| saved.as_ref().map(|s| s.items.to_vec()).unwrap_or_default());
        // Items received per request so far: the next page's `skip` for each.
        let mut skips = use_state(|| saved.as_ref().map(|s| s.skips.clone()).unwrap_or_default());
        let mut more = use_state(|| saved.as_ref().is_some_and(|s| s.more));
        let mut loading = use_state(|| !restored.get());
        use_hook({
            let (mut controller, y) = (page.controller, saved.as_ref().map_or(0, |s| s.scroll_y));
            move || controller.scroll_to_y(y)
        });
        // Kept up to date, so leaving at any moment is remembered. The titles are copied only when
        // they change, the scroll position on its own as it moves.
        use_side_effect({
            let route = route.clone();
            move || {
                let (picked, filter, items, skips, more) = (*picked.read(), filter.read().clone(), Rc::new(items.read().clone()), skips.read().clone(), *more.read());
                REMEMBERED.with(|r| {
                    let mut r = r.borrow_mut();
                    let scroll_y = r.get(&route).map_or(0, |s| s.scroll_y);
                    r.insert(route.clone(), Remembered { picked, filter, items, skips, more, scroll_y });
                });
            }
        });
        use_side_effect({
            let (route, controller) = (route.clone(), page.controller);
            move || {
                let (_, y): (i32, i32) = controller.into();
                REMEMBERED.with(|r| r.borrow_mut().entry(route.clone()).or_default().scroll_y = y);
            }
        });
        // Why the last page didn't load (shown instead of "Nothing in this catalog").
        let mut failed = use_state(|| None::<String>);
        // Bumped on every fresh load, so answers for an older filter are dropped.
        let mut generation = use_state(|| 0u64);
        // Read once per visit, not on every render (it's the whole watched history).
        let watched: HashSet<String> = use_hook({
            let ctx = ctx.clone();
            move || ctx.store.list::<bool>(&ctx.profile(), "watched").unwrap_or_default().into_iter().map(|(k, _)| k).collect()
        });

        // The chips: TMDB first (no addon index; its catalog only lists its genres), then every
        // addon catalog of this type.
        let catalogs = move |ctx: &Ctx| -> Vec<(Option<usize>, Catalog)> {
            let addons = ctx.all_addons();
            let kind = kind.read().clone();
            let tmdb = crate::tmdb::enabled().then(|| {
                let genres = crate::tmdb::genres(&kind).iter().map(|(_, n)| (*n).to_owned()).collect();
                let genre = ExtraProp { name: "genre".into(), is_required: false, options: genres };
                (None, Catalog { r#type: kind.clone(), id: "tmdb".into(), name: Some("All titles · TMDB".into()), extra: vec![genre], extra_required: vec![], extra_supported: vec![] })
            });
            tmdb.into_iter().chain(discover_catalogs(&addons, &kind).map(|(i, c)| (Some(i), c.clone()))).collect()
        };

        // Fetches the next page for every genre request; a fresh load (`reset`) replaces the grid.
        let mut load = {
            let ctx = ctx.clone();
            move |reset: bool| {
                let ctx = ctx.clone();
                let Some((i, c)) = catalogs(&ctx).get(*picked.peek()).cloned() else {
                    loading.set(false);
                    return;
                };
                failed.set(None);
                if reset {
                    let next = *generation.peek() + 1;
                    generation.set(next);
                    items.set(vec![]);
                }
                let gen_now = *generation.peek();
                let Some(i) = i else {
                    // TMDB filters on its side: one request per page, numbered from 1.
                    let page = if reset { 1 } else { skips.peek().first().copied().unwrap_or(0) + 1 };
                    let (f, kind) = (filter.peek().clone(), kind.peek().clone());
                    let hidden: HashSet<String> = crate::library::not_interested(&ctx.store, &ctx.profile()).into_iter().map(|m| m.id).collect();
                    loading.set(true);
                    spawn_in_scope(async move {
                        let found = crate::tmdb::discover(&ctx.http, &kind, &f, page as u32, ctx.tmdb_hide()).await;
                        if *generation.peek() != gen_now {
                            return;
                        }
                        match found {
                            Ok((metas, has_more)) => {
                                more.set(has_more);
                                skips.set(vec![page]);
                                let seen: HashSet<String> = items.peek().iter().map(|m| m.id.clone()).collect();
                                items.write().extend(metas.into_iter().filter(|m| !seen.contains(&m.id) && !hidden.contains(&m.id)));
                            }
                            Err(e) => {
                                crate::log!("browse: {e}");
                                more.set(false);
                                failed.set(Some("Couldn't reach TMDB. Check your connection, or pick another catalog.".into()));
                            }
                        }
                        loading.set(false);
                    }, scope);
                    return;
                };
                let genres = requested_genres(&c, &filter.peek());
                let page_skips: Vec<usize> = if reset { vec![0; genres.len()] } else { skips.peek().clone() };
                let addons = ctx.all_addons();
                loading.set(true);
                spawn_in_scope(async move {
                    let mut set = JoinSet::new();
                    for (n, g) in genres.iter().enumerate() {
                        let url = c.discover_request(g.as_deref(), page_skips[n]).url(&addons[i]);
                        let http = ctx.http.clone();
                        set.spawn(async move { (n, get::<CatalogResponse>(http, url).await) });
                    }
                    let mut pages = vec![vec![]; genres.len()];
                    while let Some(Ok((n, res))) = set.join_next().await {
                        match res {
                            Ok(r) => pages[n] = r.metas,
                            Err(e) => crate::log!("browse: {e}"),
                        }
                    }
                    if *generation.peek() != gen_now {
                        return;
                    }
                    more.set(pages.iter().any(|p| !p.is_empty()));
                    skips.set(page_skips.iter().zip(&pages).map(|(s, p)| s + p.len()).collect());
                    // Several genres (match any): merge their pages, each title once.
                    let mut seen: HashSet<String> = items.peek().iter().map(|m| m.id.clone()).collect();
                    let fresh: Vec<MetaPreview> = pages.into_iter().flatten().filter(|m| seen.insert(m.id.clone())).collect();
                    items.write().extend(fresh);
                    loading.set(false);
                }, scope);
            }
        };

        use_side_effect({
            let (ctx, mut load) = (ctx.clone(), load.clone());
            move || {
                let k = kind.read().clone();
                let _ = (picked.read(), ctx.all_addons());
                // Addon catalogs need new requests only for genres; other filters work on what's
                // loaded. TMDB answers every filter itself.
                let _ = (filter.read().genres.clone(), filter.read().match_any);
                if catalogs(&ctx).get(*picked.peek()).is_some_and(|(i, _)| i.is_none()) {
                    let f = filter.read();
                    let _ = (f.years, f.min_rating, f.sort, f.country, f.hide_animation);
                }
                if *last_kind.peek() != k {
                    // A new type starts from its first catalog, unfiltered; those writes rerun this.
                    last_kind.set(k);
                    picked.set(0);
                    filter.set(Filter::default());
                    return;
                }
                if restored.replace(false) {
                    return;
                }
                load(true);
            }
        });

        let list = catalogs(&ctx);
        let current = list.get(*picked.read()).map(|(_, c)| c.clone());
        let addons = ctx.all_addons();
        let first_addon = list.iter().find_map(|(i, _)| *i);
        let several_addons = list.iter().any(|(i, _)| i.is_some() && *i != first_addon);
        let from_tmdb = list.get(*picked.read()).is_some_and(|(i, _)| i.is_none());
        let f = filter.read().clone();
        let loaded = items.read().clone();
        let shown = apply(&loaded, &f, &watched);
        let title = match kind_name.as_str() {
            "movie" => "Movies".to_owned(),
            "series" => "Series".to_owned(),
            other => other.to_owned(),
        };
        let first_load = *loading.read() && loaded.is_empty();
        let footer = (!list.is_empty()).then(|| GridFooter {
            loading: *loading.read() && !loaded.is_empty(),
            more: *more.read(),
            load_more: EventHandler::new(move |()| load(false)),
        });

        // The header scrolls above the grid, which builds only its visible rows.
        let header = rect()
                    .width(Size::fill())
                    .padding(Gaps::new(crate::theme::top(), 0., 14., 0.))
                    .spacing(14.)
                    .child(label().text(title).font_size(32.).font_weight(FontWeight::BOLD))
                    .child(chip_row(catalog_row, list.iter().enumerate().map(
                        |(n, (i, c))| {
                            let name = c.name.clone().unwrap_or_else(|| c.id.clone());
                            let text = match i {
                                Some(i) if several_addons => format!("{name} · {}", addons[*i].manifest.name),
                                _ => name,
                            };
                            Focusable { radius: 16., row: Some(catalog_row), ..Focusable::new(chip(text, n == *picked.read()), move |()| {
                                filter.set(Filter::default());
                                picked.set(n);
                            }) }
                            .into_element()
                        },
                    ).collect()))
                    .map(current.clone().filter(|c| !c.genres().is_empty()), |el, c| el.child(genre_chips(&c, &f, filter, genre_row)))
                    .maybe(!list.is_empty(), |el| el.child(filter_bar(&loaded, &f, filter, current.as_ref(), from_tmdb)))
                    .maybe(list.is_empty(), |el| el.child(label().text("No addon has a browsable catalog for this type.").color(theme().muted)))
                    .maybe(!first_load && !loaded.is_empty(), |el| {
                        el.child(label().text(format!("{} titles", shown.len())).font_size(13.).color(theme().muted))
                    })
                    .maybe(!first_load && shown.is_empty() && !*loading.read() && !list.is_empty(), |el| {
                        el.child(
                            label()
                                .text(if let Some(why) = failed.read().clone() { why } else if loaded.is_empty() { "Nothing in this catalog.".into() } else { "No titles match these filters yet. Loosen them, or wait while more load.".into() })
                                .color(theme().muted),
                        )
                    })
                    .into_element();
        rect()
            .expanded()
            .padding(Gaps::new(0., crate::theme::side(), 0., crate::theme::side()))
            .child(poster_grid(page, header, Rc::new(shown), Rc::default(), first_load, footer))
    }
}

/// The genre values to request: one per request. Catalogs that require a genre use one
/// (the chosen or default); otherwise none (whole catalog), the first (match all, the rest
/// filtered here), or each chosen genre (match any, merged).
fn requested_genres(c: &Catalog, f: &Filter) -> Vec<Option<String>> {
    let required = !c.discover_request(None, 0).extra.is_empty();
    match (&f.genres[..], required, f.match_any) {
        ([], true, _) => vec![None],
        ([], false, _) => vec![None],
        ([first, ..], true, _) | ([first, ..], false, false) => vec![Some(first.clone())],
        (several, false, true) => several.iter().cloned().map(Some).collect(),
    }
}

/// Genre chips: toggles (several at once) with an All/Any switch, or a single choice when the
/// catalog requires exactly one genre (e.g. Cinemeta's "New", where genres are years).
fn genre_chips(c: &Catalog, f: &Filter, mut filter: State<Filter>, row: Scroller) -> Element {
    let required = !c.discover_request(None, 0).extra.is_empty();
    let default = c.discover_request(None, 0).extra.first().map(|(_, g)| g.clone());
    let chip_for = |text: String, on: bool, pick: Box<dyn Fn(&mut Filter)>| {
        Focusable { radius: 16., row: Some(row), ..Focusable::new(chip(text, on), move |()| pick(&mut filter.write())) }.into_element()
    };
    let mut chips = vec![];
    if required {
        let active = f.genres.first().cloned().or(default);
        for g in c.genres() {
            let g2 = g.clone();
            chips.push(chip_for(g.clone(), active.as_deref() == Some(g), Box::new(move |f| f.genres = vec![g2.clone()])));
        }
    } else {
        chips.push(chip_for("All".into(), f.genres.is_empty(), Box::new(|f| f.genres.clear())));
        for g in c.genres() {
            let (g2, on) = (g.clone(), f.genres.contains(g));
            chips.push(chip_for(g.clone(), on, Box::new(move |f| {
                if let Some(at) = f.genres.iter().position(|x| *x == g2) {
                    f.genres.remove(at);
                } else {
                    f.genres.push(g2.clone());
                }
            })));
        }
    }
    let match_switch = (!required && f.genres.len() > 1).then(|| {
        segmented(&[("Match all", !f.match_any), ("Match any", f.match_any)], move |n| filter.write().match_any = n == 1)
    });
    rect()
        .width(Size::fill())
        .spacing(10.)
        .child(chip_row(row, chips))
        .maybe_child(match_switch)
        .into()
}

/// Year range, minimum rating, sort and hide-watched; choices come from what's loaded.
/// `every_year`: the catalog filters itself (TMDB), so every year is a choice, not just loaded ones.
fn filter_bar(loaded: &[MetaPreview], f: &Filter, mut filter: State<Filter>, current: Option<&Catalog>, every_year: bool) -> Rect {
    let this_year = 1970 + (crate::library::now() / 31_556_952) as u32;
    let bounds = if every_year { Some((1900, this_year)) } else { year_bounds(loaded) };
    let years: Vec<u32> = bounds.map(|(lo, hi)| (lo..=hi).rev().collect()).unwrap_or_default();
    // A catalog whose genres are years (e.g. "New") makes a year range pointless.
    let genres_are_years = current.is_some_and(|c| c.genres().first().is_some_and(|g| g.parse::<u32>().is_ok()));
    let (from, to) = f.years.or(bounds).unwrap_or_default();
    let year_select = |value: u32, set: fn(&mut Filter, u32, Option<(u32, u32)>)| {
        let years = years.clone();
        // Freya's menu has no height limit: a century of years ran off screen and the wheel
        // scrolled the page instead. The list scrolls inside its own box.
        let n = years.len() as f32;
        let items: Vec<Element> = years.into_iter().map(move |y| {
            MenuItem::new().selected(y == value).on_press(move |_| set(&mut filter.write(), y, bounds)).child(y.to_string()).into_element()
        }).collect();
        Select::new().selected_item(value.to_string()).children([ScrollView::new().width(Size::px(110.)).height(Size::px((n * 36.).min(320.))).children(items).into_element()])
    };
    let ratings = [(None, "Any"), (Some(6.), "6+"), (Some(7.), "7+"), (Some(8.), "8+")];

    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(24.)
        .content(Content::wrap_spacing(14.))
        .maybe(!years.is_empty() && !genres_are_years, |el| {
            el.child(field(
                "Years",
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .child(year_select(from, |f, y, b| {
                        let to = f.years.or(b).map(|(_, t)| t).unwrap_or(y);
                        f.years = Some((y.min(to), to.max(y)));
                    }))
                    .child(label().text("–").color(theme().muted))
                    .child(year_select(to, |f, y, b| {
                        let from = f.years.or(b).map(|(fr, _)| fr).unwrap_or(y);
                        f.years = Some((from.min(y), y.max(from)));
                    }))
                    .into(),
            ))
        })
        .child(field(
            "Rating",
            segmented(&ratings.map(|(r, t)| (t, f.min_rating == r)), move |n| filter.write().min_rating = ratings[n].0).into(),
        ))
        // Only TMDB knows where a title comes from.
        .maybe(every_year, |el| {
            let name = |c: Option<&str>| c.and_then(|c| crate::tmdb::COUNTRIES.iter().find(|(code, _)| *code == c)).map_or("Any", |(_, n)| *n);
            let choices: Vec<Option<&'static str>> = std::iter::once(None).chain(crate::tmdb::COUNTRIES.iter().map(|(c, _)| Some(*c))).collect();
            let items: Vec<Element> = choices
                .into_iter()
                .map(|c| MenuItem::new().selected(c == f.country).on_press(move |_| filter.write().country = c).child(name(c)).into_element())
                .collect();
            // Its own scrolling box, like the years: the list is longer than the screen.
            el.child(field("Country", Select::new().selected_item(name(f.country)).children([ScrollView::new().width(Size::px(200.)).height(Size::px(320.)).children(items).into_element()]).into()))
        })
        .child(field(
            "Sort",
            Select::new()
                .selected_item(Sort::ALL.iter().find(|(s, _)| *s == f.sort).map(|(_, t)| *t).unwrap_or_default())
                .children(Sort::ALL.map(|(s, t)| {
                    MenuItem::new().selected(s == f.sort).on_press(move |_| filter.write().sort = s).child(t).into_element()
                }))
                .into(),
        ))
        .child(field(
            "Watched",
            Focusable {
                radius: 16.,
                ..Focusable::new(chip("Hide watched".into(), f.hide_watched), move |()| {
                    let on = filter.peek().hide_watched;
                    filter.write().hide_watched = !on;
                })
            }
            .into(),
        ))
        .child(field(
            "Animation",
            Focusable {
                radius: 16.,
                ..Focusable::new(chip("Hide animation & anime".into(), f.hide_animation), move |()| {
                    let on = filter.peek().hide_animation;
                    filter.write().hide_animation = !on;
                })
            }
            .into(),
        ))
        .maybe(f.is_active(), |el| {
            el.child(field("", Focusable::new(label().text("Clear").font_size(14.).color(theme().muted), move |()| filter.set(Filter::default())).into()))
        })
}

/// A small label above a control.
fn field(name: &'static str, control: Element) -> Rect {
    rect().spacing(6.).child(label().text(name).font_size(12.).color(theme().muted)).child(control)
}

/// Joined toggle buttons; `on_pick` gets the chosen index.
fn segmented(options: &[(&'static str, bool)], on_pick: impl FnMut(usize) + Clone + 'static) -> Rect {
    rect()
        .horizontal()
        .padding(Gaps::new_all(3.))
        .spacing(3.)
        .corner_radius(8.)
        .background(theme().raised)
        .children(options.iter().enumerate().map(|(n, (text, on))| {
            let mut on_pick = on_pick.clone();
            Focusable {
                radius: 6.,
                ..Focusable::new(
                    rect()
                        .padding(Gaps::new(6., 12., 6., 12.))
                        .corner_radius(6.)
                        .maybe(*on, |el| el.background((255, 255, 255)))
                        .child(label().text(*text).font_size(13.).font_weight(FontWeight::BOLD).color(if *on { (0, 0, 0) } else { theme().muted })),
                    move |()| on_pick(n),
                )
            }
            .into_element()
        }))
}

/// One row of chips that scrolls sideways (wrapping squeezes the last chip on a line).
fn chip_row(row: Scroller, chips: Vec<Element>) -> Element {
    // `wrap` fills its parent, so the parent fixes the row's height.
    rect()
        .width(Size::fill())
        .height(Size::px(42.))
        .child(row.wrap(
            ScrollView::new_controlled(row.controller)
                .direction(Direction::Horizontal)
                .scroll_with_arrows(false)
                .drag_scrolling(false)
                .show_scrollbar(false)
                .child(rect().horizontal().padding(Gaps::new_all(4.)).spacing(8.).children(chips)),
        ))
        .into()
}

/// "More like this" for one title: TMDB's titles like it, ranked as For You ranks (tmdb::more_like).
#[derive(PartialEq)]
pub struct Similar {
    pub kind: String,
    pub id: String,
}

impl Component for Similar {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let page = use_scroller();
        use_page_scroller(page);
        let mut items = use_state(Vec::<MetaPreview>::new);
        let mut loading = use_state(|| true);
        let mut failed = use_state(|| false);
        use_hook({
            let (ctx, seed) = (ctx.clone(), crate::tmdb::Seed { imdb: self.id.clone(), kind: self.kind.clone(), weight: 1 });
            move || {
                spawn(async move {
                    let hidden: HashSet<String> = crate::library::not_interested(&ctx.store, &ctx.profile()).into_iter().map(|m| m.id).collect();
                    match crate::tmdb::more_like(&ctx.http, &seed, ctx.tmdb_hide()).await {
                        Ok(found) => items.set(found.into_iter().filter(|m| m.id != seed.imdb && !hidden.contains(&m.id)).collect()),
                        Err(e) => {
                            crate::log!("more like this: {e}");
                            failed.set(true);
                        }
                    }
                    loading.set(false);
                });
            }
        });
        let shown = items.read().clone();
        let header = rect()
            .width(Size::fill())
            .padding(Gaps::new(crate::theme::top(), 0., 14., 0.))
            .spacing(14.)
            .child(Focusable::new(label().text("‹ Back").font_size(16.).color((225, 225, 225)), |()| freya::router::RouterContext::get().go_back()))
            .child(label().text("More like this").font_size(32.).font_weight(FontWeight::BOLD))
            .maybe(!*loading.read() && shown.is_empty(), |el| {
                el.child(label().text(if *failed.read() { "Couldn't reach TMDB. Check your connection." } else { "TMDB has nothing like this one yet." }).color(theme().muted))
            })
            .into_element();
        rect()
            .expanded()
            .padding(Gaps::new(0., crate::theme::side(), 0., crate::theme::side()))
            .child(poster_grid(page, header, Rc::new(shown), Rc::default(), *loading.read(), None))
    }
}
