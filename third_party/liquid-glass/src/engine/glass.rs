//! The glass itself: a rect that refracts whatever is drawn behind it.
//!
//! It draws engine.ts's FRAGMENT shader (`glass.sksl`, ported statement for statement) over the
//! page already painted under the element, live, every frame. `Glass::wrap(rect())` keeps
//! everything a rect does (layout, events, children) and draws the glass under its children;
//! `Lens::wrap(rect())` does the same with a full [`Lens`] (engine.ts `GlassLens`).
//!
//! How the page under the glass reaches the shader (engine.ts paints it into textures itself):
//! the region the glass reads (its canvas, and as far past it as its rim looks) is copied out of
//! the window's surface (one copy on the GPU), and the shader reads that copy, its levels (the mip
//! chain `textureLod` reads: Gaussian copies, each half the size of the one before) and its frost
//! (one Gaussian copy at the frost's own deviation). Only the levels the frame reads are made.
//! Tinted glass reads no page and copies nothing. Reading the surface, not the current layer,
//! glass under an opacity layer still sees the page.
//!
//! Freya paints by tree depth, not sibling order: glass only bends what is painted before it, so
//! if the backdrop is nested deeper than the glass, lift the glass with `.layer(n)`.

use std::{
    any::Any,
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::Instant,
};

use freya::prelude::*;
use freya_core::{
    element::{
        ClipContext,
        ElementExt,
        EventMeasurementContext,
    },
    elements::rect::RectElement,
    tree::DiffModifies,
};
use skia_safe::{
    self as sk,
    Canvas,
    Image,
    Matrix,
    Paint,
    RuntimeEffect,
    image_filters,
    runtime_effect::ChildPtr,
};

use super::{
    constants::{
        DESIGN_HEIGHT,
        GLOW,
    },
    lens::*,
    runtime::{
        cohere_drawn,
        pointer,
    },
};

const SKSL: &str = include_str!("glass.sksl");

/// A mip level made in one pass, as the reference's mip chain makes it: each level is the level
/// before it scaled down to half its size (rounded down), read bilinearly, and the chain's first
/// picture (S0) is the page's box read bilinearly at S0's size. A bilinear read is separable, so a
/// texel D levels down is a tree of 2^D readings a side of the page: their places and weights are
/// worked out level by level here, and summed. Drawn in the level's texels (local coords: texel
/// (i, j) is the square from (i, j)); past the level (its padding in the atlas) a texel is the
/// edge's, so a bilinear read there clamps. One effect per D (loops of constant length).
/// `origin`, `scale0`: S0's texel (0, 0) on the device and its size there; `sizes`: S0 … S8.
const CHAIN_SKSL: &str = r#"
uniform shader src;
uniform float2 origin;
uniform float2 scale0;
uniform float2 sizes[9];
half4 main(float2 p) {
  float2 cell = clamp(floor(p), float2(0.0), sizes[D] - 1.0);
  float xd[LEAVES];
  float xw[LEAVES];
  float yd[LEAVES];
  float yw[LEAVES];
  for (int l = 0; l < LEAVES; l++) {
    float2 at = cell + 0.5;
    float2 w = float2(1.0);
    for (int k = 0; k < D; k++) {
      // From level D - k to the level before it: this leaf takes the left or the right reading.
      float right = mod(floor(float(l) / exp2(float(D - 1 - k))), 2.0);
      float2 q = at * (sizes[D - k - 1] / sizes[D - k]) - 0.5;
      float2 f = floor(q);
      float2 t = q - f;
      float2 idx = right < 0.5 ? f : f + 1.0;
      w *= right < 0.5 ? 1.0 - t : t;
      at = clamp(idx, float2(0.0), sizes[D - k - 1] - 1.0) + 0.5;
    }
    xd[l] = origin.x + at.x * scale0.x;
    yd[l] = origin.y + at.y * scale0.y;
    xw[l] = w.x;
    yw[l] = w.y;
  }
  half4 sum = half4(0.0);
  for (int j = 0; j < LEAVES; j++) {
    for (int i = 0; i < LEAVES; i++) {
      sum += half(xw[i] * yw[j]) * src.eval(float2(xd[i], yd[j]));
    }
  }
  return sum;
}
"#;
/// The deepest a chain goes below its first picture.
const CHAIN_DEPTH: usize = 8;


thread_local! {
    static EFFECT: RuntimeEffect =
        RuntimeEffect::make_for_shader(SKSL, None).unwrap_or_else(|e| panic!("liquid glass shader: {e}"));
    /// A mip level, as the reference's chain has it (CHAIN_SKSL), one effect per depth.
    static CHAIN: Vec<RuntimeEffect> = (0..=CHAIN_DEPTH)
        .map(|d| {
            let source = CHAIN_SKSL.replace("LEAVES", &(1usize << d).to_string()).replace("[D]", &format!("[{d}]")).replace("D - ", &format!("{d} - ")).replace("k < D", &format!("k < {d}"));
            RuntimeEffect::make_for_shader(source, None).unwrap_or_else(|e| panic!("chain shader: {e}"))
        })
        .collect();
    /// The page's colour as last read for a glass (`Lens::page`), and when.
    static PAGES: RefCell<HashMap<u64, (Rgb, Instant)>> = RefCell::new(HashMap::new());
}

/// How a piece of glass looks. `Glass::default()` is clear glass; `Glass::frosted()` is a card.
/// Lengths are logical px. It is drawn as a [`Lens`] ([`Glass::to_lens`]); a component that needs
/// the kit's exact glass builds a `Lens` and wraps it with [`Lens::wrap`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glass {
    pub radius: f32,
    /// Width of the curved rim, px (`GlassLens.bevel` is this in design units).
    pub bevel: f32,
    /// How far the rim bends the page, px (`refraction.refract` in design units).
    pub refract: f32,
    pub dispersion: f32,
    pub magnify: f32,
    /// Frost: a Gaussian blur of the page, px like CSS `blur()` (`refraction.blur`).
    pub frost: f32,
    pub tint: Color,
    /// How much the tint covers what is seen through (`refraction.frost`).
    pub tint_amount: f32,
    pub saturation: f32,
    /// Rim light, reflection and shading: 0.55 is the kit's full glass light (`strength` 1).
    pub light: f32,
    /// The drop shadow, as GlassLens has it (0.12 × 0.55 on a button at rest), whatever `light` is.
    pub shadow: f32,
    /// Grows the glass past its box by (x, y) px on each side: a swell that moves nothing else.
    pub inflate: (f32, f32),
    /// Press flash, 0..1 (× GLOW.amount, at GLOW.reach × the height), and where it landed
    /// (relative to the box's top left).
    pub glow: f32,
    pub glow_at: (f32, f32),
    /// A droplet beside the body (engine.ts `uDrop`): its centre (x, y from the body's centre),
    /// radius and the softness of the bridge that melts it in, in px. Radius 0: none.
    pub drop: (f32, f32, f32, f32),
    /// A second box melted into the body (engine.ts `uBlob`): centre (from the body's centre) and
    /// half size, px. With `blob_shape` (corner radius, bridge softness; softness 0 = no blob),
    /// `blob_neck` (x, width; width 0 = none) and `blob_fade` (amount, how far in).
    pub blob: (f32, f32, f32, f32),
    pub blob_shape: (f32, f32),
    pub blob_neck: (f32, f32),
    pub blob_fade: (f32, f32),
    /// Moves the glass by (x, y) px, and scales it about its centre: the pull of a held press.
    pub shift: (f32, f32),
    pub stretch: (f32, f32),
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            radius: 999.,
            bevel: 14.,
            refract: 18.,
            dispersion: 0.04,
            magnify: 0.08,
            // A clear button has no frost (GlassLayer's `blur` 0): its softness is the bend's own levels.
            frost: 0.,
            tint: Color::WHITE,
            tint_amount: 0.06,
            saturation: 1.35,
            light: 0.55,
            // GlassLayer's button at rest: 0.12 × lerp(0.55, 1, 0).
            shadow: 0.066,
            inflate: (0., 0.),
            glow: 0.,
            glow_at: (0., 0.),
            drop: (0., 0., 0., 0.),
            blob: (0., 0., 0., 0.),
            blob_shape: (0., 0.),
            blob_neck: (0., 0.),
            blob_fade: (0., 0.),
            shift: (0., 0.),
            stretch: (1., 1.),
        }
    }
}

impl Glass {
    pub fn frosted() -> Self {
        Self {
            radius: 28.,
            bevel: 22.,
            refract: 26.,
            frost: 9.,
            tint_amount: 0.16,
            saturation: 1.15,
            light: 0.45,
            ..Self::default()
        }
    }

    /// Turns a `rect()` into glass: same layout, events and children, with the page under it bent.
    pub fn wrap(self, rect: Rect) -> Element {
        wrap(Look::Glass(self), rect)
    }

    /// This glass as a lens, for an element `w` × `h` (logical px) whose centre is at
    /// (`screen_x`, `screen_y`) on screen: a clear button's lens (GlassLayer's, at rest) with this
    /// glass's values in it. Lengths in px become design units (`h` / 120 px each).
    pub fn to_lens(&self, w: f32, h: f32, screen_x: f32, screen_y: f32) -> Lens {
        let g = self;
        let unit = h.max(1.) / DESIGN_HEIGHT;
        let hx = w / 2. * g.stretch.0 + g.inflate.0;
        let hy = h / 2. * g.stretch.1 + g.inflate.1;
        // The body's centre, from the element's top left.
        let (bx, by) = (w / 2. + g.shift.0, h / 2. + g.shift.1);
        // Everything the glass covers, from the body's centre: the body, its droplet, its blob.
        let (mut l, mut t, mut r, mut b) = (-hx, -hy, hx, hy);
        if g.drop.2 > 0. {
            l = l.min(g.drop.0 - g.drop.2);
            r = r.max(g.drop.0 + g.drop.2);
            t = t.min(g.drop.1 - g.drop.2);
            b = b.max(g.drop.1 + g.drop.2);
        }
        if g.blob_shape.1 > 0. {
            l = l.min(g.blob.0 - g.blob.2);
            r = r.max(g.blob.0 + g.blob.2);
            t = t.min(g.blob.1 - g.blob.3);
            b = b.max(g.blob.1 + g.blob.3);
        }
        // A bridge's softness can swell the union a little past both shapes.
        let soft = g.drop.3.max(g.blob_shape.1) * 0.25;
        // GlassLayer's room: 8 px beside, 10 above, and below room for the shadow.
        let below = if g.shadow > 0. { (h * 0.8 + 4.).round() } else { 10. };
        let (left, top) = ((bx + l - soft - 8.).floor(), (by + t - soft - 10.).floor());
        let (right, bottom) = ((bx + r + soft + 8.).ceil(), (by + b + soft + below).ceil());
        let strength = (g.light / 0.55).max(1e-4);
        let tint = [g.tint.r() as f32 / 255., g.tint.g() as f32 / 255., g.tint.b() as f32 / 255.];
        let drop = (g.drop.2 > 0.).then_some(Drop { x: g.drop.0, y: g.drop.1, r: g.drop.2, k: g.drop.3 });
        Lens {
            left,
            top,
            width: right - left,
            height: bottom - top,
            unit,
            cx: bx - left,
            cy: by - top,
            hx,
            hy,
            radius: g.radius,
            droplet: drop.filter(|d| d.y == 0.).map(|d| Droplet { x: d.x, r: d.r, k: d.k }),
            droplets: drop.filter(|d| d.y != 0.).into_iter().collect(),
            blob: (g.blob_shape.1 > 0.).then_some(Blob {
                x: g.blob.0,
                y: g.blob.1,
                hx: g.blob.2,
                hy: g.blob.3,
                r: g.blob_shape.0,
                k: g.blob_shape.1,
                neck: Some(Neck { x: g.blob_neck.0, w: g.blob_neck.1 }),
                fade: Some(Fade { amount: g.blob_fade.0, reach: g.blob_fade.1 }),
                material: None,
            }),
            bevel: g.bevel / unit,
            // The engine scales the shadow with the light too; divide it back out, so they tune apart.
            shadow: g.shadow / strength,
            shadow_softness: 34. * 0.6,
            shadow_offset: 22. * 0.5,
            strength,
            color: tint,
            surface: [1., 1., 1.],
            edge_clear: 0.2,
            cursor_light: true,
            pointer_light: Some(true),
            reflection: Some(Reflection { height: h }),
            refraction: Some(Refraction {
                refract: g.refract / unit,
                magnify: g.magnify,
                dispersion: g.dispersion,
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: g.tint_amount,
                blur: Some(g.frost),
                blur_mix: None,
                radial: None,
                bezel: None,
            }),
            tune: Some(Tune { saturation: Some(g.saturation), ..Tune::default() }),
            glow: (g.glow > 0.).then_some(LensGlow {
                x: g.glow_at.0 - bx,
                y: g.glow_at.1 - by,
                r: h * GLOW.reach,
                amount: g.glow * GLOW.amount,
                ..LensGlow::default()
            }),
            screen_x,
            screen_y,
            ..Lens::default()
        }
    }
}

impl Lens {
    /// Turns a `rect()` into this glass: same layout, events and children. The lens's canvas
    /// (`left`, `top`) is placed against the rect's top left, in logical px.
    pub fn wrap(self, rect: Rect) -> Element {
        wrap(Look::Lens(Rc::new(self)), rect)
    }
}

fn wrap(look: Look, rect: Rect) -> Element {
    let Element::Element { key, element, elements } = rect.into() else {
        unreachable!("rect() is an element")
    };
    let rect = Rect::try_downcast(element.as_ref()).expect("rect() is a RectElement");
    Element::Element {
        key,
        element: Rc::new(GlassRect { look, rect }),
        elements,
    }
}

#[derive(Clone, PartialEq)]
enum Look {
    Glass(Glass),
    Lens(Rc<Lens>),
}

/// A rect drawn as glass. Build it with [`Glass::wrap`] or [`Lens::wrap`].
#[derive(Clone, PartialEq)]
pub struct GlassRect {
    look: Look,
    rect: RectElement,
}

impl ElementExt for GlassRect {
    fn changed(&self, other: &Rc<dyn ElementExt>) -> bool {
        (other.as_ref() as &dyn Any)
            .downcast_ref::<Self>()
            .is_none_or(|o| o != self)
    }

    fn diff(&self, other: &Rc<dyn ElementExt>) -> DiffModifies {
        let Some(o) = (other.as_ref() as &dyn Any).downcast_ref::<Self>() else {
            return DiffModifies::all();
        };
        let old: Rc<dyn ElementExt> = Rc::new(o.rect.clone());
        let mut diff = self.rect.diff(&old);
        if o.look != self.look {
            diff.insert(DiffModifies::STYLE);
        }
        diff
    }

    fn layout(&'_ self) -> Cow<'_, LayoutData> {
        self.rect.layout()
    }

    fn effect(&'_ self) -> Option<Cow<'_, EffectData>> {
        self.rect.effect()
    }

    fn style(&'_ self) -> Cow<'_, StyleState> {
        self.rect.style()
    }

    fn text_style(&'_ self) -> Cow<'_, TextStyleData> {
        self.rect.text_style()
    }

    fn accessibility(&'_ self) -> Cow<'_, AccessibilityData> {
        self.rect.accessibility()
    }

    fn layer(&self) -> Layer {
        self.rect.layer()
    }

    fn events_handlers(&'_ self) -> Option<Cow<'_, EventHandlers>> {
        self.rect.events_handlers()
    }

    // Glass is something to press even with a transparent background.
    fn is_transparent(&self) -> bool {
        false
    }

    fn is_point_inside(&self, context: EventMeasurementContext) -> bool {
        self.rect.is_point_inside(context)
    }

    fn clip(&self, context: ClipContext) {
        self.rect.clip(context)
    }

    // An opacity layer around the element must hold all of the glass: its shadow and its
    // droplet reach past the element's box.
    fn render_rect(&self, area: &Area, scale_factor: f32) -> sk::RRect {
        let s = scale_factor;
        let lens = self.lens(area, s);
        let canvas = sk::Rect::from_xywh(area.min_x() + lens.left * s, area.min_y() + lens.top * s, lens.width * s, lens.height * s);
        let mut bounds = *self.rect.render_rect(area, s).rect();
        bounds.join(canvas);
        // (A host that swells or is pulled is scaled about its centre after this layer is taken: room for that.)
        let room = bounds.width().max(bounds.height()) * 0.12;
        sk::RRect::new_rect(bounds.with_outset((room, room)))
    }

    fn render(&self, ctx: RenderContext) {
        let s = ctx.scale_factor as f32;
        let area = ctx.layout_node.area;
        let canvas = ctx.canvas;
        let mut lens = self.lens(&area, s);
        let saved = canvas.save();
        // A pull's stretch of the host is undone here and drawn by the glass itself (GlassLayer's
        // canvas `scale`, about the host's centre).
        if let Some((sx, sy)) = lens.unstretch
            && (sx != 1. || sy != 1.)
        {
            let c = area.center();
            canvas.translate((c.x, c.y));
            canvas.scale((1. / sx, 1. / sy));
            canvas.translate((-c.x, -c.y));
        }
        // The page's colour, read from the backdrop: on a dark page, the lens made for one.
        if let Some(id) = lens.page
            && let Some(surface) = page_colour(canvas, id, &lens, (area.min_x(), area.min_y()), s)
        {
            let dark = 0.2126 * surface[0] + 0.7152 * surface[1] + 0.0722 * surface[2] <= 0.5;
            let mut chosen = match (&lens.dark, dark) {
                (Some(d), true) => (**d).clone(),
                _ => lens.into_owned(),
            };
            chosen.surface = surface;
            lens = Cow::Owned(chosen);
        }
        // A button melts into the buttons near it (COHESION): measured where it is on screen now.
        if let Some(id) = lens.button {
            let mut on_screen = lens.into_owned();
            let to_device = canvas.local_to_device_as_3x3();
            let centre = to_device.map_point((area.min_x() + (on_screen.left + on_screen.cx) * s, area.min_y() + (on_screen.top + on_screen.cy) * s));
            on_screen.screen_x = centre.x / s;
            on_screen.screen_y = centre.y / s;
            on_screen.scale = Some(to_device.scale_x());
            on_screen.near = Vec::new();
            on_screen.near = cohere_drawn(id, &on_screen);
            lens = Cow::Owned(on_screen);
        }
        draw(canvas, &lens, (area.min_x(), area.min_y()), s);
        canvas.restore_to_count(saved);
        self.rect.render(ctx);
    }
}

impl GlassRect {
    fn lens<'a>(&'a self, area: &Area, s: f32) -> Cow<'a, Lens> {
        match &self.look {
            Look::Lens(lens) => Cow::Borrowed(lens),
            Look::Glass(g) => Cow::Owned(g.to_lens(area.width() / s, area.height() / s, area.center().x / s, area.center().y / s)),
        }
    }
}

/// The page's colour where lens `m` (its canvas against `at`) begins: the four corners of its canvas,
/// read from the window's surface (what is painted there before the glass), the colour most of
/// them agree on. Read once per glass. A read from the GPU waits for it to finish what it was
/// asked: so the corners are copied on one frame (nothing waits) and read on the next, when the GPU
/// has long done the copy. Until then the glass takes the last page colour read (white at first).
fn page_colour(canvas: &Canvas, id: u64, m: &Lens, at: (f32, f32), dpr: f32) -> Option<Rgb> {
    thread_local! {
        /// The corners copied for a glass, waiting to be read; the last colour read.
        static CORNERS: RefCell<HashMap<u64, Vec<Image>>> = RefCell::new(HashMap::new());
        static LAST: std::cell::Cell<Option<Rgb>> = const { std::cell::Cell::new(None) };
    }
    if let Some((rgb, _)) = PAGES.with(|p| p.borrow().get(&id).copied()) {
        return Some(rgb);
    }
    // SAFETY: as in `pictures`.
    let mut surface = unsafe { canvas.surface() }?;
    if let Some(corners) = CORNERS.with(|c| c.borrow_mut().remove(&id)) {
        let info = sk::ImageInfo::new((1, 1), sk::ColorType::RGBA8888, sk::AlphaType::Unpremul, None);
        let mut context = surface.direct_context();
        let read: Vec<Rgb> = corners
            .iter()
            .filter_map(|image| {
                let mut pixel = [0u8; 4];
                image
                    .read_pixels_with_context(context.as_mut(), &info, &mut pixel, 4, (0, 0), sk::image::CachingHint::Disallow)
                    .then(|| [pixel[0] as f32 / 255., pixel[1] as f32 / 255., pixel[2] as f32 / 255.])
            })
            .collect();
        let close = |a: &Rgb, b: &Rgb| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02);
        if let Some(rgb) = read.iter().max_by_key(|a| read.iter().filter(|b| close(a, b)).count()).copied() {
            PAGES.with(|p| p.borrow_mut().insert(id, (rgb, Instant::now())));
            LAST.with(|l| l.set(Some(rgb)));
            return Some(rgb);
        }
    }
    let to_device = canvas.local_to_device_as_3x3();
    let base = canvas.base_layer_size();
    let (x0, y0) = (at.0 + m.left * dpr, at.1 + m.top * dpr);
    let (x1, y1) = (x0 + m.width * dpr - 1., y0 + m.height * dpr - 1.);
    let corners: Vec<Image> = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
        .into_iter()
        .filter_map(|(x, y)| {
            let p = to_device.map_point((x, y));
            let (px, py) = (p.x.round() as i32, p.y.round() as i32);
            if px < 0 || py < 0 || px >= base.width || py >= base.height {
                return None;
            }
            surface.image_snapshot_with_bounds(sk::IRect::from_xywh(px, py, 1, 1))
        })
        .collect();
    if !corners.is_empty() {
        CORNERS.with(|c| c.borrow_mut().insert(id, corners));
        // Read on the next frame.
        super::runtime::redraw();
    }
    Some(LAST.with(|l| l.get()).unwrap_or([1., 1., 1.]))
}

/// The GPU compiles a program the first time it draws a kind of glass, which takes a frame or
/// more: every kind is drawn once, the first time any glass is, into a small picture of its own
/// (the pictures it binds: each a copy, a level or nothing; the levels of every depth).
fn warm_up(canvas: &Canvas) {
    thread_local! {
        static WARM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if WARM.with(|w| w.replace(true)) || canvas.direct_context().is_none() {
        return;
    }
    let info = canvas.image_info().with_dimensions((8, 8));
    let Some(mut surface) = canvas.new_surface(&info, None) else { return };
    let Some(mut source) = canvas.new_surface(&info, None) else { return };
    source.canvas().clear(sk::Color::WHITE);
    let image = source.image_snapshot();
    let sampling = sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None);
    let picture = |tile| image.to_shader((tile, tile), sampling, None);
    let none = || sk::shaders::color(sk::Color::TRANSPARENT);
    let c = surface.canvas();
    let rect = sk::Rect::from_wh(8., 8.);
    EFFECT.with(|effect| {
        let data = sk::Data::new_copy(&vec![0u8; effect.uniform_size()]);
        // Clear glass: the copy (decal); its levels, the surroundings and the frost each a level
        // (clamp) or nothing. Tinted glass: nothing at all.
        for (around, frost, levels) in [(true, true, true), (true, false, true), (false, true, true), (false, false, true), (false, false, false)] {
            let children: Vec<ChildPtr> = effect
                .children()
                .iter()
                .map(|ch| {
                    let n = ch.name();
                    let shader = if n == "uBack0" {
                        if levels { picture(sk::TileMode::Decal) } else { None }
                    } else if n.starts_with("uBack") {
                        if levels { picture(sk::TileMode::Clamp) } else { None }
                    } else if n.starts_with("uAround") {
                        if around { picture(sk::TileMode::Clamp) } else { None }
                    } else if frost {
                        picture(sk::TileMode::Clamp)
                    } else {
                        None
                    };
                    ChildPtr::Shader(shader.unwrap_or_else(none))
                })
                .collect();
            if let Some(shader) = effect.make_shader(data.clone(), &children, None) {
                let mut paint = Paint::default();
                paint.set_shader(shader);
                c.draw_rect(rect, &paint);
            }
        }
    });
    CHAIN.with(|effects| {
        for effect in effects {
            let data = sk::Data::new_copy(&vec![0u8; effect.uniform_size()]);
            if let Some(shader) = effect.make_shader(data, &[ChildPtr::Shader(picture(sk::TileMode::Decal).unwrap_or_else(none))], None) {
                let mut paint = Paint::default();
                paint.set_shader(shader);
                c.draw_rect(rect, &paint);
            }
        }
    });
    // The sweep's shaders (the wave, the lean, the band), each with its pictures bound, and the
    // Gaussian blur of a frost, small and large: their first use is a toast or a dialog opening.
    crate::sweep::warm_gpu(&mut |effect: &RuntimeEffect| {
        let data = sk::Data::new_copy(&vec![0u8; effect.uniform_size()]);
        let children: Vec<ChildPtr> = effect.children().iter().map(|_| ChildPtr::Shader(picture(sk::TileMode::Clamp).unwrap_or_else(none))).collect();
        if let Some(shader) = effect.make_shader(data, &children, None) {
            let mut paint = Paint::default();
            paint.set_shader(shader);
            c.draw_rect(rect, &paint);
        }
    });
    for sigma in [2., 12.] {
        let mut paint = Paint::default();
        paint.set_image_filter(image_filters::blur((sigma, sigma), sk::TileMode::Clamp, None, None));
        c.draw_image_with_sampling_options(&image, (0, 0), sk::FilterMode::Linear, Some(&paint));
    }
    if let Some(mut context) = canvas.direct_context() {
        context.flush_and_submit_surface(&mut surface, None);
    }
}

/// `GLASS_PROF=<file>`: what the glass costs on the CPU, a line a second: glass drawn, and the
/// milliseconds spent copying the page, making the levels and drawing, per frame at worst and in all.
mod prof {
    use std::{cell::RefCell, io::Write, time::Instant};

    #[derive(Default)]
    struct Prof {
        on: Option<bool>,
        since: Option<Instant>,
        draws: u32,
        copy: f64,
        levels: f64,
        total: f64,
        worst: f64,
    }

    thread_local! {
        static PROF: RefCell<Prof> = RefCell::new(Prof::default());
    }

    pub fn on() -> bool {
        PROF.with(|p| *p.borrow_mut().on.get_or_insert_with(|| std::env::var_os("GLASS_PROF").is_some()))
    }

    /// `GLASS_SYNC` with `GLASS_PROF`: the GPU is waited for, so the times are the GPU's own work
    /// too (and the frame rate is not to be read). `1`: around each glass; `2`: at each step of it
    /// as well (each wait costs time of its own: compare runs, not steps).
    pub fn sync(canvas: &skia_safe::Canvas, step: bool) {
        thread_local! {
            static SYNC: u8 = std::env::var("GLASS_SYNC").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        }
        if on() && SYNC.with(|s| *s) > step as u8
            && let Some(mut context) = canvas.direct_context()
        {
            context.flush_submit_and_sync_cpu();
        }
    }

    /// One glass drawn: seconds copying the page, making its levels, and in all.
    pub fn add(copy: f64, levels: f64, total: f64) {
        PROF.with(|p| {
            let mut p = p.borrow_mut();
            let now = Instant::now();
            let since = *p.since.get_or_insert(now);
            p.draws += 1;
            p.copy += copy;
            p.levels += levels;
            p.total += total;
            p.worst = p.worst.max(total);
            if (now - since).as_secs_f64() >= 1. {
                let line = format!(
                    "{} glass/s, copy {:.1} ms/s, levels {:.1} ms/s, all {:.1} ms/s, worst glass {:.2} ms
",
                    p.draws,
                    p.copy * 1000.,
                    p.levels * 1000.,
                    p.total * 1000.,
                    p.worst * 1000.
                );
                if let Some(path) = std::env::var_os("GLASS_PROF")
                    && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path)
                {
                    let _ = f.write_all(line.as_bytes());
                }
                *p = Prof { on: p.on, since: Some(now), ..Prof::default() };
            }
        });
    }

    thread_local! {
        pub static COPY: std::cell::Cell<f64> = const { std::cell::Cell::new(0.) };
        pub static LEVELS: std::cell::Cell<f64> = const { std::cell::Cell::new(0.) };
    }
}

/// Writes one uniform (or one element of a uniform array) into the effect's uniform block.
fn write(effect: &RuntimeEffect, data: &mut [u8], name: &str, index: usize, v: &[f32]) {
    thread_local! {
        /// Each uniform's offset, element stride and count, looked up once.
        static PLACES: RefCell<HashMap<(usize, String), (usize, usize, usize)>> = RefCell::new(HashMap::new());
    }
    // (Keyed by the effect too: two effects may name a uniform alike.)
    let key = (effect.uniform_size() ^ (effect.children().len() << 20), name.to_string());
    let (offset, stride, count) = PLACES.with(|p| {
        if let Some(place) = p.borrow().get(&key) {
            return *place;
        }
        let u = effect.find_uniform(name).unwrap_or_else(|| panic!("no uniform {name}"));
        let count = u.count().max(1) as usize;
        let place = (u.offset(), u.size_in_bytes() / count, count);
        p.borrow_mut().insert(key, place);
        place
    });
    assert!(v.len() * 4 <= stride && index < count, "{name}[{index}] does not fit");
    let at = offset + index * stride;
    for (i, x) in v.iter().enumerate() {
        data[at + 4 * i..at + 4 * i + 4].copy_from_slice(&x.to_ne_bytes());
    }
}

/// Draws lens `m`, its canvas placed against `at` (canvas px, the element's top left), `dpr` device
/// px per logical px.
fn draw(canvas: &Canvas, m: &Lens, at: (f32, f32), dpr: f32) {
    if m.width < 2. || m.height < 2. {
        return;
    }
    let base = canvas.base_layer_size();
    let frame = Frame {
        dpr,
        viewport: (base.width as f32 / dpr, base.height as f32 / dpr),
        pointer: pointer(),
    };
    // `GLASS_OFF=1`: no glass is drawn, to measure what the rest of a frame costs.
    thread_local! {
        static OFF: bool = std::env::var_os("GLASS_OFF").is_some();
    }
    if OFF.with(|o| *o) {
        return;
    }
    let (dev_w, dev_h) = device_size(m, dpr);
    let origin = (at.0 + m.left * dpr, at.1 + m.top * dpr);
    warm_up(canvas);
    prof::sync(canvas, false);
    let started = prof::on().then(Instant::now);
    prof::COPY.set(0.);
    prof::LEVELS.set(0.);
    // Glass that nothing of shows (scrolled out of a scroll view, past the window) costs nothing.
    let on_device = Matrix::concat(&canvas.local_to_device_as_3x3(), &Matrix::translate(origin)).map_rect(sk::Rect::from_wh(dev_w, dev_h)).0;
    let clip = canvas.device_clip_bounds().map(|c| sk::Rect::from_irect(c)).unwrap_or_default();
    if !sk::Rect::intersects2(on_device, clip) {
        return;
    }
    EFFECT.with(|effect| {
        let mut data = vec![0u8; effect.uniform_size()];
        let mut frost_sigma = 0.;
        uniforms(m, &frame, &mut |name, i, v| {
            if name == "uFrostSigma" {
                frost_sigma = v[0];
            }
            write(effect, &mut data, name, i, v);
        });
        let pictures = if m.refraction.is_some() {
            match pictures(canvas, m, &frame, origin, (dev_w, dev_h), frost_sigma * m.unit * dpr) {
                Some(pictures) => pictures,
                None => return,
            }
        } else {
            // Tinted glass reads nothing of the page.
            Pictures::default()
        };
        let none = || sk::shaders::color(sk::Color::TRANSPARENT);
        let children: Vec<ChildPtr> = effect
            .children()
            .iter()
            .map(|c| {
                let name = c.name();
                let picked = if let Some(n) = name.strip_prefix("uBack") {
                    pictures.back.get(n.parse::<usize>().unwrap()).or(pictures.back.last())
                } else if let Some(n) = name.strip_prefix("uAround") {
                    pictures.around.get(n.parse::<usize>().unwrap()).or(pictures.around.last())
                } else {
                    pictures.frost.as_ref()
                };
                ChildPtr::Shader(picked.cloned().unwrap_or_else(none))
            })
            .collect();
        let Some(shader) = effect.make_shader(sk::Data::new_copy(&data), &children, None) else { return };
        let mut paint = Paint::default();
        paint.set_shader(shader);
        let saved = canvas.save();
        canvas.translate(origin);
        if let Some([x, y, w, h]) = m.cut {
            canvas.clip_rect(sk::Rect::from_xywh(x * dpr, y * dpr, w * dpr, h * dpr), sk::ClipOp::Difference, true);
        }
        canvas.draw_rect(sk::Rect::from_wh(dev_w, dev_h), &paint);
        canvas.restore_to_count(saved);
    });
    prof::sync(canvas, false);
    if let Some(t) = started {
        prof::add(prof::COPY.get(), prof::LEVELS.get(), t.elapsed().as_secs_f64());
    }
}

/// What the shader reads of the page, each read in canvas px: the web's picture of the page under
/// the canvas and its mip levels (uBack0…), its picture of the surroundings and its levels
/// (uAround0…), and the frost (uFrostPic). A level that is not made is read as the highest one that is.
#[derive(Default)]
struct Pictures {
    back: Vec<sk::Shader>,
    around: Vec<sk::Shader>,
    frost: Option<sk::Shader>,
}

/// Room around each picture in the atlas, so that a bilinear read at its edge reads its own edge.
const PAD: f32 = 2.;

/// One picture to draw into the atlas: its size (texels), and where it goes.
struct Slot {
    w: f32,
    h: f32,
    x: f32,
    y: f32,
}

/// Places the slots in rows (a shelf), largest first: the atlas's size.
fn pack(slots: &mut [&mut Slot]) -> (f32, f32) {
    let width = slots.iter().map(|s| s.w + 2. * PAD).fold(0., f32::max).max(64.);
    let (mut x, mut y, mut row) = (0f32, 0f32, 0f32);
    for s in slots.iter_mut() {
        if x + s.w + 2. * PAD > width {
            x = 0.;
            y += row;
            row = 0.;
        }
        s.x = x + PAD;
        s.y = y + PAD;
        x += s.w + 2. * PAD;
        row = row.max(s.h + 2. * PAD);
    }
    // (Rounded up, so that atlases of glass that changes size a little are the same size: Skia
    // keeps their textures and hands them out again.)
    let up = |v: f32| (v / 64.).ceil() * 64.;
    (up(width), up(y + row))
}

/// The size of mip level `n` of a picture `texels` big, as the GPU's mip chain has it.
fn level_size(n: usize, texels: (f32, f32)) -> (f32, f32) {
    let k = 2f32.powi(n as i32);
    ((texels.0 / k).floor().max(1.), (texels.1 / k).floor().max(1.))
}

/// The page under the glass, as `Pictures`: per glass and frame, one copy of the page under its
/// canvas (and one of its surroundings, when it mirrors them), their mip chains made by the GPU (a
/// 2 × 2 box per level, as WebGL makes them), and the levels this frame reads, with the frost, drawn
/// into one atlas in one pass. `frost_px`: the frost's deviation in device px. None if the
/// window's surface cannot be read.
fn pictures(canvas: &Canvas, m: &Lens, frame: &Frame, origin: (f32, f32), (dev_w, dev_h): (f32, f32), frost_px: f32) -> Option<Pictures> {
    let dpr = frame.dpr;
    let to_device = Matrix::concat(&canvas.local_to_device_as_3x3(), &Matrix::translate(origin));
    let base = canvas.base_layer_size();
    let window = sk::IRect::from_wh(base.width, base.height);
    // SAFETY: Freya paints into the window's surface through its canvas; the handle is reference
    // counted and only lives for this paint.
    let mut surface = unsafe { canvas.surface() }?;
    // A picture of `rect` (canvas px): its box on the device, and a copy of what of it is on the
    // window (with its mip chain). Past the window it is empty, as the web's is past what it painted.
    let mut copy = |rect: sk::Rect| -> Option<(sk::Rect, Image, sk::IPoint)> {
        let on_device = to_device.map_rect(rect).0;
        let out: sk::IRect = sk::RoundOut::round_out(&on_device);
        let bounds = sk::IRect::intersect(&out, &window)?;
        let image = surface.image_snapshot_with_bounds(bounds)?;
        Some((on_device, image, sk::IPoint::new(bounds.left, bounds.top)))
    };
    let (back_top, around_top) = top_levels(m, frame);
    let t0 = Instant::now();
    // The page under the canvas, at device px (the web's uBack: the canvas, at its resolution).
    let canvas_box = sk::Rect::from_wh(dev_w, dev_h);
    let (back_box, back, back_at) = copy(canvas_box)?;
    let back_texels = (back_box.width().round().max(1.), back_box.height().round().max(1.));
    // Its surroundings at AROUND_SCALE texels per CSS px (the web's uAround), when it mirrors them.
    let around = around_picture(m).and_then(|(b, (aw, ah))| {
        let rect = sk::Rect::from_xywh(b[0] * dpr, b[1] * dpr, b[2] * dpr, b[3] * dpr);
        copy(rect).map(|(on_device, image, at)| (on_device, image, at, (aw, ah)))
    });
    // The atlas: back levels 1…top, around levels 0…top, and the frost.
    let mut back_slots: Vec<Slot> = (1..=back_top)
        .map(|n| {
            let (w, h) = level_size(n, back_texels);
            Slot { w, h, x: 0., y: 0. }
        })
        .collect();
    let mut around_slots: Vec<Slot> = match &around {
        Some((_, _, _, texels)) => (0..=around_top)
            .map(|n| {
                let (w, h) = level_size(n, *texels);
                Slot { w, h, x: 0., y: 0. }
            })
            .collect(),
        None => Vec::new(),
    };
    // The frost: a Gaussian at its own deviation, made at a size it does not need more than.
    let down = (frost_px / 3.).floor().clamp(1., 16.);
    let mut frost_slot = (frost_px > 0.05).then(|| Slot { w: (back_texels.0 / down).ceil().max(1.), h: (back_texels.1 / down).ceil().max(1.), x: 0., y: 0. });
    let (aw, ah) = {
        let mut all: Vec<&mut Slot> = back_slots.iter_mut().chain(around_slots.iter_mut()).chain(frost_slot.iter_mut()).collect();
        all.sort_by(|a, b| b.h.total_cmp(&a.h));
        if all.is_empty() { (0., 0.) } else { pack(&mut all) }
    };
    // Reads a picture placed at `place` (picture px → atlas or copy px) in canvas px.
    let read = |image: &Image, to_picture: Matrix, tile: sk::TileMode| {
        image.to_shader((tile, tile), sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None), &to_picture.invert()?)
    };
    // Canvas px → a picture of the device box `on_device` that is `texels` big, at slot `s`.
    let to_slot = |on_device: sk::Rect, s: &Slot| {
        let fit = Matrix::concat(
            &Matrix::translate((s.x, s.y)),
            &Matrix::concat(&Matrix::scale((s.w / on_device.width(), s.h / on_device.height())), &Matrix::translate((-on_device.left, -on_device.top))),
        );
        fit
    };
    prof::sync(canvas, true);
    prof::COPY.set(t0.elapsed().as_secs_f64());
    let t1 = Instant::now();
    let mut pictures = Pictures::default();
    // Level 0 of the page under the canvas: the copy itself.
    pictures.back.push(read(&back, Matrix::concat(&Matrix::translate((-back_at.x as f32, -back_at.y as f32)), &to_device), sk::TileMode::Decal)?);
    if aw > 0. {
        let info = back.image_info().with_dimensions((aw as i32, ah as i32));
        let mut atlas = canvas.new_surface(&info, None)?;
        let c = atlas.canvas();
        c.clear(sk::Color::TRANSPARENT);
        // A level of a chain: the page copy `image` (at device `at`), whose box `on_device` is first
        // read at `s0` texels (S0), `d` halvings down; padded by its edge.
        let level = |image: &Image, at: sk::IPoint, on_device: sk::Rect, s0: (f32, f32), d: usize, s: &Slot| {
            let Some(src) = image.to_shader(
                (sk::TileMode::Decal, sk::TileMode::Decal),
                sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None),
                &Matrix::translate((at.x as f32, at.y as f32)),
            ) else {
                return;
            };
            let d = d.min(CHAIN_DEPTH);
            CHAIN.with(|effects| {
                let effect = &effects[d];
                let mut data = vec![0u8; effect.uniform_size()];
                write(effect, &mut data, "origin", 0, &[on_device.left, on_device.top]);
                write(effect, &mut data, "scale0", 0, &[on_device.width() / s0.0, on_device.height() / s0.1]);
                for k in 0..=CHAIN_DEPTH {
                    let (w, h) = level_size(k, s0);
                    write(effect, &mut data, "sizes", k, &[w, h]);
                }
                let Some(shader) = effect.make_shader(sk::Data::new_copy(&data), &[ChildPtr::Shader(src)], Some(&Matrix::translate((s.x, s.y)))) else {
                    return;
                };
                let mut paint = Paint::default();
                paint.set_shader(shader);
                c.draw_rect(sk::Rect::from_xywh(s.x - PAD, s.y - PAD, s.w + 2. * PAD, s.h + 2. * PAD), &paint);
            });
        };
        // The page under the canvas: S0 is the canvas at device px; level n is n halvings down.
        for (i, s) in back_slots.iter().enumerate() {
            level(&back, back_at, back_box, (dev_w, dev_h), i + 1, s);
        }
        // The surroundings: S0 is their box at 2^steps × AROUND_SCALE texels per CSS px (as near the
        // device's own as halvings reach), halved `steps` times to the web's picture, then its levels.
        if let Some((on_device, image, at, (aw, ah))) = &around {
            let steps = (dpr / AROUND_SCALE).log2().floor().max(0.) as usize;
            let k = 2f32.powi(steps as i32);
            for (n, s) in around_slots.iter().enumerate() {
                level(image, *at, *on_device, (aw * k, ah * k), steps + n, s);
            }
        }
        if let Some(s) = &frost_slot {
            let place = Matrix::concat(&to_slot(back_box, s), &Matrix::translate((back_at.x as f32, back_at.y as f32)));
            let mut paint = Paint::default();
            paint.set_image_filter(image_filters::blur((frost_px, frost_px), sk::TileMode::Clamp, None, None));
            let saved = c.save();
            c.clip_rect(sk::Rect::from_xywh(s.x - PAD, s.y - PAD, s.w + 2. * PAD, s.h + 2. * PAD), None, None);
            c.concat(&place);
            c.draw_image_with_sampling_options(&back, (0, 0), sk::FilterMode::Linear, Some(&paint));
            c.restore_to_count(saved);
        }
        let atlas = atlas.image_snapshot();
        let in_atlas = |on_device: sk::Rect, s: &Slot| read(&atlas, Matrix::concat(&to_slot(on_device, s), &to_device), sk::TileMode::Clamp);
        for s in &back_slots {
            pictures.back.push(in_atlas(back_box, s)?);
        }
        if let Some((on_device, _, _, _)) = &around {
            for s in &around_slots {
                pictures.around.push(in_atlas(*on_device, s)?);
            }
        }
        if let Some(s) = &frost_slot {
            pictures.frost = Some(in_atlas(back_box, s)?);
        }
    }
    prof::sync(canvas, true);
    prof::LEVELS.set(t1.elapsed().as_secs_f64());
    Some(pictures)
}

#[cfg(test)]
mod tests {
    use super::*;


    /// The mip chain's shader, at every depth (one effect each).
    #[test]
    fn chain_shaders_compile() {
        CHAIN.with(|effects| {
            assert_eq!(effects.len(), CHAIN_DEPTH + 1);
            for e in effects {
                assert!(e.find_uniform("sizes").is_some_and(|u| u.count() == 9));
            }
        });
    }

    #[test]
    fn shader_compiles() {
        if let Err(e) = RuntimeEffect::make_for_shader(SKSL, None) {
            panic!("{e}");
        }
    }

    /// Every uniform the lens fills exists in the shader with room for it, and every uniform of
    /// the shader is filled.
    #[test]
    fn uniforms_fill_the_shader() {
        let effect = RuntimeEffect::make_for_shader(SKSL, None).unwrap();
        let frame = Frame { dpr: 2., viewport: (800., 600.), pointer: Pointer::default() };
        let mut lens = Lens::button(120., 48., ButtonPose { press: 0.5, ..ButtonPose::default() }, 0.6, [1.; 3], [1.; 3]);
        lens.droplets = vec![Drop { x: 10., y: 0., r: 8., k: 4. }];
        lens.near = vec![Near::default()];
        let mut data = vec![0u8; effect.uniform_size()];
        let mut seen = std::collections::HashSet::new();
        uniforms(&lens, &frame, &mut |name, i, v| {
            write(&effect, &mut data, name, i, v);
            seen.insert(name);
        });
        for u in effect.uniforms() {
            assert!(seen.contains(u.name()), "{} is never set", u.name());
        }
        // Every child is a picture `draw` binds by name.
        for c in effect.children() {
            let n = c.name();
            let level = n.strip_prefix("uBack").or(n.strip_prefix("uAround"));
            assert!(level.is_some_and(|l| l.parse::<usize>().is_ok_and(|l| l <= 8)) || n == "uFrostPic", "{n}");
        }
    }

    #[test]
    fn glass_maps_onto_a_lens() {
        let lens = Glass::default().to_lens(120., 48., 0., 0.);
        let unit = 48. / 120.;
        assert_eq!((lens.hx, lens.hy, lens.radius), (60., 24., 999.));
        assert!((lens.bevel - 14. / unit).abs() < 1e-4);
        assert!((lens.refraction.unwrap().refract - 18. / unit).abs() < 1e-4);
        assert_eq!(lens.strength, 1.);
        assert!((lens.shadow - 0.066).abs() < 1e-6);
        // The canvas holds the body and room around it: centred on the body.
        assert_eq!((lens.cx + lens.left, lens.cy + lens.top), (60., 24.));
    }
}
