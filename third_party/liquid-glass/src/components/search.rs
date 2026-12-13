//! Seek: glass-search.tsx. A search field that looks in several layers at once (apps, files,
//! people: whatever you name) and opens into its results, one body of liquid glass throughout.
//!
//!   empty, waited on   [ Search          ] (A) (F) (P)   the layers bud off its end as droplets
//!   typing             [ no|tes — Apps              ]    they melt back in; the best match completes the text
//!   results            [ notes                      ]    the field grows down into the list, and the
//!                      | Apps  Files  People        |    layers that answered line up as chips
//!                      | Notes                      |
//!
//! Typing looks in every layer and ranks what it finds; a layer with `search` answers when its
//! future settles, and its results join the list then. Press a droplet or a chip and the field looks
//! in that layer alone (Backspace in the empty field lets it go). Tab or → takes the completion,
//! Enter runs the highlighted result, Escape empties the field.
//!
//! The glass is GlassLayer's ([`use_glass_layer`]) with a row of droplets (BUD); the field's height
//! rides the web's spring (SEARCH.opening / SEARCH.closing).
//!
//! Not literal: UI SDK's Command (the listbox, announcements, ARIA) is Freya's Input and plain
//! rows; → takes the completion wherever the caret is; a placeholder too long for the field is cut,
//! not flowing; a droplet's icon comes in without its blur (Freya has no blur on content); results
//! past 320 px of list are cut, not scrolled; no `arrive`, no `quick` tempo; letters compare
//! without case and the common Latin accents only (no Unicode normalisation).

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    rc::Rc,
    time::Duration,
};

use freya::prelude::*;
use freya_core::io::timer::timer;

use super::shared::key_of;
use crate::engine::{BudAt, GlassDroplet, GlassLayer, GlassOptics, Spring, StrokeIcon, cubic_bezier, lerp, step, use_glass_layer, use_sim};

/// The field is 48 px tall and so are its droplets. The engine draws four droplets at most.
const HEIGHT: f32 = 48.;
const DROPLETS: usize = 4;

/// glass-search.tsx `SEARCH`: the field's own timing and measures. These values are the look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchTune {
    /// The gap between droplets, and between the field and the first one (px).
    pub gap: f32,
    /// The field keeps at least this much of itself (px) when its droplets are out.
    pub body_min: f32,
    /// The field growing into its results, and shutting over them: mass, stiffness, damping.
    pub opening: (f32, f32, f32),
    pub closing: (f32, f32, f32),
    /// Typed in while its droplets are out, the field takes them back in first: it opens this much later (ms).
    pub melt_ms: f32,
    /// The text's own room follows the field's end: over this long as the droplets come out (ms), and as they go back in.
    pub row_ms: f32,
    pub row_back_ms: f32,
    /// A droplet's icon begins to show once the droplet is `icon_from` of the way out and is all
    /// there at `icon_to`; it grows from `icon_scale` × its size.
    pub icon_from: f32,
    pub icon_to: f32,
    pub icon_scale: f32,
}

pub const SEARCH: SearchTune = SearchTune {
    gap: 8.,
    body_min: 120.,
    opening: (7., 586., 132.),
    closing: (4., 307., 132.),
    melt_ms: 91.,
    row_ms: 500.,
    row_back_ms: 248.,
    icon_from: 0.7,
    icon_to: 0.99,
    icon_scale: 0.4,
};

/// The field's own glass (OPTICS): Button's glass with a frosted face that takes a quarter of the
/// kit's light, a hairline of dark on its very edge, vivid colour through it, and Card's shadow.
fn optics() -> GlassOptics {
    GlassOptics {
        outline_color: Some([0., 0., 0.]),
        outline_alpha: Some(0.13),
        outline_width: Some(0.85),
        inner: Some(0.25),
        reflection: Some(0.25),
        caustic: Some(0.25),
        rim: Some(0.75),
        mirror: Some(0.25),
        saturation: Some(2.),
        shadow: Some(1.74),
        shadow_softness: Some(4.17),
        shadow_offset: Some(1.82),
        shadow_flush: Some(true),
        ..GlassOptics::default()
    }
}

/// `Lens`: the field's own mark.
const LENS: &[&str] = &["M4 11a7 7 0 1 0 14 0a7 7 0 1 0 -14 0Z", "m20 20-3.5-3.5"];

/// One result.
#[derive(Clone, PartialEq)]
pub struct GlassSearchItem {
    /// Identifies the result inside its layer.
    pub value: String,
    /// The text shown, and what typing is matched against.
    pub label: String,
    /// A second, quieter line under the label.
    pub description: Option<String>,
    /// Default: its layer's icon.
    pub icon: Option<Element>,
    /// More words typing matches.
    pub keywords: Vec<String>,
    pub disabled: bool,
}

impl GlassSearchItem {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self { value: value.into(), label: label.into(), description: None, icon: None, keywords: vec![], disabled: false }
    }
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    pub fn icon(mut self, icon: impl Into<Element>) -> Self {
        self.icon = Some(icon.into());
        self
    }
    pub fn keywords(mut self, keywords: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

type Answer = Pin<Box<dyn Future<Output = Vec<GlassSearchItem>>>>;

/// One layer the field looks in.
#[derive(Clone)]
pub struct GlassSearchLayer {
    pub value: String,
    /// Names the layer: its droplet's and its chip's accessible name, and the chip's text.
    pub label: String,
    pub icon: Element,
    /// Results known up front. Typing ranks them.
    pub items: Vec<GlassSearchItem>,
    /// Results that take a while: called with what was typed. What it resolves with joins the list
    /// when it arrives (it is not filtered again, only ranked); an answer to an older text is dropped.
    search: Option<Rc<dyn Fn(String) -> Answer>>,
}

impl PartialEq for GlassSearchLayer {
    fn eq(&self, o: &Self) -> bool {
        let search = match (&self.search, &o.search) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        search && self.value == o.value && self.label == o.label && self.icon == o.icon && self.items == o.items
    }
}

impl GlassSearchLayer {
    pub fn new(value: impl Into<String>, label: impl Into<String>, icon: impl Into<Element>) -> Self {
        Self { value: value.into(), label: label.into(), icon: icon.into(), items: vec![], search: None }
    }
    pub fn items(mut self, items: impl IntoIterator<Item = GlassSearchItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }
    /// Keep the closure in a hook (`use_hook`) if the layers are built on every render: a new one
    /// each time is a new layer each time.
    pub fn search<F: Future<Output = Vec<GlassSearchItem>> + 'static>(mut self, search: impl Fn(String) -> F + 'static) -> Self {
        self.search = Some(Rc::new(move |q| Box::pin(search(q))));
        self
    }
}

/// Letters compare without case or accents (ç = c, İ = i), so "sik" finds "Şikâyet".
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| {
            Some(match c {
                '\u{300}'..='\u{36f}' => return None,
                'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
                'ç' => 'c',
                'è' | 'é' | 'ê' | 'ë' => 'e',
                'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
                'ñ' => 'n',
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
                'ù' | 'ú' | 'û' | 'ü' => 'u',
                'ş' => 's',
                'ğ' => 'g',
                c => c,
            })
        })
        .collect()
}

/// How well a result answers what was typed: 0 = not at all. The start of the label counts most,
/// then the start of a word, then anywhere, then a keyword.
fn rank(item: &GlassSearchItem, typed: &str) -> u8 {
    if typed.is_empty() {
        return 1;
    }
    let text = fold(&item.label);
    if text.starts_with(typed) {
        5
    } else if text.split(|c: char| c.is_whitespace() || "-_./".contains(c)).any(|w| w.starts_with(typed)) {
        4
    } else if text.contains(typed) {
        3
    } else if item.keywords.iter().any(|w| fold(w).contains(typed)) {
        2
    } else {
        0
    }
}

#[derive(Clone, PartialEq)]
struct Row {
    key: String,
    item: GlassSearchItem,
    layer: usize,
    score: u8,
}

/// What was found: the best first (equals keep the layers' order), `limit` at most; and every
/// layer that answered, also one whose results the limit left out.
fn find(layers: &[GlassSearchLayer], chosen: Option<usize>, remote: &HashMap<usize, Vec<GlassSearchItem>>, query: &str, limit: usize) -> (Vec<Row>, Vec<usize>) {
    let typed = fold(query.trim());
    let mut seen = HashSet::new();
    let mut found: Vec<Row> = vec![];
    for (i, l) in layers.iter().enumerate() {
        if chosen.is_some_and(|c| c != i) {
            continue;
        }
        let own = l.items.iter().map(|item| (item, rank(item, &typed)));
        // A layer that searched for itself has matched already: its results are only ranked.
        let sent = remote.get(&i).into_iter().flatten().map(|item| (item, rank(item, &typed).max(1)));
        for (item, score) in own.chain(sent) {
            let key = format!("{}:{}", l.value, item.value);
            if score == 0 || !seen.insert(key.clone()) {
                continue;
            }
            found.push(Row { key, item: item.clone(), layer: i, score });
        }
    }
    let mut answered: Vec<usize> = found.iter().map(|r| r.layer).collect();
    answered.sort_unstable();
    answered.dedup();
    found.sort_by(|a, b| b.score.cmp(&a.score));
    found.truncate(limit.max(1));
    (found, answered)
}

/// The best match completes what is typed, when it begins with it.
fn completion(top: Option<&Row>, query: &str) -> String {
    let Some(top) = top else { return String::new() };
    let n = query.chars().count();
    let label: Vec<char> = top.item.label.chars().collect();
    if n == 0 || n >= 32 || label.len() <= n || fold(&label[..n].iter().collect::<String>()) != fold(query) {
        return String::new();
    }
    label[n..].iter().collect()
}

/// The field's height on its spring; `leaving`: shut, the results stay until the glass has closed over them.
#[derive(Clone, Copy, PartialEq)]
struct Tall {
    x: f32,
    v: f32,
    goal: f32,
    open: bool,
    leaving: bool,
}

/// A CSS transition of the row's padding at its end.
#[derive(Clone, Copy, PartialEq)]
struct Pad {
    from: f32,
    to: f32,
    t: f32,
    seconds: f32,
}

impl Pad {
    fn now(&self) -> f32 {
        lerp(self.from, self.to, cubic_bezier(0.2, 0.8, 0.2, 1., self.t.clamp(0., 1.)))
    }
}

/// What the last render saw, for what the web does in effects.
#[derive(Default)]
struct Memo {
    asked: Option<(String, Option<usize>)>,
    query: String,
    waitable: bool,
    apart: bool,
    shown: (Vec<Row>, Vec<usize>, bool),
}

#[derive(Clone, PartialEq)]
pub struct GlassSearch {
    layers: Vec<GlassSearchLayer>,
    label: String,
    placeholder: String,
    on_action: Option<EventHandler<(GlassSearchItem, String)>>,
    on_query_change: Option<EventHandler<String>>,
    default_layer: Option<String>,
    layers_after: f32,
    empty: String,
    limit: usize,
    tint: f32,
    blur: f32,
    optics: Option<GlassOptics>,
    width: Size,
    color: Color,
    key: DiffKey,
}

impl GlassSearch {
    /// `label`: the field's accessible name. `w-80`, clear glass (tint 0.74, blur 3.5), white text.
    pub fn new(label: impl Into<String>, layers: impl IntoIterator<Item = GlassSearchLayer>) -> Self {
        Self {
            layers: layers.into_iter().collect(),
            label: label.into(),
            placeholder: String::new(),
            on_action: None,
            on_query_change: None,
            default_layer: None,
            layers_after: 2000.,
            empty: "No results".into(),
            limit: 50,
            tint: 0.74,
            blur: 3.5,
            optics: None,
            width: Size::px(320.),
            color: Color::WHITE,
            key: DiffKey::None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Runs when a result is chosen (Enter on the highlighted one, or a press), with the result and
    /// its layer's `value`. Then the field empties.
    pub fn on_action(mut self, f: impl Into<EventHandler<(GlassSearchItem, String)>>) -> Self {
        self.on_action = Some(f.into());
        self
    }

    pub fn on_query_change(mut self, f: impl Into<EventHandler<String>>) -> Self {
        self.on_query_change = Some(f.into());
        self
    }

    /// The layer the field looks in alone at first (its `value`). Default: every layer.
    pub fn default_layer(mut self, layer: impl Into<String>) -> Self {
        self.default_layer = Some(layer.into());
        self
    }

    /// How long the empty field waits, under focus or the pointer, before its layers bud off, in ms. Default 2000.
    pub fn layers_after(mut self, ms: f32) -> Self {
        self.layers_after = ms;
        self
    }

    /// Shown when nothing matches.
    pub fn empty(mut self, empty: impl Into<String>) -> Self {
        self.empty = empty.into();
        self
    }

    /// The most results listed at once. Default 50.
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    /// Clear glass: how much tint covers the backdrop (0–1, default 0.74).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }

    /// Clear glass: how much the backdrop is frosted, in px like CSS `blur()` (default 3.5).
    pub fn blur(mut self, blur: f32) -> Self {
        self.blur = blur;
        self
    }

    /// Fine-tuning of the glass, in place of the field's own.
    pub fn optics(mut self, optics: GlassOptics) -> Self {
        self.optics = Some(optics);
        self
    }

    /// Sizes the field: its width is yours.
    pub fn width(mut self, width: impl Into<Size>) -> Self {
        self.width = width.into();
        self
    }

    /// The text's colour (the web follows the glass's own tone).
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }
}

impl KeyExt for GlassSearch {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

fn abs(l: f32, t: f32) -> Position {
    Position::new_absolute().left(l).top(t)
}

impl Component for GlassSearch {
    fn render(&self) -> impl IntoElement {
        let layers = &self.layers;
        let ink = self.color;
        let mut query = use_state(String::new);
        let mut layer = {
            let first = self.default_layer.as_ref().and_then(|v| layers.iter().position(|l| &l.value == v));
            use_state(move || first)
        };
        let mut remote = use_state(HashMap::<usize, Vec<GlassSearchItem>>::new);
        let mut waiting = use_state(|| 0usize);
        let mut hovered = use_state(|| false);
        let mut rested = use_state(|| false);
        let mut melting = use_state(|| false);
        let mut highlight = use_state(|| 0usize);
        let mut width = use_state(|| 0f32);
        let mut body_height = use_state(|| 0f32);
        let memo = use_hook(|| Rc::new(RefCell::new(Memo::default())));
        // Which question, and which wait, an answer or a timer belongs to: an older one is dropped.
        let (asked_no, wait_no) = use_hook(|| (Rc::new(Cell::new(0u64)), Rc::new(Cell::new(0u64))));
        let a11y = use_a11y();
        let focus = use_focus(a11y);
        let focused = focus() != Focus::Not;

        let q = query.read().clone();
        let chosen = (*layer.read()).filter(|&i| i < layers.len());
        // Looking: something is typed, or one layer is chosen (it lists what it has).
        let active = !q.is_empty() || chosen.is_some();

        if memo.borrow().query != q {
            memo.borrow_mut().query = q.clone();
            if *highlight.peek() != 0 {
                highlight.set(0);
            }
            if let Some(f) = &self.on_query_change {
                f.call(q.clone());
            }
        }

        // Layers that answer later. What one sent last stays listed until its next answer arrives.
        let ask = active.then(|| (q.clone(), chosen));
        if memo.borrow().asked != ask {
            memo.borrow_mut().asked = ask.clone();
            let no = asked_no.get() + 1;
            asked_no.set(no);
            let mut asked = 0;
            match ask {
                None => {
                    if !remote.peek().is_empty() {
                        remote.set(HashMap::new());
                    }
                }
                Some((text, only)) => {
                    for (i, l) in layers.iter().enumerate() {
                        let Some(search) = l.search.as_ref().filter(|_| only.is_none_or(|c| c == i)) else { continue };
                        asked += 1;
                        let (answer, asked_no) = (search(text.clone()), asked_no.clone());
                        spawn(async move {
                            let items = answer.await;
                            if asked_no.get() == no {
                                remote.write().insert(i, items);
                                let left = waiting.peek().saturating_sub(1);
                                waiting.set(left);
                            }
                        });
                    }
                }
            }
            if *waiting.peek() != asked {
                waiting.set(asked);
            }
        }

        let (rows, answered) = if active { find(layers, chosen, &remote.read(), &q, self.limit) } else { (vec![], vec![]) };
        // The layers that answered, as chips: a press narrows the search to one.
        let chips: Vec<usize> = if chosen.is_some() { vec![] } else { answered };
        let top = rows.first().cloned();
        let completion = completion(top.as_ref(), &q);
        let loading = *waiting.read() > 0;
        let open = active && (!rows.is_empty() || !loading);

        // As many droplets as leave the field room to type in; fewer than two are none.
        let w = *width.read();
        let fit = (((w - SEARCH.body_min) / (HEIGHT + SEARCH.gap)).floor().max(0.) as usize).min(DROPLETS);
        let count = if layers.len() > 1 && fit > 1 { fit.min(layers.len()) } else { 0 };
        // The layers bud off once the empty field has been waited on, under focus or the pointer.
        let waitable = (focused || *hovered.read()) && !active && count > 0;
        if memo.borrow().waitable != waitable {
            memo.borrow_mut().waitable = waitable;
            let no = wait_no.get() + 1;
            wait_no.set(no);
            if !waitable {
                if *rested.peek() {
                    rested.set(false);
                }
            } else {
                let (wait_no, after) = (wait_no.clone(), self.layers_after.max(0.));
                spawn(async move {
                    timer(Duration::from_secs_f32(after / 1000.)).await;
                    if wait_no.get() == no {
                        rested.set(true);
                    }
                });
            }
        }
        let apart = waitable && *rested.read();
        // The droplets on their way back in: the field waits for the body before it opens.
        if memo.borrow().apart != apart {
            memo.borrow_mut().apart = apart;
            if apart {
                if *melting.peek() {
                    melting.set(false);
                }
            } else {
                melting.set(true);
                spawn(async move {
                    timer(Duration::from_secs_f32(SEARCH.melt_ms / 1000.)).await;
                    melting.set(false);
                });
            }
        }
        let melting_now = *melting.read();

        // The field's height rides a spring: it grows into its results, and shuts over them.
        let tall = use_sim(
            || Tall { x: HEIGHT, v: 0., goal: HEIGHT, open: false, leaving: false },
            |t: &mut Tall, dt| {
                let (m, k, d) = if t.open { SEARCH.opening } else { SEARCH.closing };
                let (m, k) = (m.max(0.05), k.max(1.));
                let spring = Spring { omega: (k / m).sqrt(), zeta: d.max(0.05) / (2. * (k * m).sqrt()) };
                let landed = step(&mut t.x, &mut t.v, t.goal, spring, dt.min(1. / 30.));
                if landed {
                    t.x = t.goal;
                    t.v = 0.;
                    // Once shut, the results it kept are let go.
                    if !t.open {
                        t.leaving = false;
                    }
                }
                !landed
            },
        );
        let goal = HEIGHT + if open && !melting_now { *body_height.read() } else { 0. };
        {
            let t = *tall.state.peek();
            if t.goal != goal || t.open != open {
                let mut st = tall.state;
                let mut t = st.write();
                if t.open != open {
                    t.leaving = !open;
                }
                t.open = open;
                t.goal = goal;
                // Already open and at rest: the new height at once (a key is pressed many times).
                if open && t.v.abs() <= 0.5 && t.x > HEIGHT + 0.5 {
                    t.x = goal;
                    t.v = 0.;
                } else {
                    drop(t);
                    tall.wake();
                }
            }
        }
        let t = *tall.state.read();
        // A swing past the shut field is held just short of it: the field never thins to a line.
        let height = t.x.max(HEIGHT * 0.85);
        let leaving = t.leaving;
        if open {
            memo.borrow_mut().shown = (rows.clone(), chips.clone(), chosen.is_none());
        }
        let (shown_rows, shown_chips, shown_root) = if open { (rows.clone(), chips.clone(), chosen.is_none()) } else { memo.borrow().shown.clone() };

        // The text's own room follows the field's end.
        let room = count as f32 * (HEIGHT + SEARCH.gap);
        let pad_to = if apart { room + 8. } else { 14. };
        let pad = use_sim(
            || Pad { from: 14., to: 14., t: 1., seconds: 1. },
            |p: &mut Pad, dt| {
                p.t = (p.t + dt / p.seconds.max(0.001)).min(1.);
                p.t < 1.
            },
        );
        if pad.state.peek().to != pad_to {
            let mut st = pad.state;
            let mut p = st.write();
            p.from = p.now();
            p.to = pad_to;
            p.t = 0.;
            p.seconds = if apart { SEARCH.row_ms } else { SEARCH.row_back_ms } / 1000.;
            drop(p);
            pad.wake();
        }
        let pad_right = pad.state.read().now();

        // The layers, as droplets at the field's end: where each rests, from the host's centre.
        let place = |i: usize| (count - 1 - i) as f32 * (HEIGHT + SEARCH.gap);
        let buds: Vec<BudAt> = (0..count).map(|i| BudAt { x: w / 2. - place(i) - HEIGHT / 2., y: 0., r: HEIGHT / 2. }).collect();
        let glass = use_glass_layer(
            GlassLayer::new()
                .tint(self.tint)
                .blur(self.blur)
                .swell(false)
                .pull(false)
                .droplet(match (count, apart) {
                    (0, _) => GlassDroplet::None,
                    (_, true) => GlassDroplet::Apart,
                    (_, false) => GlassDroplet::Merged,
                })
                .buds(buds)
                .rest_height(HEIGHT)
                .optics(self.optics.unwrap_or_else(optics)),
        );

        // Choosing a result: its action runs, and the field empties.
        let run = {
            let on_action = self.on_action.clone();
            let values: Vec<String> = layers.iter().map(|l| l.value.clone()).collect();
            move |row: &Row| {
                if row.item.disabled {
                    return;
                }
                if let Some(f) = &on_action {
                    f.call((row.item.clone(), values[row.layer].clone()));
                }
                query.set(String::new());
            }
        };

        let quiet = |a: u8| ink.with_a(a);
        let transparent = Color::TRANSPARENT;
        let field = {
            let (rows_k, mut run_k, mut run_s, rows_s) = (rows.clone(), run.clone(), run.clone(), rows.clone());
            let (top_k, has_completion) = (top.clone(), !completion.is_empty());
            let empty_query = q.is_empty();
            Input::new(query)
                .placeholder(self.placeholder.clone())
                .a11y_id(a11y)
                .width(Size::fill())
                .height(Size::fill())
                .flat()
                .theme_layout(InputLayoutThemePartial::new().padding(Gaps::new_all(0.)).corner_radius(0.))
                .theme_colors(
                    InputColorsThemePartial::new()
                        .background(transparent)
                        .focus_background(transparent)
                        .border_fill(transparent)
                        .focus_border_fill(transparent)
                        .color(ink)
                        // `text-current/50`
                        .placeholder_color(quiet(128)),
                )
                .on_pre_key_down(Callback::new(move |e: Event<KeyboardEventData>| {
                    let held = |e: &Event<KeyboardEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        false
                    };
                    match &e.key {
                        // Tab or → takes the completion.
                        Key::Named(NamedKey::Tab | NamedKey::ArrowRight) if has_completion => {
                            if let Some(top) = &top_k {
                                query.set(top.item.label.clone());
                            }
                            held(&e)
                        }
                        Key::Named(NamedKey::Tab) => false,
                        // Backspace in the empty field lets the layer go.
                        Key::Named(NamedKey::Backspace) if empty_query && chosen.is_some() => {
                            layer.set(None);
                            held(&e)
                        }
                        // Escape empties the field, then lets the layer go.
                        Key::Named(NamedKey::Escape) if !empty_query || chosen.is_some() => {
                            if empty_query {
                                layer.set(None);
                            } else {
                                query.set(String::new());
                            }
                            held(&e)
                        }
                        Key::Named(NamedKey::ArrowDown) if !rows_k.is_empty() => {
                            let next = (*highlight.peek() + 1).min(rows_k.len() - 1);
                            highlight.set(next);
                            held(&e)
                        }
                        Key::Named(NamedKey::ArrowUp) if !rows_k.is_empty() => {
                            let next = highlight.peek().saturating_sub(1);
                            highlight.set(next);
                            held(&e)
                        }
                        Key::Named(NamedKey::Enter) => {
                            if let Some(row) = rows_k.get(*highlight.peek()) {
                                run_k(row);
                            }
                            held(&e)
                        }
                        Key::Named(NamedKey::Escape | NamedKey::Shift) => true,
                        _ => {
                            e.stop_propagation();
                            e.prevent_default();
                            true
                        }
                    }
                }))
                .on_submit(move |_: String| {
                    if let Some(row) = rows_s.get(*highlight.peek()) {
                        run_s(row);
                    }
                })
        };

        // A chip: the chosen layer in the field, or a layer that answered, under it.
        let chip = |i: usize, pick: Option<usize>| -> Rect {
            let l = &layers[i];
            // `inline-flex h-7 items-center gap-1.5 rounded-full bg-current/10 pr-2.5 pl-2 text-[13px] font-medium`
            rect()
                .height(Size::px(28.))
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(6.)
                .padding((0., 10., 0., 8.))
                .corner_radius(999.)
                .background(quiet(26))
                .font_size(13.)
                .font_weight(FontWeight::MEDIUM)
                .cursor(CursorIcon::Pointer)
                .a11y_role(AccessibilityRole::Button)
                .a11y_alt(l.label.clone())
                .on_press(move |e: Event<PressEventData>| {
                    e.stop_propagation();
                    layer.set(pick);
                    a11y.request_focus();
                })
                .child(l.icon.clone())
                .child(label().text(l.label.clone()).max_lines(1))
        };

        // `flex h-12 items-center gap-2.5 pl-4`, its end's padding following the droplets.
        let head = rect()
            .width(Size::fill())
            .height(Size::px(HEIGHT))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(10.)
            .padding((0., pad_right, 0., 16.))
            .child(rect().opacity(0.6).child(Element::from(StrokeIcon::new(LENS, 18., 2.).color(ink))))
            .maybe_child(chosen.map(|i| chip(i, None)))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .height(Size::fill())
                    .font_weight(FontWeight::MEDIUM)
                    .child(field)
                    // The completion, over the text: what is typed (unseen), the rest, and its layer.
                    .maybe_child(top.as_ref().filter(|_| !completion.is_empty()).map(|top| {
                        rect()
                            .position(abs(0., 0.))
                            .width(Size::fill())
                            .height(Size::fill())
                            .horizontal()
                            .cross_align(Alignment::center())
                            .overflow(Overflow::Clip)
                            .interactive(Interactive::No)
                            .layer(6)
                            .child(rect().opacity(0.).child(label().text(q.clone()).max_lines(1)))
                            .child(rect().corner_radius(5.).background(quiet(38)).child(label().text(completion.clone()).max_lines(1)))
                            .child(rect().opacity(0.5).font_weight(FontWeight::NORMAL).child(label().text(format!(" \u{2014} {}", layers[top.layer].label)).max_lines(1)))
                    })),
            )
            // The best match's icon, at the field's end once the field has it back.
            .maybe_child(top.as_ref().filter(|_| open && !melting_now).map(|top| {
                rect().width(Size::px(24.)).height(Size::px(24.)).center().child(top.item.icon.clone().unwrap_or_else(|| layers[top.layer].icon.clone()))
            }));

        // One result: its icon, its label and description, and its layer's name in the list of every layer.
        let line = |i: usize, row: &Row, live: bool| -> Element {
            let (row_p, mut run_p) = (row.clone(), run.clone());
            let lit = if live { i == *highlight.read() } else { i == 0 };
            // `flex min-h-11 items-center gap-3 rounded-2xl px-2.5 py-1.5 data-[highlighted]:bg-current/10`
            rect()
                .key(row.key.clone())
                .width(Size::fill())
                .min_height(Size::px(44.))
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::center())
                .spacing(12.)
                .padding((6., 10.))
                .corner_radius(16.)
                .background(if lit { quiet(26) } else { transparent })
                .opacity(if row.item.disabled { 0.4 } else { 1. })
                .cursor(if row.item.disabled { CursorIcon::NotAllowed } else { CursorIcon::Pointer })
                .maybe(live, |r| {
                    r.a11y_role(AccessibilityRole::ListBoxOption)
                        .a11y_alt(row.item.label.clone())
                        .on_pointer_enter(move |_| {
                            if *highlight.peek() != i {
                                highlight.set(i);
                            }
                        })
                        .on_press(move |e: Event<PressEventData>| {
                            e.stop_propagation();
                            run_p(&row_p);
                        })
                })
                .child(rect().width(Size::px(28.)).height(Size::px(28.)).center().child(row.item.icon.clone().unwrap_or_else(|| layers[row.layer].icon.clone())))
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .child(label().text(row.item.label.clone()).font_size(15.).font_weight(FontWeight::MEDIUM).max_lines(1))
                        .maybe_child(row.item.description.clone().map(|d| rect().opacity(0.6).child(label().text(d).font_size(12.).max_lines(1)))),
                )
                .maybe_child(shown_root.then(|| rect().opacity(0.5).padding((0., 4., 0., 0.)).child(label().text(layers[row.layer].label.clone()).font_size(12.).max_lines(1))))
                .into()
        };

        let mut body = rect().width(Size::fill()).on_sized(move |e: Event<SizedEventData>| {
            let h = e.area.height();
            if (*body_height.peek() - h).abs() > 0.01 {
                body_height.set(h);
            }
        });
        if open || leaving {
            // `mx-4 h-px bg-current/10`
            body = body.child(rect().width(Size::fill()).padding((0., 16.)).child(rect().width(Size::fill()).height(Size::px(1.)).background(quiet(26))));
            if shown_chips.len() > 1 {
                // `flex gap-1.5 px-3 pt-2.5`
                body = body.child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .spacing(6.)
                        .padding((10., 12., 0., 12.))
                        .overflow(Overflow::Clip)
                        .children(shown_chips.iter().map(|&i| chip(i, Some(i)).into()).collect::<Vec<Element>>()),
                );
            }
            if !shown_rows.is_empty() {
                // `max-h-[min(20rem,60vh)] p-1.5`; shut over, the same rows as a picture.
                body = body.child(
                    rect()
                        .width(Size::fill())
                        .max_height(Size::px(320.))
                        .padding(6.)
                        .overflow(Overflow::Clip)
                        .children(shown_rows.iter().enumerate().map(|(i, row)| line(i, row, open)).collect::<Vec<Element>>()),
                );
            } else if open && !loading {
                // `px-4 py-6 text-center text-sm opacity-60`
                body = body.child(rect().width(Size::fill()).padding((24., 16.)).center().opacity(0.6).font_size(14.).child(self.empty.clone()));
            }
        }

        // Each droplet's button rides with its droplet; its icon fades up and grows as the droplet lands.
        let droplets: Vec<Element> = (0..count)
            .map(|i| {
                let (dx, size, out) = glass.ride(i);
                let seen = ((out - SEARCH.icon_from) / (SEARCH.icon_to - SEARCH.icon_from).max(0.01)).clamp(0., 1.);
                rect()
                    .position(Position::new_absolute().left(w - place(i) - HEIGHT).top(0.))
                    .width(Size::px(HEIGHT))
                    .height(Size::px(HEIGHT))
                    .center()
                    .corner_radius(999.)
                    .offset_x(dx)
                    .scale(size)
                    .a11y_alt(layers[i].label.clone())
                    .maybe(apart, |r| {
                        r.cursor(CursorIcon::Pointer).a11y_role(AccessibilityRole::Button).a11y_focusable(true).on_press(move |e: Event<PressEventData>| {
                            e.stop_propagation();
                            layer.set(Some(i));
                            a11y.request_focus();
                        })
                    })
                    .maybe(!apart, |r| r.interactive(Interactive::No))
                    .child(rect().opacity(seen).scale(SEARCH.icon_scale + (1. - SEARCH.icon_scale) * seen).child(layers[i].icon.clone()))
                    .into()
            })
            .collect();

        // `absolute inset-x-0 top-0 h-12 cursor-text rounded-[24px] text-[16px]`, as tall as its spring has it.
        let host = rect()
            .position(abs(0., 0.))
            .width(if w > 0. { Size::px(w) } else { Size::fill() })
            .height(Size::px(height))
            .corner_radius(24.)
            .font_size(16.)
            .color(ink)
            .cursor(CursorIcon::Text)
            .a11y_alt(self.label.clone())
            .maybe(open || leaving, |r| r.layer(20))
            // A press on the field's own glass goes to the text.
            .on_press(move |_| a11y.request_focus())
            // What cuts the results: they never show past the glass.
            .child(rect().position(abs(0., 0.)).width(Size::fill()).height(Size::px(height)).corner_radius(24.).overflow(Overflow::Clip).child(head).child(body))
            .children(droplets);

        // `relative h-12 w-80 max-w-full`
        rect()
            .width(self.width.clone())
            .height(Size::px(HEIGHT))
            .on_sized(move |e: Event<SizedEventData>| {
                let now = e.area.width();
                if (*width.peek() - now).abs() > 0.01 {
                    width.set(now);
                }
            })
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            .child(glass.wrap(host))
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers() -> Vec<GlassSearchLayer> {
        let icon = || -> Element { rect().into() };
        vec![
            GlassSearchLayer::new("apps", "Apps", icon()).items([
                GlassSearchItem::new("notes", "Notes"),
                GlassSearchItem::new("qibla", "Qibla").keywords(["compass"]),
                GlassSearchItem::new("prayer-times", "Prayer times"),
            ]),
            GlassSearchLayer::new("actions", "Actions", icon()).items([GlassSearchItem::new("new-note", "New note"), GlassSearchItem::new("night", "Night mode")]),
        ]
    }

    #[test]
    fn the_start_of_the_label_counts_most() {
        let (rows, answered) = find(&layers(), None, &HashMap::new(), "n", 50);
        let labels: Vec<&str> = rows.iter().map(|r| r.item.label.as_str()).collect();
        assert_eq!(labels, ["Notes", "New note", "Night mode"]);
        assert_eq!(answered, [0, 1]);
        assert_eq!(completion(rows.first(), "n"), "otes");
    }

    #[test]
    fn a_word_then_anywhere_then_a_keyword() {
        let all = layers();
        assert_eq!(rank(&all[0].items[2], "tim"), 4);
        assert_eq!(rank(&all[0].items[2], "ray"), 3);
        assert_eq!(rank(&all[0].items[1], "comp"), 2);
        assert_eq!(rank(&all[0].items[1], "zzz"), 0);
    }

    #[test]
    fn one_layer_alone_lists_what_it_has_and_the_limit_holds() {
        let (rows, _) = find(&layers(), Some(1), &HashMap::new(), "", 50);
        assert_eq!(rows.len(), 2);
        let (rows, answered) = find(&layers(), None, &HashMap::new(), "n", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(answered, [0, 1], "every layer that answered is named");
    }

    #[test]
    fn letters_compare_without_case_or_accents() {
        assert_eq!(fold("\u{15e}ik\u{e2}yet"), "sikayet");
        assert_eq!(fold("\u{130}stanbul"), "istanbul");
    }
}
