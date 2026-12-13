//! controls/glass/draw.ts: what is painted beneath the glass (the web's Canvas2D `bg` layer), in
//! Skia. Coordinates are CSS px; the canvas is already scaled to device px.
//!
//! A layer is described as data (`Backdrop`) so the renderer can tell when it must paint it again.

use freya::prelude::Color;
use skia_safe::{
    self as sk,
    Paint,
    PaintCap,
    PaintJoin,
    PaintStyle,
    PathEffect,
};

use super::physics::GlassOptics;

/// The `bg` layer of one control.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backdrop {
    /// RangeSlider and Switch: `drawTrack`.
    Track(Track),
    /// Checkbox: the recessed box, its fill and its check (`useGlassCap`'s draw).
    Cap(Cap),
}

/// `drawTrack`'s options.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Track {
    pub x: f32,
    pub y: f32,
    pub length: f32,
    pub height: f32,
    pub fill_end: f32,
    pub track: Color,
    pub accent: Color,
    pub fill_opacity: f32,
}

/// The checkbox's box: top left, size, corner radius, the well's colour, the fill (0..1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cap {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub radius: f32,
    pub well: Color,
    pub fill: f32,
    pub accent: Color,
}

pub fn draw_backdrop(canvas: &sk::Canvas, b: &Backdrop) {
    match b {
        Backdrop::Track(t) => draw_track(canvas, t),
        Backdrop::Cap(c) => draw_cap(canvas, c),
    }
}

fn paint_of(color: Color, alpha: f32) -> Paint {
    let mut p = Paint::default();
    p.set_anti_alias(true);
    p.set_color(sk::Color::from_rgb(color.r(), color.g(), color.b()));
    // Canvas2D's globalAlpha multiplies the colour's own alpha.
    p.set_alpha_f(color.a() as f32 / 255. * alpha);
    p
}

/// `roundRect` then `fill`.
pub fn round_rect(canvas: &sk::Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, paint: &Paint) {
    let rr = r.min(w / 2.).min(h / 2.).max(0.);
    let rect = sk::Rect::from_xywh(x, y, w.max(0.), h.max(0.));
    canvas.draw_rrect(sk::RRect::new_rect_xy(rect, rr, rr), paint);
}

/// Slider-style track: flat inactive pill plus a flat accent fill ending at `fill_end`.
pub fn draw_track(canvas: &sk::Canvas, o: &Track) {
    let Track { x, y, length, height, fill_end, .. } = *o;
    round_rect(canvas, x, y - height / 2., length, height, height / 2., &paint_of(o.track, 1.));

    let end = (x + height).max(fill_end);
    if fill_end <= x || o.fill_opacity <= 0. {
        return;
    }
    round_rect(canvas, x, y - height / 2., end - x, height, height / 2., &paint_of(o.accent, o.fill_opacity));
}

/// Recessed box, accent fill, then the mark: all beneath the glass.
pub fn draw_cap(canvas: &sk::Canvas, c: &Cap) {
    round_rect(canvas, c.x, c.y, c.size, c.size, c.radius, &paint_of(c.well, 1.));
    let p = c.fill.clamp(0., 1.);
    if p > 0. {
        round_rect(canvas, c.x, c.y, c.size, c.size, c.radius, &paint_of(c.accent, p));
        draw_check(canvas, p, c.x + c.size / 2., c.y + c.size / 2., c.size, p);
    }
}

/// Checkbox's `drawMark`: the check stroke draws itself in as the fill arrives (`alpha`: the
/// layer's globalAlpha).
fn draw_check(canvas: &sk::Canvas, progress: f32, cx: f32, cy: f32, b: f32, alpha: f32) {
    if progress <= 0.02 {
        return;
    }
    let pts = [(-0.27, 0.02), (-0.08, 0.2), (0.29, -0.2)].map(|(px, py): (f32, f32)| (cx + px * b, cy + py * b));
    let l1 = (pts[1].0 - pts[0].0).hypot(pts[1].1 - pts[0].1);
    let l2 = (pts[2].0 - pts[1].0).hypot(pts[2].1 - pts[1].1);
    let mut paint = paint_of(Color::WHITE, alpha);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(b * 0.13);
    paint.set_stroke_cap(PaintCap::Round);
    paint.set_stroke_join(PaintJoin::Round);
    paint.set_path_effect(PathEffect::dash(&[l1 + l2, l1 + l2], (l1 + l2) * (1. - progress)));
    let mut path = sk::PathBuilder::new();
    path.move_to(pts[0]);
    path.line_to(pts[1]);
    path.line_to(pts[2]);
    canvas.draw_path(&path.detach(), &paint);
}

/// Scales the slider's spatial optics (designed for a 120-unit lens) to another lens height.
pub fn scale_optics(o: &GlassOptics, k: f32) -> GlassOptics {
    GlassOptics {
        refraction: o.refraction * k,
        rest_refraction: o.rest_refraction * k,
        bevel_width: o.bevel_width * k,
        shadow_softness: o.shadow_softness * k,
        shadow_offset: o.shadow_offset * k,
        ..*o
    }
}
