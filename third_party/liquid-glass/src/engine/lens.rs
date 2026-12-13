//! engine.ts `GlassLens` (one frame of one glass shape) and the code in `createEngine` that turns
//! it into the FRAGMENT shader's uniforms (`draw`, `aimOf`, `shineOf`, and COHESION's `measure`,
//! `nearValues` and `cohere`), line by line.
//!
//! Lengths are CSS px (Freya's logical px) unless a field says design units, as on the web.
//!
//! Not ported, because natively there is nothing for them to do:
//! - `refraction.paint`, `reflection.paint`, `reflection.live`, `refraction.part`: the web paints the
//!   page into pictures itself; natively the shader reads the real backdrop.
//! - `lightOf` (another view's light): pass that view's [`Lit`] as `lit` instead.
//! - The engine's own state that fills a few uniforms (the flash of a press, `flashOf`; the light
//!   of a press, `lights`; the pointer, for `aimOf`; the neighbours, `nears`) comes in on the lens:
//!   `glow`, [`Lens::lit`], [`Pointer`] and [`Lens::near`].

use super::{
    constants::*,
    ease::{
        lerp,
        smooth,
    },
};

pub type Rgb = [f32; 3];

fn clamp01(v: f32) -> f32 {
    v.clamp(0., 1.)
}

/// Separated droplet: centre x relative to the lens centre, radius, gooey bridge softness.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Droplet {
    pub x: f32,
    pub r: f32,
    pub k: f32,
}

/// One of a row of droplets: centre relative to the lens centre, radius and gooey bridge softness, in CSS px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drop {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub k: f32,
}

/// Gathers the bridge around one point: the softness falls off from `x` (relative to the body's centre) over `w` px, so a thinning bridge narrows into a neck there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Neck {
    pub x: f32,
    pub w: f32,
}

/// Fades the softness out towards the body's far edge: `amount` 0–1 (0 = none), recovering over `reach` × the body's height from that edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fade {
    pub amount: f32,
    pub reach: f32,
}

/// The blob's own glass, when it is not the body's: tint cover (0–1), frost in CSS px, the
/// bend's falloff and depth (as `tune.bendCurve` / `tune.bendDepth`) and a rim line
/// (opacity, width in CSS px). It casts no shadow then, and the two glasses melt at the neck.
/// `color` is its tint colour (left out: the body's `color`), `saturation` how vivid what
/// shows through it is (left out: the lens's own) and `borderShade` the line's grey, from
/// 0 black to 1 white (left out: white).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlobMaterial {
    pub frost: f32,
    pub blur: f32,
    pub bend_curve: f32,
    pub bend_depth: f32,
    pub border_alpha: f32,
    pub border_width: f32,
    pub color: Option<Rgb>,
    pub saturation: Option<f32>,
    pub border_shade: Option<f32>,
}

/// A second rounded box melted into the body, in any direction: centre relative to the body's
/// centre, half size, corner radius and gooey bridge softness (all CSS px). Omit it and the
/// shape is exactly the body (and droplet) alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blob {
    pub x: f32,
    pub y: f32,
    pub hx: f32,
    pub hy: f32,
    pub r: f32,
    pub k: f32,
    pub neck: Option<Neck>,
    pub fade: Option<Fade>,
    pub material: Option<BlobMaterial>,
}

/// An outline: a second flat line on the very edge of the glass, `width` CSS px wide. The border line, if any, then lies just inside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outline {
    pub color: Rgb,
    pub alpha: f32,
    pub width: f32,
}

/// Bezel bend, as Glisse's glass bends a picture (github.com/0kzh/glisse, MIT): a point a share
/// x of the bevel's width in from the edge shows what lies `bend × (1 − √((2 − x) x))` further
/// in, along the way in from the rim. `depth` is the bevel's width and `bend` the pull at the
/// very edge, both in CSS px (a bevel as wide as half the glass is a dome: a lens; a negative
/// bend pulls outwards). `zoom` magnifies about the centre (1 = not at all). `split` is how far
/// apart the colours are read along the bend, as a share of it (Glisse: 0.2 × its dispersion).
/// `shine` is the light on the rim, 0–1: a white line 1.2px wide, lit from the upper left and,
/// as its echo, the lower right. `refract`, `magnify`, `radial` and the bend band are then unused.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bezel {
    pub depth: f32,
    pub bend: f32,
    pub zoom: Option<f32>,
    pub split: Option<f32>,
    pub shine: Option<f32>,
}

/// Textured lens: paints what lies beneath and bends it. (Natively what lies beneath is the
/// real backdrop: there is no `paint`, and no `part`.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Refraction {
    pub refract: f32,
    pub magnify: f32,
    pub dispersion: f32,
    pub blur_center: f32,
    pub blur_edge: f32,
    /// 1 = frosted (flat `color`), 0 = perfectly clear.
    pub frost: f32,
    /// Frosted blur of the backdrop: a gaussian deviation in CSS px, like CSS `blur()`. 0 or omitted = sharp.
    pub blur: Option<f32>,
    /// How much of the frost shows over the sharp bend (0–1, default 1).
    pub blur_mix: Option<f32>,
    /// Radial bend, as the old SVG card drew it: each point near the rim looks towards the
    /// centre, by this fraction of the viewport (0.065 there), falling off as (1 − d/half)^bendCurve,
    /// and the frost blurs the bent picture. `refract`, `magnify` and the bend band are then unused.
    pub radial: Option<f32>,
    pub bezel: Option<Bezel>,
}

/// What the rim mirrors, while the glass is clear: the page around it (see MIRROR). `height` is
/// the glass's own height at rest, in CSS px: the rim looks about that far. (Natively the
/// surroundings are the real backdrop: there is no `paint`, and every frame is `live`.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reflection {
    pub height: f32,
}

/// Fine-tuning of the look. Every field defaults to the kit's own value, noted in brackets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tune {
    /// × rim light [1] and × its line's thickness [1].
    pub rim: Option<f32>,
    pub rim_width: Option<f32>,
    /// × fresnel glow on the lit side [1], × inner shading [1], × top reflection [1], × warm caustic [1].
    pub fresnel: Option<f32>,
    pub inner: Option<f32>,
    pub reflection: Option<f32>,
    pub caustic: Option<f32>,
    /// × what the rim of clear glass mirrors of its surroundings [1] (see `reflection` above; 0 = nothing).
    pub mirror: Option<f32>,
    /// Falloff of the bend from the rim inwards, an exponent [1.6]; × how far in it reaches [1].
    pub bend_curve: Option<f32>,
    pub bend_depth: Option<f32>,
    /// Saturation of what shows through [1]; × the frost at the rim [1].
    pub saturation: Option<f32>,
    pub frost_edge: Option<f32>,
}

/// Which edge a glow's halo spills past.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HaloAround {
    #[default]
    Body,
    Blob,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Halo {
    pub around: HaloAround,
    pub amount: f32,
}

/// Light let into the glass at one point (a press): centre relative to the body's centre and
/// reach, in CSS px, and how strong (0 = none; see GLOW). It brightens all the glass near it alike, a melted blob
/// included, unless `blob` says how much of it the blob takes (0–1; 0 keeps the light to the body). `halo` lets it
/// spill past one edge, the body's or the blob's (0–1, how much): there
/// it brightens the page's colour the same way. Without it nothing shows outside the glass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LensGlow {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub amount: f32,
    pub blob: Option<f32>,
    pub halo: Option<Halo>,
}

/// engine.ts `Lit`, the part `shineOf` reads: the light of a press (LIGHT) on this glass. Its
/// centre relative to the lens centre (CSS px), how far up it is (the spring's value, 0–1; LIGHT.press
/// at full) and whether the press landed on the blob. Natively the component steps the spring.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lit {
    pub x: f32,
    pub y: f32,
    pub glow: f32,
    pub on_blob: bool,
}

/// What a glass takes for one glass it melts into (COHESION), as `nearValues` writes it: the nine
/// vec4s (uNear, uNearShape, uNearTint, uNearLine, uNearLook, uNearShade, uNearMirror, uNearGlow,
/// uNearLight) and uNearPair. Made by [`near_values`] / [`cohere`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Near {
    pub values: [[f32; 4]; 9],
    pub pair: [f32; 2],
}

/// The pointer, for the rim light that leans towards it (engine.ts `pointer`): where it is on
/// screen (CSS px) and how far its light has come in (0–1; the engine eases it in at 6/s while the
/// pointer is over the page).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub mix: f32,
}

/// One frame of one glass shape. Lengths in CSS px; origin = the canvas's top-left.
///
/// Natively the canvas is not an element: it is the region the glass draws in, placed against the
/// top left of the element the lens is wrapped around (`left`, `top`, as the web places its canvas
/// against the host's padding box).
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    /// Canvas position inside its positioned parent, and its size.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    /// CSS px per design unit (the shading is designed for a 120-unit-tall lens).
    pub unit: f32,
    /// Body centre and half size.
    pub cx: f32,
    pub cy: f32,
    pub hx: f32,
    pub hy: f32,
    pub radius: f32,
    /// The radius of each corner where they differ: top left, top right, bottom right, bottom left (CSS px). Omit it and all four are `radius`.
    pub corners: Option<[f32; 4]>,
    /// Horizontal shift of the body (it pulls back while a droplet separates).
    pub body_x: f32,
    /// Separated droplet: centre x relative to the lens centre, radius, gooey bridge softness.
    pub droplet: Option<Droplet>,
    /// More droplets, four at most, each melted into the shape before it (the body, then the
    /// droplets listed earlier), so a row of them buds off as one chain (see BUD). Empty = none.
    pub droplets: Vec<Drop>,
    pub blob: Option<Blob>,
    /// Bevel width (design units).
    pub bevel: f32,
    /// Width of the band that bends the backdrop (design units), when it must not follow
    /// the bevel: a lens with square corners keeps its bevel within the corner radius but
    /// still bends as deep as a pill. Omit for the default, `bevel × 0.35`.
    pub band: Option<f32>,
    pub shadow: f32,
    pub shadow_softness: f32,
    pub shadow_offset: f32,
    /// `true`: the drop shadow begins right at the glass's edge. Left out, it comes up a little way off the edge, as the kit's buttons cast it.
    pub shadow_flush: bool,
    /// 0 = flat liquid (no light or shadow), 1 = full glass lighting.
    pub strength: f32,
    pub color: Rgb,
    pub surface: Rgb,
    /// How much the rim thins towards the surface colour (tinted glass).
    pub edge_clear: f32,
    pub border: Option<Rgb>,
    /// Opacity of the border line (0–1, default 1).
    pub border_alpha: Option<f32>,
    /// Width of the border line in CSS px (default 1).
    pub border_width: Option<f32>,
    pub outline: Option<Outline>,
    pub refraction: Option<Refraction>,
    pub reflection: Option<Reflection>,
    pub tune: Option<Tune>,
    /// Rim light leans towards the cursor.
    pub cursor_light: bool,
    pub glow: Option<LensGlow>,
    /// `false`: this glass does not take the light under the pointer (see LIGHT).
    pub pointer_light: Option<bool>,
    /// Lens centre on screen, for aiming the cursor light.
    pub screen_x: f32,
    pub screen_y: f32,
    /// How large one CSS px of the canvas is on screen (1 when omitted). Glass that melts into its neighbours (COHESION) is measured with it.
    pub scale: Option<f32>,
    /// native: the light of a press on this glass (the engine's `lights`), for `shineOf`.
    pub lit: Option<Lit>,
    /// native: the glass this one melts into (the engine's `nears`), four at most.
    pub near: Vec<Near>,
    /// native: a box cut out of the canvas (left, top, width, height; CSS px from the canvas's top
    /// left): nothing of the glass is drawn there. GlassPopup's `clip-path: path(evenodd, …)` on the
    /// surface's canvas, which leaves out the control's box while the two are joined.
    pub cut: Option<[f32; 4]>,
    /// native: this glass is a button (`view.button`), known by this id: it melts into the buttons
    /// near it (COHESION), worked out as it is drawn ([`Lens::near`] is then filled in).
    pub button: Option<u64>,
    /// native: the stretch of a pull its host carries (`view.pulled.sx`, `sy`): undone on the canvas,
    /// about the host's centre, as GlassLayer undoes it with the canvas's CSS `scale`.
    pub unstretch: Option<(f32, f32)>,
    /// native: the page's colour is read from the backdrop where the canvas begins (the web reads the
    /// first ancestor with a background, `surfaceColorOf`), and becomes `surface`; on a dark page
    /// (luminance 0.5 or less) `dark` is drawn instead, if given. The id keys what was read: it is
    /// read again twice a second at most.
    pub page: Option<u64>,
    pub dark: Option<std::rc::Rc<Lens>>,
}

impl Default for Lens {
    /// `GlassLens` has no defaults of its own for what it requires: this is an empty canvas with
    /// clear, unlit glass on a white page. Every optional field is left out, so it takes the
    /// kit's default where it is read.
    fn default() -> Self {
        Self {
            left: 0.,
            top: 0.,
            width: 0.,
            height: 0.,
            unit: 1.,
            cx: 0.,
            cy: 0.,
            hx: 0.,
            hy: 0.,
            radius: 0.,
            corners: None,
            body_x: 0.,
            droplet: None,
            droplets: Vec::new(),
            blob: None,
            bevel: DESIGN_HEIGHT * 0.42,
            band: None,
            shadow: 0.,
            shadow_softness: 0.,
            shadow_offset: 0.,
            shadow_flush: false,
            strength: 1.,
            color: [1., 1., 1.],
            surface: [1., 1., 1.],
            edge_clear: 0.2,
            border: None,
            border_alpha: None,
            border_width: None,
            outline: None,
            refraction: None,
            reflection: None,
            tune: None,
            cursor_light: false,
            glow: None,
            pointer_light: None,
            screen_x: 0.,
            screen_y: 0.,
            scale: None,
            lit: None,
            near: Vec::new(),
            cut: None,
            button: None,
            unstretch: None,
            page: None,
            dark: None,
        }
    }
}

/// Texels per CSS px of the web's picture of the surroundings: it is only ever seen blurred.
pub const AROUND_SCALE: f32 = 0.5;

/// What else a frame's uniforms depend on: device px per CSS px (the web caps it at 2; natively
/// the glass is drawn at the window's own), the viewport in CSS px (`radial` is a share of it) and
/// the pointer (the cursor light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub dpr: f32,
    pub viewport: (f32, f32),
    pub pointer: Pointer,
}

/// engine.ts `aimOf`: the way the cursor light comes from for a lens (uLightDir, as an angle), and how much the rim leans to it (uLightMix).
pub fn aim_of(m: &Lens, pointer: Pointer) -> (f32, f32) {
    let dx = pointer.x - m.screen_x;
    let dy = pointer.y - m.screen_y;
    let d = dx.hypot(dy);
    // The light turns in half-degree steps (one step is less than a level of rim light on an
    // 8-bit screen), and stays put while it is off: a cursor moving far away, or over glass
    // without cursor light, leaves the frame as it is.
    let mix = if m.cursor_light { pointer.mix } else { 0. };
    let aim = if mix > 0. && d > 0.5 {
        ((dy.atan2(dx) * (360. / std::f32::consts::PI)).round() * std::f32::consts::PI) / 360.
    } else {
        -std::f32::consts::PI / 2.
    };
    (aim, mix)
}

/// engine.ts `shineOf`: a glass's light of a press (LIGHT) as its shader takes it (uLight): centre and radius (canvas px, from the lens centre) and how white; None while it is out.
pub fn shine_of(lit: &Lit, m: &Lens) -> Option<[f32; 4]> {
    let shine = if LIGHT.on && m.pointer_light != Some(false) { clamp01(lit.glow) } else { 0. };
    if shine <= 0. {
        return None;
    }
    let page_l = 0.2126 * m.surface[0] + 0.7152 * m.surface[1] + 0.0722 * m.surface[2];
    // (A press on a surface beside the control takes the surface's size, not the control's.)
    let side = match (lit.on_blob, m.blob) {
        (true, Some(b)) => b.hx.max(b.hy),
        _ => m.hx.max(m.hy),
    };
    let span = (LIGHT.size * 2. * side).clamp(LIGHT.size_min, LIGHT.size_min.max(LIGHT.size_max));
    Some([lit.x, lit.y, span, shine * clamp01(lerp(LIGHT.strength_dark, LIGHT.strength, smooth(0.25, 0.6, page_l)))])
}

/// engine.ts `mirrorOf`: how much a lens mirrors of its surroundings (see `mirror` in `draw`): only clear glass does.
pub fn mirror_of(m: &Lens) -> f32 {
    match m.refraction {
        Some(r) => m.strength * m.tune.and_then(|t| t.mirror).unwrap_or(1.).max(0.) * clamp01((1. - r.frost) / 0.4),
        None => 0.,
    }
}

/// engine.ts `mirrorShapeOf`: how far into the glass the mirrored band goes, how far the rim looks, and how soft the picture is (CSS px; see uMirror.z, uReach and uSoft).
pub fn mirror_shape_of(m: &Lens) -> (f32, f32, f32) {
    let reached = reached_of(m);
    let deep = MIRROR.depth.max(0.01) * 1f32.max(m.hx.min(m.hy).min(if reached != 0. { reached } else { f32::INFINITY }));
    let reach = if mirror_of(m) > 0. && m.reflection.is_some() { reached } else { 0. };
    (deep, reach, MIRROR.soft.max(0.) * reached)
}

fn reached_of(m: &Lens) -> f32 {
    m.reflection.map_or(0., |f| {
        (f.height * MIRROR.reach).clamp(MIRROR.reach_min, MIRROR.reach_min.max(MIRROR.reach_max))
    })
}

/// The frame's device size (engine.ts `devW`, `devH`).
pub fn device_size(m: &Lens, dpr: f32) -> (f32, f32) {
    ((m.width * dpr).round().max(2.), (m.height * dpr).round().max(2.))
}

/// engine.ts `draw`, the uniforms: every value the FRAGMENT shader takes for this lens, as the web
/// sets it, through `set(name, index, values)` (index: the element of a uniform array). The
/// web's pictures (uBack, uFront, uAround, uFrostPic) are not uniforms here: see `glass.rs`.
/// The values the native shader adds are marked `native`.
pub fn uniforms(m: &Lens, f: &Frame, set: &mut dyn FnMut(&'static str, usize, &[f32])) {
    let mut set1 = |name: &'static str, v: &[f32]| set(name, 0, v);
    let dpr = f.dpr;
    let (dev_w, dev_h) = device_size(m, dpr);
    let unit = m.unit;
    let r = m.refraction.as_ref();
    // Only clear glass mirrors: in full while its own colour covers it no more than a clear
    // button's tint does (0.6), less as the cover grows, and not at all once the glass is its
    // own colour (tinted glass, a lens frosted over at rest, a control painted in its fill).
    // Unlit glass mirrors nothing either.
    let clear = r.map_or(0., |r| clamp01((1. - r.frost) / 0.4));
    let mirror = m.strength * m.tune.and_then(|t| t.mirror).unwrap_or(1.).max(0.) * clear;
    let reflected = if mirror > 1e-3 { m.reflection } else { None };
    if let Some(fl) = reflected {
        let reach = (fl.height * MIRROR.reach).clamp(MIRROR.reach_min, MIRROR.reach_min.max(MIRROR.reach_max));
        let aw = ((m.width + 2. * reach) * AROUND_SCALE).ceil().max(2.);
        let ah = ((m.height + 2. * reach) * AROUND_SCALE).ceil().max(2.);
        // (Natively the picture is taken on every frame, where the canvas is: a.left = m.left.)
        set1("uAroundBox", &[-reach / unit, -reach / unit, aw / AROUND_SCALE / unit, ah / AROUND_SCALE / unit]);
        set1("uAroundScale", &[AROUND_SCALE * unit]);
        set1("uReach", &[reach / unit]);
    } else {
        set1("uAroundBox", &[0., 0., 1., 1.]);
        set1("uAroundScale", &[1.]);
        set1("uReach", &[0.]);
    }
    set1("uTextured", &[if r.is_some() { 1. } else { 0. }]);
    set1("uRefract", &[r.map_or(0., |r| r.refract)]);
    set1("uMag", &[r.map_or(0., |r| r.magnify)]);
    set1("uDisp", &[r.map_or(0., |r| r.dispersion)]);
    set1("uBlurCenter", &[r.map_or(0., |r| r.blur_center)]);
    set1("uBlurEdge", &[r.map_or(0., |r| r.blur_edge)]);
    // Blur level follows screen density (reference: 2.27 device px per design unit).
    set1("uBlurShift", &[((unit * dpr) / 2.27).max(1e-3).log2()]);
    set1("uFrost", &[r.map_or(0., |r| r.frost)]);
    let frost_blur = r.and_then(|r| r.blur).unwrap_or(0.).max(0.) / unit;
    set1("uFrostBlur", &[frost_blur]);
    // native: the deviation of the frost blurred beforehand (design units).
    set1("uFrostSigma", &[frost_blur]);
    set1("uFrostMix", &[clamp01(r.and_then(|r| r.blur_mix).unwrap_or(1.))]);
    // Radial bend: a share of the viewport per axis, as the SVG card's map was.
    let radial = r.and_then(|r| r.radial).unwrap_or(0.).max(0.);
    set1("uRadial", &[(radial * f.viewport.0) / unit, (radial * f.viewport.1) / unit]);
    // Bezel bend: the bevel's width and the pull at the edge, in design units.
    let bezel = r.and_then(|r| r.bezel).filter(|b| b.depth > 0.);
    set1(
        "uBezel",
        &match bezel {
            Some(b) => [b.depth / unit, b.bend / unit, b.zoom.unwrap_or(1.).clamp(0.25, 8.), b.split.unwrap_or(0.).max(0.)],
            None => [0., 0., 1., 0.],
        },
    );
    set1("uBezelShine", &[bezel.map_or(0., |b| clamp01(b.shine.unwrap_or(0.)))]);
    set1("uCssPx", &[1. / unit]);
    set1("uSize", &[dev_w, dev_h]);
    set1("uUnit", &[unit * dpr]);
    set1("uDevicePx", &[1. / (unit * dpr)]);
    set1("uCenter", &[m.cx / unit, m.cy / unit]);
    set1("uHalf", &[(m.hx / unit).max(0.5), (m.hy / unit).max(0.5)]);
    let radius = (m.radius.min(m.hx - 0.5).min(m.hy - 0.5) / unit).max(0.);
    set1("uRadius", &[radius]);
    // (A bezel turns its way in round corners at least as round as it is wide.)
    let band = match r {
        Some(_) => match bezel {
            Some(b) => b.depth / unit,
            None => m.band.unwrap_or(0.),
        },
        None => 0.,
    };
    set1("uBand", &[band]);
    let field = |corner: f32| corner.max(band).min(((m.hx.min(m.hy) - 0.5) / unit).max(0.));
    set1("uFieldRadius", &[field(radius)]);
    // Each corner's own radius, where the lens gives one; the body's radius in all four otherwise.
    let [tl, tr, br, bl] = match m.corners {
        Some(c) => c.map(|corner| (corner.min(m.hx - 0.5).min(m.hy - 0.5) / unit).max(0.)),
        None => [radius; 4],
    };
    set1("uCorners", &[tl, tr, br, bl]);
    set1("uFieldCorners", &[field(tl), field(tr), field(br), field(bl)]);
    set1("uBodyX", &[m.body_x / unit]);
    let d = m.droplet.unwrap_or_default();
    set1("uDrop", &[d.x / unit, d.r / unit, d.k / unit]);
    let drop_count = m.droplets.len().min(4);
    set1("uDropCount", &[drop_count as f32]);
    for (i, dr) in m.droplets.iter().take(drop_count).enumerate() {
        set("uDrops", i, &[dr.x / unit, dr.y / unit, dr.r / unit, dr.k / unit]);
    }
    let mut set1 = |name: &'static str, v: &[f32]| set(name, 0, v);
    let blob = m.blob.as_ref();
    let b = blob.copied().unwrap_or_default();
    set1("uBlob", &[b.x / unit, b.y / unit, b.hx / unit, b.hy / unit]);
    set1("uBlobShape", &[b.r / unit, b.k / unit]);
    let neck = b.neck.unwrap_or_default();
    set1("uBlobNeck", &[neck.x / unit, neck.w / unit]);
    set1("uBlobFade", &[b.fade.map_or(0., |f| f.amount), b.fade.map_or(0.5, |f| f.reach)]);
    let mat = blob.and_then(|b| b.material);
    set1(
        "uBlobMat",
        &[
            clamp01(mat.map_or(0., |m| m.frost)),
            mat.map_or(0., |m| m.blur).max(0.) / unit,
            mat.map_or(1.6, |m| m.bend_curve).max(0.05),
            0.35 * mat.map_or(1., |m| m.bend_depth).max(0.05),
        ],
    );
    set1(
        "uBlobLine",
        &[
            mat.map_or(0., |m| m.border_width).max(0.) / unit,
            clamp01(mat.map_or(0., |m| m.border_alpha)),
            if mat.is_some() { 1. } else { 0. },
            clamp01(mat.and_then(|m| m.border_shade).unwrap_or(1.)),
        ],
    );
    // (Without a colour or a saturation of its own, the blob's glass has the body's.)
    let look = mat.and_then(|m| m.color).unwrap_or(m.color);
    let k = m.tune.unwrap_or_default();
    set1(
        "uBlobLook",
        &[look[0], look[1], look[2], mat.and_then(|m| m.saturation).or(k.saturation).unwrap_or(1.).max(0.)],
    );
    set1("uBevel", &[m.bevel.max(2.)]);
    set1("uRim", &[0.55 * m.strength * k.rim.unwrap_or(1.)]);
    set1("uCaustic", &[0.08 * m.strength * k.caustic.unwrap_or(1.)]);
    set1("uInner", &[0.1 * m.strength * k.inner.unwrap_or(1.)]);
    set1("uTopRefl", &[0.3 * m.strength * k.reflection.unwrap_or(1.)]);
    set1("uTopBase", &[0.02 * m.strength * k.reflection.unwrap_or(1.)]);
    set1("uRimWidth", &[k.rim_width.unwrap_or(1.).max(0.05)]);
    set1("uFresnel", &[0.02 * k.fresnel.unwrap_or(1.)]);
    // The band is as deep as a share of the glass's shorter half, and of its reach on glass taller than that.
    let reached = reached_of(m);
    let deep = (MIRROR.depth.max(0.01) * 1f32.max(m.hx.min(m.hy).min(if reached != 0. { reached } else { f32::INFINITY }))) / unit;
    set1("uMirror", &[clamp01(MIRROR.line) * mirror, MIRROR.band * mirror, deep, clamp01(MIRROR.dim)]);
    set1("uSoft", &[(MIRROR.soft.max(0.) * reached) / unit]);
    let shares = (MIRROR.near + MIRROR.mid + MIRROR.far).max(1e-3);
    set1("uSeen", &[MIRROR.near / shares, MIRROR.mid / shares, MIRROR.far / shares, MIRROR.gain.max(0.)]);
    // The far side of the rim light takes the surroundings' colour on clear glass only.
    set1("uBounce", &[MIRROR.bounce.max(0.), clamp01(MIRROR.tint) * clear]);
    set1("uFall", &[MIRROR.fall.max(0.05)]);
    set1("uUnder", &[MIRROR.under.max(0.), (MIRROR.under + 1e-3).max(MIRROR.under_full)]);
    set1("uBendCurve", &[k.bend_curve.unwrap_or(1.6).max(0.05)]);
    set1("uEdgeBand", &[0.35 * k.bend_depth.unwrap_or(1.).max(0.05)]);
    set1("uSaturation", &[k.saturation.unwrap_or(1.).max(0.)]);
    set1("uFrostEdge", &[k.frost_edge.unwrap_or(1.).max(0.05)]);
    set1("uShadow", &[m.shadow * m.strength]);
    set1("uShadowSoft", &[m.shadow_softness]);
    set1("uShadowOffset", &[m.shadow_offset]);
    set1("uShadowFlush", &[if m.shadow_flush { 1. } else { 0. }]);
    set1("uSurface", &m.surface);
    set1("uColor", &m.color);
    set1("uEdgeClear", &[m.edge_clear]);
    set1("uBorder", &m.border.unwrap_or(m.color));
    // Under an outline the border line is as much wider as the outline covers of it.
    let outlined = m.outline.filter(|o| o.alpha > 0.).map_or(0., |o| o.width.max(0.));
    set1("uBorderWidth", &[if m.border.is_some() { (m.border_width.unwrap_or(1.).max(0.) + outlined) / unit } else { 0. }]);
    let oc = m.outline.map_or(m.color, |o| o.color);
    set1("uOutline", &[oc[0], oc[1], oc[2], if outlined != 0. { clamp01(m.outline.map_or(0., |o| o.alpha)) } else { 0. }]);
    set1("uOutlineWidth", &[outlined / unit]);
    set1("uBorderAlpha", &[clamp01(m.border_alpha.unwrap_or(1.))]);
    let (aim, light_mix) = aim_of(m, f.pointer);
    set1("uLightDir", &[aim.cos(), aim.sin()]);
    set1("uLightMix", &[light_mix]);
    // (`m.glow ?? flashOf(v)`: natively the flash comes in on the lens.)
    let glow = m.glow;
    let g = glow.unwrap_or_default();
    set1("uGlow", &[g.x / unit, g.y / unit, g.r / unit, g.amount.max(0.)]);
    set1(
        "uGlowHalo",
        &[
            match g.halo {
                Some(h) if h.around == HaloAround::Blob && blob.is_some() => 2.,
                Some(_) => 1.,
                None => 0.,
            },
            clamp01(g.halo.map_or(0., |h| h.amount)),
        ],
    );
    set1("uGlowBlob", &[clamp01(g.blob.unwrap_or(1.))]);
    // Pointer light: the light of a press on this glass (natively it comes in on the lens).
    match m.lit.and_then(|lit| shine_of(&lit, m)) {
        Some(light) => set1("uLight", &[light[0] / unit, light[1] / unit, light[2] / unit, light[3]]),
        None => set1("uLight", &[0., 0., 1., 0.]),
    }
    // The glass it melts into (COHESION), as its shader takes them (see uNear in FRAGMENT).
    let count = if COHESION.on { m.near.len().min(4) } else { 0 };
    set1("uNearCount", &[count as f32]);
    if count > 0 {
        set1("uNearFade", &[COHESION.light_fade.max(0.01)]);
    }
    const NEAR_NAMES: [&str; 9] =
        ["uNear", "uNearShape", "uNearTint", "uNearLine", "uNearLook", "uNearShade", "uNearMirror", "uNearGlow", "uNearLight"];
    for (i, n) in m.near.iter().take(count).enumerate() {
        for (name, v) in NEAR_NAMES.iter().zip(n.values.iter()) {
            set(name, i, v);
        }
        set("uNearPair", i, &n.pair);
    }
}

/// native: the highest level of each picture (textureLod's mip levels) this frame reads, so that
/// no level above it is made: (the page under the canvas, the surroundings). Every reading's
/// level, as `uniforms` and FRAGMENT work it out, at most.
pub fn top_levels(m: &Lens, f: &Frame) -> (usize, usize) {
    let Some(r) = m.refraction else {
        // Tinted glass reads no page; nor does it mirror (mirror is 0 without refraction).
        return (0, 0);
    };
    let unit_px = m.unit * f.dpr;
    let k = m.tune.unwrap_or_default();
    let frost_edge = k.frost_edge.unwrap_or(1.).max(0.05);
    let blur_shift = (unit_px / 2.27).max(1e-3).log2();
    let blur = r.blur.unwrap_or(0.).max(0.);
    let mut top: f32 = 0.;
    let bezel = r.bezel.filter(|b| b.depth > 0.);
    let radial = r.radial.unwrap_or(0.) > 0.;
    if let Some(b) = bezel {
        // `wide`: as soft as the colours are read apart.
        let spread = b.bend.abs() * b.split.unwrap_or(0.).max(0.) * f.dpr;
        top = top.max((spread / 3.).max(1.).log2());
    } else if radial {
        // `frostedRadial`'s level, and the sharp bend's.
        let sigma = blur * frost_edge.max(1.) * f.dpr;
        if sigma > 0. {
            top = top.max((sigma * 0.8).log2() - 0.5);
        }
        top = top.max(blur_shift);
    } else {
        // `bent` (cohesion shares the design unit: a neighbour's may be a little larger).
        let melt = if m.near.is_empty() { 0. } else { 1. };
        top = top.max(r.blur_center.max(r.blur_edge) + blur_shift + melt);
    }
    // `frosted` at a deviation that is not the frost made beforehand: read from the levels.
    let mat = m.blob.and_then(|b| b.material);
    if blur > 0. && (frost_edge - 1.).abs() > 1e-6 {
        top = top.max((blur * frost_edge.max(1.) * f.dpr).log2() + 1.);
    }
    if let Some(mb) = mat.filter(|mb| mb.blur > 0.) {
        top = top.max((mb.blur * f.dpr).log2() + 1.);
    }
    // `around`: the surroundings, blurred over uSoft, in the picture's own texels.
    let around = if mirror_of(m) > 1e-3 && m.reflection.is_some() { (reached_of(m) * AROUND_SCALE).max(1.).log2() } else { 0. };
    let level = |l: f32| (l.ceil().max(0.) as usize).min(8);
    (level(top), level(around))
}

/// native: the web's picture of the surroundings, as `draw` sizes it: its box on the canvas
/// (CSS px from the canvas's top left) and its size in texels. None when the glass mirrors nothing.
pub fn around_picture(m: &Lens) -> Option<([f32; 4], (f32, f32))> {
    let clear = m.refraction.map_or(0., |r| clamp01((1. - r.frost) / 0.4));
    let mirror = m.strength * m.tune.and_then(|t| t.mirror).unwrap_or(1.).max(0.) * clear;
    let fl = if mirror > 1e-3 { m.reflection? } else { return None };
    let reach = (fl.height * MIRROR.reach).clamp(MIRROR.reach_min, MIRROR.reach_min.max(MIRROR.reach_max));
    let aw = ((m.width + 2. * reach) * AROUND_SCALE).ceil().max(2.);
    let ah = ((m.height + 2. * reach) * AROUND_SCALE).ceil().max(2.);
    Some(([-reach, -reach, aw / AROUND_SCALE, ah / AROUND_SCALE], (aw, ah)))
}

/// engine.ts `Melt`: a glass as COHESION measures it, on screen.
#[derive(Clone, Debug)]
pub struct Melt<'a> {
    pub m: &'a Lens,
    /// Screen px per canvas px, and the lens centre on screen (the canvas's own (cx, cy)).
    pub g: f32,
    pub sx: f32,
    pub sy: f32,
    /// The body on screen: centre, half size, corner radius and the radius its bend follows (px).
    pub x: f32,
    pub y: f32,
    pub hx: f32,
    pub hy: f32,
    pub r: f32,
    pub fr: f32,
    /// Its height at rest, and one of its design units, on screen (px).
    pub rest: f32,
    pub du: f32,
}

/// engine.ts `measure`. None for a lens too small to draw.
pub fn measure(m: &Lens) -> Option<Melt<'_>> {
    if m.width < 2. || m.height < 2. {
        return None;
    }
    let g = m.scale.filter(|s| *s > 0.).unwrap_or(1.);
    let radius = m.radius.min(m.hx - 0.5).min(m.hy - 0.5).max(0.);
    let band = if m.refraction.is_some() { m.band.unwrap_or(0.) * m.unit } else { 0. };
    Some(Melt {
        m,
        g,
        sx: m.screen_x,
        sy: m.screen_y,
        x: m.screen_x + m.body_x * g,
        y: m.screen_y,
        hx: m.hx.max(0.5 * m.unit) * g,
        hy: m.hy.max(0.5 * m.unit) * g,
        r: radius * g,
        fr: radius.max(band).min((m.hx.min(m.hy) - 0.5).max(0.)) * g,
        rest: DESIGN_HEIGHT * m.unit * g,
        du: m.unit * g,
    })
}

/// engine.ts `nearValues`: what glass `a` takes for its neighbour `b` (see uNear… in FRAGMENT), in
/// a's design units, at bridge softness `k` (screen px), the two `join`ed this much (0 = apart, 1 =
/// one body for the light). `b_over`: b's canvas lies over a's (b is later on the page). The
/// pointer aims b's cursor light (`aimOf(m)` on the web).
pub fn near_values(a: &Melt, b: &Melt, k: f32, join: f32, b_over: bool, pointer: Pointer) -> Near {
    let to = 1. / a.du;
    let m = b.m;
    let r = m.refraction.as_ref();
    let width = if m.border.is_some() { m.border_width.unwrap_or(1.).max(0.) } else { 0. };
    let line = m.border.unwrap_or(m.color);
    let shape_b = mirror_shape_of(m);
    let mine = mirror_of(a.m);
    // Its light of a press, where it is on screen.
    let glow = match m.glow {
        Some(glow) => [(b.sx + glow.x * b.g - a.sx) * to, (b.sy + glow.y * b.g - a.sy) * to, glow.r * b.g * to, glow.amount.max(0.)],
        None => [0., 0., 1., 0.],
    };
    let light = match m.lit.and_then(|lit| shine_of(&lit, m)) {
        Some(l) => [(b.sx + l[0] * b.g - a.sx) * to, (b.sy + l[1] * b.g - a.sy) * to, l[2] * b.g * to, l[3]],
        None => [0., 0., 1., 0.],
    };
    Near {
        values: [
            [(b.x - a.sx) * to, (b.y - a.sy) * to, b.hx * to, b.hy * to],
            [b.r * to, b.fr * to, (k * to).max(1e-3), m.bevel.max(2.) * b.du * to],
            [m.color[0], m.color[1], m.color[2], r.map_or(0., |r| clamp01(r.frost))],
            [line[0], line[1], line[2], if width > 0. { clamp01(m.border_alpha.unwrap_or(1.)) } else { 0. }],
            [r.map_or(0., |r| r.refract) * b.du * to, if r.is_some() { 1. } else { 0. }, width * b.g * to, aim_of(m, pointer).0],
            [m.shadow * m.strength, m.shadow_softness * b.du * to, m.shadow_offset * b.du * to, b.du * to],
            [shape_b.0 * b.g * to, shape_b.1 * b.g * to, shape_b.2 * b.g * to, if mine > 0. { mirror_of(m) / mine } else { 0. }],
            glow,
            light,
        ],
        // Glass later on the page is painted over glass before it.
        pair: [if b_over { 1. } else { 0. }, join],
    }
}

/// engine.ts `cohere`, for one set of buttons on screen, in page order (later ones are painted
/// over earlier ones): each one's neighbours, nearest first, four at most, as its lens takes them
/// (`Lens::near`). (The web also skips a button inside another's host; natively the caller leaves
/// such pairs out.)
pub fn cohere(lenses: &[&Lens], pointer: Pointer) -> Vec<Vec<Near>> {
    let pool: Vec<Option<Melt>> = lenses.iter().map(|m| measure(m)).collect();
    pool.iter()
        .enumerate()
        .map(|(ai, a)| {
            let Some(a) = a else { return Vec::new() };
            let mut found: Vec<(usize, f32, f32, f32)> = Vec::new();
            for (bi, b) in pool.iter().enumerate() {
                let Some(b) = b else { continue };
                if bi == ai {
                    continue;
                }
                let soft = cohesion_softness(a.rest.min(b.rest));
                if soft <= 0. {
                    continue;
                }
                let gap = ((b.x - a.x).abs() - a.hx - b.hx).max((b.y - a.y).abs() - a.hy - b.hy);
                // The bridge eases in as they near each other: none at `soft` apart, all of it at half that.
                let k = soft * (1. - smooth(0.5, 1., gap / soft));
                // Joined from the moment the bridge forms (half of `soft` apart), fully once it has some body
                // (a quarter of `soft` apart); for the light, by as much as COHESION.light lets it run on.
                if k > 0.05 {
                    found.push((bi, gap, k, (1. - smooth(soft / 4., soft / 2., gap)) * clamp01(COHESION.light)));
                }
            }
            found.sort_by(|p, q| p.1.total_cmp(&q.1));
            found
                .iter()
                .take(4)
                .map(|&(bi, _, k, join)| near_values(a, pool[bi].as_ref().unwrap(), k, join, bi > ai, pointer))
                .collect()
        })
        .collect()
}

// ------------------------------------------------------------ lenses the kit's components make

/// glass-layer.tsx PRESS_SCALE: how much a press swells a button; HOVER_GROW: how much a hover
/// grows its glass (× its height).
pub const PRESS_SCALE: f32 = 1.08;
pub const HOVER_GROW: f32 = 0.08;
/// glass-layer.tsx MAX_GROW_PX: a press or a hover swells the host by this many px each side at most.
pub const MAX_GROW_PX: f32 = 6.;

/// Where GlassLayer's springs have a button: `press` (0–1, SPRINGS.press), `hover` (growX,
/// growY: SPRINGS.hoverX / hoverY, 0–1) and `scale`, the host's own scale (its spring runs to
/// PRESS_SCALE pressed, HOVER_SCALE hovered: the component applies it to the element, with Freya's
/// `.scale()`, as the web writes the host's CSS `scale`). At rest: `ButtonPose::default()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonPose {
    pub press: f32,
    pub hover: (f32, f32),
    pub scale: f32,
}

impl Default for ButtonPose {
    fn default() -> Self {
        Self { press: 0., hover: (0., 0.), scale: 1. }
    }
}

impl ButtonPose {
    /// Held pressed (and so hovered) long enough for every spring to rest: the host at PRESS_SCALE
    /// (or as far as MAX_GROW_PX lets a host `w` wide swell).
    pub fn held(w: f32) -> Self {
        Self { press: 1., hover: (1., 1.), scale: PRESS_SCALE.min(1. + 2. * MAX_GROW_PX / w.max(1.)) }
    }
}

impl Lens {
    /// glass-layer.tsx's lens for a clear button `w` × `h` (CSS px, its layout size; GlassButton,
    /// Button Group…) in `pose`, with `tint` (cover, 0–1; GlassLayer's default 0.6) of `tint_color`
    /// over a page of colour `surface`. On a light page the tint is white, on a dark one black
    /// (`Lens::tint_for`). The canvas is placed as GlassLayer places it. Not here: a droplet, a pull,
    /// a lens's own optics (`GlassOptics`), and the light of a press (`glow`, `lit`: the caller's).
    pub fn button(w: f32, h: f32, pose: ButtonPose, tint: f32, tint_color: Rgb, surface: Rgb) -> Lens {
        // The host itself is scaled; the glass inside the canvas is divided by that scale.
        let p = pose.press.clamp(-0.12, 1.15);
        let s = pose.scale.max(0.5);
        let max_scale = 1. + (2. * MAX_GROW_PX) / w.max(1.);
        let k = lerp(1., PRESS_SCALE.min(max_scale), p) / s;
        let grow = (h * HOVER_GROW) / s;
        // The glass is shaded for this height: its own (no `restHeight`).
        let sh = h.max(1.);
        let hy = (h / 2.) * k + grow * pose.hover.1;
        let reach = (w / 2.) * k + grow * pose.hover.0;
        // A button also keeps room for its side of a bridge to glass it melts into (COHESION).
        let melt = (cohesion_softness(h) / 4.).ceil() + 3.;
        let softly = 34. * 1.5;
        let below = (22. * 1.6 + softly) / DESIGN_HEIGHT;
        let pad_x = 8f32.max((reach - w / 2. + 2.).ceil()).max(melt);
        let above = 10f32.max((hy - h / 2. + 2.).ceil()).max(melt);
        // Below the glass the canvas keeps room for its drop shadow.
        let pad_bottom = (sh * 0.8f32.max(below + 0.08) + 4.).round();
        let pc = clamp01(pose.press);
        let unit = sh / DESIGN_HEIGHT;
        Lens {
            // The canvas is placed against the padding box; the glass is measured on the border box.
            left: -pad_x,
            top: -above,
            width: w + 2. * pad_x,
            height: h + above + pad_bottom,
            unit,
            cx: pad_x + w / 2.,
            cy: above + h / 2.,
            hx: reach,
            hy,
            radius: 999.,
            bevel: lerp(DESIGN_HEIGHT * 0.42, 62., pc),
            shadow: 0.12 * lerp(0.55, 1., pc),
            shadow_softness: 34. * lerp(0.6, 1., pc),
            shadow_offset: 22. * lerp(0.5, 1., pc),
            strength: 1.,
            color: tint_color,
            surface,
            edge_clear: 0.2,
            cursor_light: true,
            pointer_light: Some(true),
            // What the rim of clear glass mirrors: the page around it.
            reflection: Some(Reflection { height: sh }),
            refraction: Some(Refraction {
                refract: lerp(44., 37., pc),
                magnify: 0.,
                dispersion: 0.12,
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: clamp01(tint),
                blur: Some(0.),
                blur_mix: None,
                radial: None,
                bezel: None,
            }),
            ..Lens::default()
        }
    }

    /// glass-layer.tsx's lens for tinted glass (`material="tinted"`): the host's own fill
    /// (`color`, already laid over the page) with light and shadow, and no bend.
    pub fn tinted_button(w: f32, h: f32, pose: ButtonPose, color: Rgb, surface: Rgb) -> Lens {
        Lens { color, refraction: None, reflection: None, ..Lens::button(w, h, pose, 0., color, surface) }
    }

    /// GlassLayer's clear tint colour on a page of colour `surface`: white on a light page, black on a dark one.
    pub fn tint_for(surface: Rgb) -> Rgb {
        if 0.2126 * surface[0] + 0.7152 * surface[1] + 0.0722 * surface[2] > 0.5 { [1., 1., 1.] } else { [0., 0., 0.] }
    }

    /// glass-card.tsx's lens (GlassLayer with CARD_OPTICS, at rest): a card `w` × `h` with corners
    /// of `radius` (28 by default), frosted `blur` px (3) under `tint` (0.85 of white on a light
    /// page; 0.62 of #282828 with a white line at 45% and a black outline at 17% on a dark one).
    pub fn card(w: f32, h: f32, radius: f32, tint: f32, blur: f32, surface: Rgb) -> Lens {
        let dark = Lens::tint_for(surface) == [0., 0., 0.];
        let unit = h.max(1.) / DESIGN_HEIGHT;
        let hy = h / 2.;
        let bevel = DESIGN_HEIGHT * 0.42;
        let pad_x = 8f32.max(2.);
        let above = 10f32.max((hy - h / 2. + 2.).ceil());
        // Glass that casts no shadow (a card: its shadow is CSS) needs no more room below than above.
        let pad_bottom = above;
        let rgb = |c: u32| [((c >> 16) & 255) as f32 / 255., ((c >> 8) & 255) as f32 / 255., (c & 255) as f32 / 255.];
        Lens {
            left: -pad_x,
            top: -above,
            width: w + 2. * pad_x,
            height: h + above + pad_bottom,
            unit,
            cx: pad_x + w / 2.,
            cy: above + h / 2.,
            hx: w / 2.,
            hy,
            radius,
            // Shading bands deeper than a square corner would meet in diagonal seams: the bevel
            // stays within the corner, and the bend keeps the depth it has on a pill.
            bevel: bevel.min((radius / unit) * 1.2),
            band: Some(bevel * 0.35 * 0.7),
            shadow: 0.,
            shadow_softness: 34. * 0.6,
            shadow_offset: 22. * 0.5,
            // The engine scales the shadow with the light too; CARD_OPTICS has no light.
            strength: 1e-4,
            tune: Some(Tune {
                bend_curve: Some(12.),
                bend_depth: Some(0.7),
                saturation: Some(1.5),
                frost_edge: Some(1.),
                ..Tune::default()
            }),
            color: if dark { rgb(0x282828) } else { [1., 1., 1.] },
            border: dark.then(|| [1., 1., 1.]),
            border_alpha: Some(if dark { 0.45 } else { 1. }),
            border_width: Some(0.95),
            outline: dark.then_some(Outline { color: [0., 0., 0.], alpha: 0.17, width: 0.1 }),
            surface,
            edge_clear: 0.2,
            cursor_light: false,
            pointer_light: Some(true),
            reflection: Some(Reflection { height: h }),
            refraction: Some(Refraction {
                refract: 44.,
                magnify: 0.,
                dispersion: 0.,
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: clamp01(tint),
                blur: Some(blur),
                blur_mix: Some(1.),
                radial: Some(0.065),
                bezel: None,
            }),
            ..Lens::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(m: &Lens, f: &Frame) -> std::collections::HashMap<(String, usize), Vec<f32>> {
        let mut out = std::collections::HashMap::new();
        uniforms(m, f, &mut |name, i, v| {
            out.insert((name.to_string(), i), v.to_vec());
        });
        out
    }

    fn close(a: &[f32], b: &[f32]) {
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-4 * y.abs().max(1.), "{a:?} vs {b:?}");
        }
    }

    const FRAME: Frame = Frame { dpr: 1., viewport: (1280., 800.), pointer: Pointer { x: 0., y: 0., mix: 0. } };

    /// A GlassButton (md: 120 × 48) at rest on a white page, worked out by hand from engine.ts
    /// `draw` and glass-layer.tsx.
    #[test]
    fn button_at_rest_matches_the_ts() {
        let m = Lens::button(120., 48., ButtonPose::default(), 0.6, [1., 1., 1.], [1., 1., 1.]);
        let u = packed(&m, &FRAME);
        let g = |n: &str| u[&(n.to_string(), 0)].clone();
        // unit = 48 / 120 = 0.4; the canvas keeps 8 px beside, 10 above, round(0.8 × 48 + 4) below.
        assert_eq!((m.left, m.top, m.width, m.height), (-8., -10., 136., 100.));
        close(&g("uUnit"), &[0.4]);
        close(&g("uSize"), &[136., 100.]);
        close(&g("uCenter"), &[68. / 0.4, 34. / 0.4]);
        close(&g("uHalf"), &[150., 60.]);
        // min(999, 60 − 0.5, 24 − 0.5) / 0.4
        close(&g("uRadius"), &[58.75]);
        close(&g("uBevel"), &[50.4]);
        close(&g("uRim"), &[0.55]);
        close(&g("uCaustic"), &[0.08]);
        close(&g("uInner"), &[0.1]);
        close(&g("uTopRefl"), &[0.3]);
        close(&g("uTopBase"), &[0.02]);
        close(&g("uFresnel"), &[0.02]);
        close(&g("uShadow"), &[0.066]);
        close(&g("uShadowSoft"), &[20.4]);
        close(&g("uShadowOffset"), &[11.]);
        close(&g("uRefract"), &[44.]);
        close(&g("uDisp"), &[0.12]);
        close(&g("uFrost"), &[0.6]);
        // log2(0.4 / 2.27)
        close(&g("uBlurShift"), &[-2.504_620_5]);
        // reach = clamp(48 × 0.55, 24, 96) = 26.4; deep = 0.58 × min(60, 24, 26.4) / 0.4
        close(&g("uReach"), &[66.]);
        close(&g("uSoft"), &[66.]);
        close(&g("uMirror"), &[1., 0.7, 34.8, 0.65]);
        close(&g("uSeen"), &[0.25, 0.35, 0.4, 1.8]);
        close(&g("uBounce"), &[0.6, 1.]);
        close(&g("uUnder"), &[0.08, 0.24]);
        // aw = ceil((136 + 52.8) × 0.5) = 95 → 190 px wide; ah = ceil((100 + 52.8) × 0.5) = 77 → 154.
        close(&g("uAroundBox"), &[-66., -66., 475., 385.]);
        close(&g("uAroundScale"), &[0.2]);
        // No pointer: the light comes from straight above.
        close(&g("uLightDir"), &[0., -1.]);
        close(&g("uLightMix"), &[0.]);
        close(&g("uLight"), &[0., 0., 1., 0.]);
        close(&g("uBorderWidth"), &[0.]);
        close(&g("uBendCurve"), &[1.6]);
        close(&g("uEdgeBand"), &[0.35]);
        close(&g("uBlobFade"), &[0., 0.5]);
        close(&g("uBlobMat"), &[0., 0., 1.6, 0.35]);
        close(&g("uNearCount"), &[0.]);
    }

    /// The light of a press on that button: LIGHT on a white page (strength 0.3), its radius
    /// 0.9 × 2 × 60 = 108 px; GLOW at reach 1.65 × 48.
    #[test]
    fn press_light_matches_the_ts() {
        let mut m = Lens::button(120., 48., ButtonPose { press: 1., ..ButtonPose::default() }, 0.6, [1., 1., 1.], [1., 1., 1.]);
        m.lit = Some(Lit { x: 10., y: -4., glow: 1., on_blob: false });
        m.glow = Some(LensGlow { x: 10., y: -4., r: 48. * GLOW.reach, amount: GLOW.amount, ..LensGlow::default() });
        let u = packed(&m, &FRAME);
        let hx = 60. * PRESS_SCALE;
        close(&u[&("uLight".into(), 0)], &[25., -10., 2. * 0.9 * hx / 0.4, 0.3]);
        close(&u[&("uGlow".into(), 0)], &[25., -10., 79.2 / 0.4, 3.55]);
        close(&u[&("uGlowBlob".into(), 0)], &[1.]);
        close(&u[&("uBevel".into(), 0)], &[62.]);
        close(&u[&("uRefract".into(), 0)], &[37.]);
        close(&u[&("uShadow".into(), 0)], &[0.12]);
    }

    /// GlassCard (176 × 176, 28 px corners) on a white page: CARD_OPTICS.
    #[test]
    fn card_matches_the_ts() {
        let m = Lens::card(176., 176., 28., 0.85, 3., [1., 1., 1.]);
        let u = packed(&m, &FRAME);
        let g = |n: &str| u[&(n.to_string(), 0)].clone();
        let unit = 176. / 120.;
        close(&g("uFrostBlur"), &[3. / unit]);
        close(&g("uRadial"), &[0.065 * 1280. / unit, 0.065 * 800. / unit]);
        close(&g("uEdgeBand"), &[0.35 * 0.7]);
        close(&g("uBendCurve"), &[12.]);
        close(&g("uSaturation"), &[1.5]);
        close(&g("uBand"), &[50.4 * 0.35 * 0.7]);
        close(&g("uBevel"), &[(28. / unit * 1.2f32).min(50.4)]);
        // Strength 1e-4 and a frost of 0.85: no light, no shadow, no mirror.
        close(&g("uRim"), &[0.55e-4]);
        close(&g("uShadow"), &[0.]);
        close(&g("uMirror"), &[0., 0., 0.58 * 88. / unit, 0.65]);
        close(&g("uReach"), &[0.]);
        close(&g("uFrostMix"), &[1.]);
    }

    #[test]
    fn two_buttons_side_by_side_melt() {
        let a = Lens { screen_x: 100., screen_y: 100., ..Lens::button(80., 40., ButtonPose::default(), 0.6, [1.; 3], [1.; 3]) };
        let b = Lens { screen_x: 182., screen_y: 100., ..a.clone() };
        let near = cohere(&[&a, &b], Pointer::default());
        assert_eq!(near[0].len(), 1);
        // A gap of 2 px against a softness of clamp(1.2 × 40, 2, 6) = 6: the bridge is full.
        let n = near[0][0];
        close(&n.values[0], &[82. / (40. / 120.), 0., 40. / (40. / 120.), 20. / (40. / 120.)]);
        close(&n.values[1][2..3], &[6. / (40. / 120.)]);
        assert_eq!(n.pair[0], 1.);
        assert_eq!(near[1][0].pair[0], 0.);
    }

    #[test]
    fn levels_follow_what_is_read() {
        let m = Lens::button(120., 48., ButtonPose::default(), 0.6, [1., 1., 1.], [1., 1., 1.]);
        // A clear button at 1 device px per CSS px: the bend reads level 0; the surroundings,
        // blurred over 26.4 px, at log2(26.4 × 0.5) of their own picture.
        assert_eq!(top_levels(&m, &FRAME), (0, 4));
        // Tinted glass reads no page.
        assert_eq!(top_levels(&Lens::tinted_button(120., 48., ButtonPose::default(), [0., 0.3, 1.], [1.; 3]), &FRAME), (0, 0));
    }
}
