//! Flow: glass-badge.tsx. A small tinted glass drop with text flowing through it ("New ▪ New ▪ …").
//! The text is drawn beneath the glass, so the rim bends the letters as they pass; what sits behind
//! the badge shows through its colour.
//!
//! The web paints the lens's picture itself (`refraction.paint`: the page behind at a quarter of
//! its resolution, the badge's colour at `tint`, then the text). Here the glass bends the real
//! backdrop, so the same picture is laid under it as elements, cut to the badge's pill.
//!
//! Not literal: the page behind the colour is sharp (the web's quarter-resolution blur of it shows
//! at 18 %); hover is told by the parent (`hovered`), as the web listens on the positioned parent.

use std::sync::atomic::{AtomicU64, Ordering};

use freya::prelude::*;

use super::shared::key_of;
use crate::engine::{Lens, Reflection, Refraction, use_sim};

const OPTION_UNITS: f32 = 80.;
const OPTICS: f32 = (OPTION_UNITS * 1.35) / 120.;
const HOVER_SPEED: f32 = 3.5;
const HOVER_ACCEL: f32 = 1.6;
/// `h-[22px]`.
const H: f32 = 22.;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The flow: how far through one loop (0–1), how fast against its speed at rest, and what was measured.
#[derive(Clone, Copy, PartialEq)]
struct Flow {
    offset: f32,
    rate: f32,
    hovered: bool,
    speed: f32,
    /// One repeat's width: the text and its 12 px.
    tw: f32,
    /// The badge's top left on screen.
    at: (f32, f32),
    /// The badge is on screen (the web's `view.visible`): off it, the flow stands still and asks for no frames.
    visible: bool,
}

/// A badge: its text flows through a pill of colour, under glass whose rim bends each letter.
#[derive(Clone, PartialEq)]
pub struct GlassBadge {
    text: String,
    color: Color,
    ink: Color,
    dot: Option<Color>,
    speed: f32,
    tint: f32,
    width: f32,
    hovered: bool,
    key: DiffKey,
}

impl GlassBadge {
    /// `bg-[#3291FF]`, white text, `w-16`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            color: Color::from_rgb(0x32, 0x91, 0xFF),
            ink: Color::WHITE,
            dot: None,
            speed: 0.4,
            tint: 0.82,
            width: 64.,
            hovered: false,
            key: DiffKey::None,
        }
    }

    /// The badge's own colour (its CSS background).
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }

    /// The text's colour.
    pub fn ink(mut self, ink: impl Into<Color>) -> Self {
        self.ink = ink.into();
        self
    }

    /// Separator colour. Default: the text colour.
    pub fn dot_color(mut self, dot: impl Into<Color>) -> Self {
        self.dot = Some(dot.into());
        self
    }

    /// Loops per second at rest.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Opacity of the tint over the backdrop (0–1).
    pub fn tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The pointer is over what the badge sits on: the flow speeds up.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }
}

impl KeyExt for GlassBadge {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

fn abs(l: f32, t: f32) -> Position {
    Position::new_absolute().left(l).top(t)
}

impl Component for GlassBadge {
    fn render(&self) -> impl IntoElement {
        let (speed, hovered, w) = (self.speed, self.hovered, self.width);
        let id = use_hook(|| 0xbad6_e000_0000 ^ NEXT.fetch_add(1, Ordering::Relaxed));
        let sim = use_sim(
            || Flow { offset: 0., rate: 1., hovered, speed, tw: 0., at: (0., 0.), visible: false },
            |f: &mut Flow, dt| {
                f.rate += ((if f.hovered { HOVER_SPEED } else { 1. }) - f.rate) * (dt * HOVER_ACCEL).min(1.);
                // (Only its fraction is read: kept within one loop.)
                f.offset = (f.offset + dt * f.speed * f.rate).rem_euclid(1.);
                f.visible
            },
        );
        {
            let f = sim.state.peek();
            let stale = f.hovered != hovered || f.speed != speed;
            drop(f);
            if stale {
                let mut st = sim.state;
                let mut f = st.write();
                f.hovered = hovered;
                f.speed = speed;
            }
        }
        if sim.state.peek().visible {
            sim.wake();
        }

        let f = *sim.state.read();
        let dot = self.dot.unwrap_or(self.ink);
        // `for (x = −(offset % 1) × tw − tw; x < w + tw; x += tw)`: the dot at x − 2, the text at x + 6.
        let count = if f.tw > 0. { ((w + 2. * f.tw) / f.tw).ceil() as usize + 1 } else { 4 };
        let repeats: Vec<Element> = (0..count)
            .map(|i| {
                let sim = sim.clone();
                rect()
                    .horizontal()
                    .height(Size::px(H))
                    .cross_align(Alignment::center())
                    .maybe(i == 0, |r| {
                        r.on_sized(move |e: Event<SizedEventData>| {
                            let tw = e.area.width();
                            if (sim.state.peek().tw - tw).abs() > 0.01 {
                                let mut st = sim.state;
                                st.write().tw = tw;
                            }
                        })
                    })
                    .child(rect().width(Size::px(4.)).height(Size::px(4.)).background(dot))
                    .child(rect().width(Size::px(4.)))
                    .child(label().text(self.text.clone()).max_lines(1))
                    .child(rect().width(Size::px(4.)))
                    .into()
            })
            .collect();
        let tint = Color::from_argb((self.tint.clamp(0., 1.) * 255.).round() as u8, self.color.r(), self.color.g(), self.color.b());
        // The lens's picture, cut to the pill: the colour over the page, then the flow (`mid = h / 2 + 0.5`).
        let under = rect()
            .position(abs(0., 0.))
            .width(Size::px(w))
            .height(Size::px(H))
            .corner_radius(999.)
            .overflow(Overflow::Clip)
            .background(tint)
            .child(
                rect()
                    .position(abs(-f.offset * f.tw - f.tw - 2., 0.5))
                    .horizontal()
                    .color(self.ink)
                    .font_size(12.)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .children(repeats),
            );

        let (pad_x, pad_top, pad_bottom) = (6., 8., (H * 0.9 + 6.).round());
        let lens = Lens {
            left: -pad_x,
            top: -pad_top,
            width: w + 2. * pad_x,
            height: H + pad_top + pad_bottom,
            unit: H / OPTION_UNITS,
            cx: pad_x + w / 2.,
            cy: pad_top + H / 2.,
            hx: w / 2.,
            hy: H / 2.,
            radius: 999.,
            body_x: 0.,
            bevel: OPTION_UNITS * 0.42,
            shadow: 0.1,
            shadow_softness: 30. * OPTICS,
            shadow_offset: 12. * OPTICS,
            strength: 1.,
            edge_clear: 0.,
            refraction: Some(Refraction {
                refract: 22. * OPTICS,
                magnify: 0.1,
                dispersion: 0.12,
                blur_center: 0.,
                blur_edge: 2.2,
                frost: 0.,
                ..Refraction::default()
            }),
            cursor_light: true,
            pointer_light: Some(true),
            // What the rim of a clear badge mirrors: the page around it. A badge in its own colour
            // (`tint` above a clear button's 0.6) mirrors nothing.
            reflection: (self.tint <= 0.6).then_some(Reflection { height: H }),
            screen_x: f.at.0 + w / 2.,
            screen_y: f.at.1 + H / 2.,
            // The page's colour (`surfaceColorOf(host.parentElement)`), read from the backdrop.
            page: Some(id),
            ..Lens::default()
        };

        let (sim_s, sim_v, sim_h) = (sim.clone(), sim.clone(), sim.clone());
        rect()
            .width(Size::px(w))
            .height(Size::px(H))
            .a11y_alt(self.text.clone())
            .on_visible(move |_| {
                let mut st = sim_v.state;
                st.write().visible = true;
                sim_v.wake();
            })
            .on_hidden(move |_| {
                let mut st = sim_h.state;
                st.write().visible = false;
            })
            .on_sized(move |e: Event<SizedEventData>| {
                let at = (e.area.min_x(), e.area.min_y());
                if sim_s.state.peek().at != at {
                    let mut st = sim_s.state;
                    st.write().at = at;
                }
            })
            .child(under)
            // Above the flow (it is nested deeper), so the rim bends it.
            .child(lens.wrap(rect().position(abs(0., 0.)).layer(8)))
    }

    fn render_key(&self) -> DiffKey {
        key_of(&self.key, self)
    }
}
