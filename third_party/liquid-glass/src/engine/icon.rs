//! A stroked SVG path, drawn natively: the kit's inline `<svg>` icons (arrow, spinner, check),
//! with the two things CSS does to them: `rotate` (the spinner) and a stroke that draws itself
//! (`stroke-dashoffset`, the check).

use std::{
    any::Any,
    rc::Rc,
};

use freya::prelude::*;
use freya_core::{
    element::{
        ElementExt,
        RenderContext,
    },
    tree::DiffModifies,
};
use skia_safe::{
    self as sk,
    Paint,
    PaintCap,
    PaintJoin,
    PaintStyle,
    PathEffect,
    utils::parse_path::from_svg,
};

/// One or more SVG path `d` strings in a 24 × 24 box, stroked in `color`.
#[derive(Clone, PartialEq)]
pub struct StrokeIcon {
    paths: Vec<&'static str>,
    size: f32,
    stroke: f32,
    color: Color,
    /// Degrees, about the centre.
    rotate: f32,
    /// How much of the stroke is drawn, 0..1 (1 = all).
    drawn: f32,
    layout: LayoutData,
}

impl StrokeIcon {
    pub fn new(paths: &[&'static str], size: f32, stroke: f32) -> Self {
        Self {
            paths: paths.to_vec(),
            size,
            stroke,
            color: Color::WHITE,
            rotate: 0.,
            drawn: 1.,
            layout: freya::torin::node::Node {
                width: Size::px(size),
                height: Size::px(size),
                ..Default::default()
            }
            .into(),
        }
    }

    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }

    pub fn rotate(mut self, degrees: f32) -> Self {
        self.rotate = degrees;
        self
    }

    pub fn drawn(mut self, drawn: f32) -> Self {
        self.drawn = drawn.clamp(0., 1.);
        self
    }
}

impl From<StrokeIcon> for Element {
    fn from(value: StrokeIcon) -> Self {
        Element::Element { key: DiffKey::None, element: Rc::new(value), elements: vec![] }
    }
}

impl ElementExt for StrokeIcon {
    fn changed(&self, other: &Rc<dyn ElementExt>) -> bool {
        (other.as_ref() as &dyn Any).downcast_ref::<Self>().is_none_or(|o| o != self)
    }

    fn diff(&self, other: &Rc<dyn ElementExt>) -> DiffModifies {
        match (other.as_ref() as &dyn Any).downcast_ref::<Self>() {
            Some(o) if o.layout == self.layout => DiffModifies::STYLE,
            _ => DiffModifies::all(),
        }
    }

    fn layout(&'_ self) -> std::borrow::Cow<'_, LayoutData> {
        std::borrow::Cow::Borrowed(&self.layout)
    }

    fn is_transparent(&self) -> bool {
        true
    }

    fn render(&self, ctx: RenderContext) {
        let s = ctx.scale_factor as f32;
        let area = ctx.layout_node.area;
        let canvas = ctx.canvas;
        let k = self.size * s / 24.;
        let saved = canvas.save();
        canvas.translate((area.min_x() + area.width() / 2., area.min_y() + area.height() / 2.));
        canvas.rotate(self.rotate, None);
        canvas.scale((k, k));
        canvas.translate((-12., -12.));
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_width(self.stroke);
        paint.set_stroke_cap(PaintCap::Round);
        paint.set_stroke_join(PaintJoin::Round);
        paint.set_color(sk::Color::from_argb(self.color.a(), self.color.r(), self.color.g(), self.color.b()));
        if self.drawn < 1. {
            if self.drawn <= 0. {
                canvas.restore_to_count(saved);
                return;
            }
            paint.set_path_effect(PathEffect::trim(0., self.drawn, None));
        }
        for d in &self.paths {
            if let Some(path) = from_svg(d) {
                canvas.draw_path(&path, &paint);
            }
        }
        canvas.restore_to_count(saved);
    }
}

/// The kit's icons (glass-action-button.tsx), path for path.
pub mod icons {
    pub const ARROW: &[&str] = &["M4 12h14", "m11 5 7 7-7 7"];
    pub const SPINNER: &[&str] = &["M21 12a9 9 0 1 1-6.22-8.56"];
    pub const CHECK: &[&str] = &["M4.5 12.75l6 6 9-13.5"];
}
