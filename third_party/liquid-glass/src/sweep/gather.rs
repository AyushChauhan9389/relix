// glass-gather — the page leans in towards a point, lets go, and a ripple runs out of it.
//
// What arrives on a page nobody pressed (a toast) is met by the page itself: for a third of a
// second the page around the place it lands is drawn in towards that place, softening in a ring
// around it; then it lets go, and one crest runs outwards and leaves the page flat again.
//
//   let stop = gather_page((x, y), GatherOptions::default());   // a point of the window, logical px
//   if let Some(stop) = stop { stop() }                         // the page is let go at once
//
// A page that is waiting on something it was asked for (a route that is loading) leans in for as
// long as that takes, and its caller keeps the time: `lean_page` is the lean alone, and the ripple
// only when its caller runs one.
//
// Ported from GlimmScope, the page effect of glimm (glimm.dev, MIT, Noman Ijaz). Taken from it,
// with its numbers:
//   · the gather: every point reads the page further out, `d × gather × 0.16 × e^(−dist / 0.45 span)`,
//     so what is around the point is drawn in towards it and the point itself stays where it is;
//   · the haze: a ring of blur around the point (16 readings on a golden-angle spiral, at the mip
//     level that fits their radius), none on the point itself;
//   · the ripple: a crest that pushes the page on by 22 px and a trough 2.6 widths behind it that
//     pulls it back by 8, a blur heaviest just behind the crest, and a hairline of colour either
//     side of it;
//   · the curves: the lean comes as ease(p) × p, it lets go as (1 − t / 220 ms)², the crest runs
//     as 1 − (1 − k)^2.4 and fades as (1 − k)^1.2.
// What is different, and why:
//   · glimm moves the page itself, drawn into a canvas by the browser (HTML-in-Canvas, Chrome 157
//     and later). This moves a picture of it. The picture is of the field alone and is taken once,
//     when the lean begins (again every 120 ms while the picture may be taken again);
//   · a picture of the page is not the page. So the field shows only where it moves the page by a
//     fifth of a pixel or more, and is clear everywhere else and before and after: the page under
//     it is never swapped for it;
//   · glimm's crest is a band that crosses a box with the new view behind it. Nothing changes
//     behind this one: it is a ring that leaves the point, and it carries no colour of its own
//     (glass in this kit draws no light of its own, and neither does what comes with it);
//   · the lean lasts 360 ms, not 620: a toast must not be kept waiting.
// It runs on the window's frames, drawn by `SweepLayer` over everything.
// COPY THIS FILE VERBATIM. MIT — https://github.com/bilalgursen/liquid-glass
//
// Native port (Freya/Skia), what is not word for word and why:
// - The picture is a snapshot of the window's own surface, taken as `SweepLayer` paints (so it is
//   everything under it, glass included), not `drawDom`; it is taken again every `RETAKE` ms
//   while not `still`, since Freya has no list of running animations to ask (`moving`), and an
//   icon that loads late is in the next one (`onStale`). Its pixel density is the window's.
// - `textureLod`: SkSL reads no mip level. The levels are made as a mip chain is (level n: 2^n
//   times smaller), each a Gaussian of sigma 2^(n−1) px of the picture (as much as a mip level's
//   box and its bilinear read blur), and a fractional level mixes the two either side, as
//   trilinear filtering does. Up to level 4.
// - `pow(x, 2.0)` of a negative `x` is undefined in GLSL: `sq(x)`.
// - `skip` (elements left out of the picture): Freya cannot paint the page without an element, so
//   `keep`'s place in the picture is filled with the column of page just beside it, stretched
//   across (`without`): the web's picture on a flat background. Other elements cannot be skipped.
// - Scroll and resize end it as on the web: `SweepLayer` reports a wheel and a new window size.

use std::{
    cell::RefCell,
    rc::Rc,
    time::Instant,
};

use freya::prelude::*;
use skia_safe::{
    self as sk,
    Canvas,
    Image,
    Path,
    RuntimeEffect,
    Surface,
};

use super::{
    Uniforms,
    blurred,
    scaled,
    without,
    clamp01,
    window_size,
};

/// The lean and the ripple. `span` is the length the field is measured by, in logical px (glimm: the
/// shorter side of its box): the lean is strongest 0.45 × span from the point and the field ends
/// `reach` × span from it, where the page is no longer moved. `in_` is how long the page leans in,
/// `release` how long it takes to let go, `run` how long the crest takes to reach the end of the
/// field (all ms). `peek` is where the crest starts, as a share of the reach, and `tight` how
/// narrow it is (its half-width is half the reach over the root of it).
/// How hard the page moves: `pull` is the share of its distance from the point a place is read
/// further out by, at the point itself, and `falloff` the share of the span over which that fades
/// to 1/e; `haze` is the blur of the ring around the point (a toast asks for a wider one of its
/// own, `haze` in the options), `crest` and `trough` how far the
/// ripple pushes the page on and pulls it back, `wake` the blur behind the crest and `split` how
/// far apart the colours are read at it (all px on a span of 600 or more, less on a shorter one).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gather {
    pub span: f64,
    pub reach: f64,
    pub in_: f64,
    pub release: f64,
    pub run: f64,
    pub ramp: f64,
    pub ring_in: f64,
    pub peek: f64,
    pub tight: f64,
    pub pull: f64,
    pub falloff: f64,
    pub haze: f64,
    pub crest: f64,
    pub trough: f64,
    pub wake: f64,
    pub split: f64,
}

pub const GATHER: Gather = Gather {
    span: 420.,
    reach: 1.15,
    in_: 360.,
    release: 220.,
    run: 1100.,
    ramp: 140.,
    ring_in: 120.,
    peek: 0.08,
    tight: 28.,
    pull: 0.16,
    falloff: 0.45,
    haze: 16.,
    crest: 22.,
    trough: 8.,
    wake: 14.,
    split: 2.,
};

/// A field with something in it that moves by itself is pictured again this often while the page
/// is held (ms), as often as glass reads a page again behind it.
const RETAKE: f64 = 120.;

const FRAGMENT: &str = r#"
uniform shader page0;
uniform shader page1;
uniform shader page2;
uniform shader page3;
uniform shader page4;
uniform float2 uRes;     // the field, logical px
uniform float  uDpr;
uniform float2 uO;       // the point, logical px from the field's top left
uniform float  uSpan;    // the length the lean is measured by, logical px
uniform float  uReach;   // where the field ends, logical px from the point
uniform float  uScale;   // 0..1, how hard the page moves, by the span
uniform float  uGather;  // 0..1, pull towards the point (a lean its caller drives: up to 2)
uniform float  uHaze;    // 0..1, how much the gather softens
uniform float  uFront;   // the crest, logical px from the point
uniform float  uWidth;   // crest half-width, logical px
uniform float  uRing;    // 0..1, ripple strength (fades as it travels)
uniform float2 uLean;    // the pull at the point, and the share of the span it fades over
uniform float4 uWave;    // the haze, the crest, the trough and the wake, logical px
uniform float  uSplit;   // how far apart the colours are read at the crest, logical px
uniform float4 uKeep;    // what is left as it is: its centre and its half size, logical px (no size: nothing is)
uniform float  uKeepR;   // its corner radius, logical px

float sq(float x) { return x * x; }

// (textureLod: the picture's levels are blurred copies of it, mixed as trilinear filtering mixes two levels.)
vec4 level(int n, vec2 at) {
  if (n <= 0) return vec4(page0.eval(at));
  if (n == 1) return vec4(page1.eval(at));
  if (n == 2) return vec4(page2.eval(at));
  if (n == 3) return vec4(page3.eval(at));
  return vec4(page4.eval(at));
}

vec4 page(vec2 p, float lod) {
  vec2 at = clamp(p / uRes, vec2(0.0), vec2(1.0)) * uRes;
  float l = clamp(lod, 0.0, 4.0);
  float f = floor(l);
  if (l - f <= 0.0) return level(int(f), at);
  return mix(level(int(f), at), level(int(f) + 1, at), l - f);
}

vec4 soft(vec2 p, float r) {
  if (r < 0.4) return page(p, 0.0);
  float lod = max(0.0, log2(r * uDpr / 5.0));
  vec4 acc = page(p, lod);
  for (int i = 1; i < 16; i++) {
    float fi = float(i);
    float a = fi * 2.39996;
    acc += page(p + vec2(cos(a), sin(a)) * sqrt(fi / 16.0) * r, lod);
  }
  return acc / 16.0;
}

half4 main(float2 xy) {
  vec2 px = xy;
  vec2 d = px - uO;
  float dist = length(d);
  vec2 dir = dist > 0.001 ? d / dist : vec2(0.0);
  // The field ends where nothing is moved any more: past it the page itself shows.
  float within = 1.0 - smoothstep(0.6 * uReach, uReach, dist);

  // Gather: read further out near the point, so the page there is drawn in towards it. The
  // softening rings it: the point is where something is about to stand, and the blur comes in around it.
  float near = exp(-dist / (uLean.y * uSpan));
  vec2 move = d * uGather * uLean.x * near;
  float blur = uHaze * uWave.x * uScale * near * near * smoothstep(48.0, 48.0 + 0.22 * uSpan, dist);

  // The crest pushes the page on as it passes and a weaker trough behind it pulls back, so the
  // surface ripples and springs flat. It runs out of the point, every way alike.
  float u = (dist - uFront) / uWidth;
  float crest = exp(-u * u);
  float trough = exp(-sq((u + 2.6) / 1.4));
  move -= dir * (crest * uWave.y - trough * uWave.z) * uRing * uScale;
  // Heaviest just behind the crest, easing out ahead of it and over a longer run behind.
  blur += uWave.w * uScale * uRing * exp(-sq((u * 0.5 + 0.2) / 0.9));

  move *= within;
  blur *= within;

  // The picture shows only where it differs from the page under it.
  float shown = smoothstep(0.2, 1.2, length(move) + blur);
  // What was pressed is left as it is, live: the page leans in around it.
  if (uKeep.z > 0.0) {
    vec2 q = abs(px - uKeep.xy) - uKeep.zw + uKeepR;
    shown *= smoothstep(-0.5, 0.5, length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - uKeepR);
  }
  // Where it does not show, the picture is not read at all.
  if (shown <= 0.0) {
    return half4(0.0);
  }

  vec2 sp = px + move;
  vec4 col = soft(sp, blur);

  // A hairline of colour either side of the crest, as soft as the page around it.
  float split = crest * uRing * uSplit * uScale * within;
  if (split > 0.3) {
    float lod = max(0.0, log2(blur * uDpr / 5.0));
    col.r = page(sp + dir * split, lod).r;
    col.b = page(sp - dir * split, lod).b;
  }

  return half4(col.rgb * shown, shown);
}
"#;

thread_local! {
    static EFFECT: RuntimeEffect =
        RuntimeEffect::make_for_shader(FRAGMENT, None).unwrap_or_else(|e| panic!("gather shader: {e}"));
    /// The gather that is on the page now.
    static RUNNING: RefCell<Option<Rc<RefCell<Run>>>> = const { RefCell::new(None) };
}

/// How far from the point a lean can show at all (px): 0 when it shows nowhere, `reach` when
/// that is not known to be less. The picture is drawn only where it moves the page by a fifth of
/// a pixel or more (`shown` in FRAGMENT), and without a ripple a place `dist` from the point is
/// moved by `dist × a × e^(−dist / l)` and softened by `b × e^(−2 dist / l)` at most, and not
/// softened at all within 48 px of the point (`a`: the gather times its pull, `b`: the haze in px,
/// `l`: the length the lean fades over). Both fall from `l` on, so past the distance where their
/// sum is under a fifth of a pixel nothing shows, and the GPU is not asked for it.
const SHOWS: f64 = 0.19;
pub fn shown_within(a: f64, b: f64, l: f64, reach: f64) -> f64 {
    let most = |dist: f64| dist * a * (-dist / l).exp() + b * ((-2. * dist) / l).exp();
    // Nowhere: the pull is strongest `l` from the point, the haze where it begins.
    if (a * l) / std::f64::consts::E + b * (-96. / l).exp() < SHOWS {
        return 0.;
    }
    if most(reach) >= SHOWS {
        return reach;
    }
    let mut lo = l.min(reach);
    if most(lo) < SHOWS {
        return lo;
    }
    let mut hi = reach;
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if most(mid) >= SHOWS {
            lo = mid
        } else {
            hi = mid
        }
    }
    hi
}

fn ease(t: f64) -> f64 {
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GatherOptions {
    /// The length the field is measured by, in logical px (default 420): the page leans most 0.45 × this from the point, and is left alone past 1.15 × this.
    pub span: Option<f64>,
    /// An element left as it is, live, with the page leaning in around it (its area, logical px): what was pressed. Follow it with [`follow_keep`].
    pub keep: Option<Area>,
    /// Its corner radius (px; it is held to half its shorter side).
    pub keep_radius: f64,
    /// A line of the window the field does not reach above (logical px from its top).
    pub above: Option<f64>,
    /// The blur of the ring around the point, in px (default `GATHER.haze`): a toast asks for a wider one.
    pub haze: Option<f64>,
}

/// Where the page is, one frame of it: how far in, how soft the ring around the point is, where the crest is (px from the point) and how strong.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Frame {
    gather: f64,
    haze: f64,
    front: f64,
    ring: f64,
}

/// What says where the page is `t` ms in.
enum Curve {
    /// `lean_page`: its caller's numbers.
    Lean { gather: f64, haze: f64, front: f64, ring: f64 },
    /// `gather_page`: how far in the page was when it was let go.
    Gather { top0: f64 },
}

/// The field over the page, for one run.
struct Run {
    point: (f64, f64),
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    span: f64,
    reach: f64,
    scale: f64,
    width: f64,
    haze_opt: f64,
    haze_px: f64,
    fades: f64,
    keep: Option<Area>,
    keep_radius: f64,
    from: f64,
    began: Instant,
    ended: bool,
    gather: f64,
    curve: Curve,
    fixed: bool,
    /// The picture: wanted (first, and again `RETAKE` ms apart), its levels once taken.
    want_take: bool,
    taken_at: Instant,
    levels: Option<[Image; 5]>,
    /// This frame, and how far out of the point it shows.
    frame: Option<Frame>,
    far: f64,
}

impl Run {
    fn frame(&mut self, t: f64, from: f64, reach: f64) -> Option<Frame> {
        match &mut self.curve {
            Curve::Lean { gather, haze, front, ring } => {
                Some(Frame { gather: *gather, haze: *haze, front: *front * reach, ring: *ring })
            }
            Curve::Gather { top0 } => {
                if t < GATHER.in_ {
                    let pull = t / GATHER.in_;
                    *top0 = from + (1. - from) * ease(pull) * pull;
                    return Some(Frame { gather: *top0, haze: *top0, front: 0., ring: 0. });
                }
                let since = t - GATHER.in_;
                let k = clamp01(since / GATHER.run);
                if k >= 1. {
                    return None;
                }
                let gather = *top0 * (1. - since / GATHER.release).max(0.).powi(2);
                let front = (GATHER.peek + (1. - GATHER.peek) * (1. - (1. - k).powf(2.4))) * reach;
                let ring = (1. - k).powf(1.2)
                    * ease(clamp01(since / GATHER.ramp))
                    * ease(clamp01(since / GATHER.ring_in));
                Some(Frame { gather, haze: gather, front, ring })
            }
        }
    }
}

fn end(run: &Rc<RefCell<Run>>) {
    {
        let mut r = run.borrow_mut();
        if r.ended {
            return;
        }
        r.ended = true;
    }
    RUNNING.with(|running| {
        let mut running = running.borrow_mut();
        if running.as_ref().is_some_and(|r| Rc::ptr_eq(r, run)) {
            *running = None;
        }
    });
    Platform::get().current_window().send(UserEvent::RequestRedraw);
}

/// Whether the page can be gathered here and now: a `SweepLayer` is there to draw it.
pub fn can_gather() -> bool {
    window_size().is_some()
}

/// The field over the page, for one run. One run at a time: a second one takes over from the
/// first. `None` when nothing was started.
fn play(point: (f64, f64), options: GatherOptions, curve: Curve) -> Option<Rc<RefCell<Run>>> {
    let (iw, ih) = window_size()?;
    let span = options.span.unwrap_or(GATHER.span).max(120.);
    let reach = span * GATHER.reach;
    // The field: as far as the page is moved, and no further than the window.
    let left = (point.0 - reach).floor().max(0.);
    let top = options.above.unwrap_or(0.).ceil().max(0.).max((point.1 - reach).floor());
    let right = iw.min((point.0 + reach).ceil());
    let bottom = ih.min((point.1 + reach).ceil());
    let w = right - left;
    let h = bottom - top;
    if w < 8. || h < 8. {
        return None;
    }

    // The page takes over from where the last gather had it.
    let last = RUNNING.with(|r| r.borrow().clone());
    let from = last.as_ref().map_or(0., |r| r.borrow().gather);
    if let Some(last) = last {
        end(&last);
    }

    let scale = (span / 600.).clamp(0.25, 1.);
    let width = (0.5 * reach) / GATHER.tight.sqrt();
    let haze_opt = options.haze.unwrap_or(GATHER.haze);
    let now = Instant::now();
    let run = Rc::new(RefCell::new(Run {
        point,
        left,
        top,
        right,
        bottom,
        span,
        reach,
        scale,
        width,
        haze_opt,
        haze_px: haze_opt * scale,
        fades: GATHER.falloff * span,
        keep: options.keep,
        keep_radius: options.keep_radius,
        from,
        began: now,
        ended: false,
        gather: from,
        curve,
        fixed: false,
        want_take: true,
        taken_at: now,
        levels: None,
        frame: None,
        far: 0.,
    }));
    RUNNING.with(|r| *r.borrow_mut() = Some(run.clone()));

    let ticker = RenderingTicker::get();
    let window = Platform::get().current_window();
    let driven = run.clone();
    spawn_in_window(async move {
        window.send(UserEvent::RequestRedraw);
        loop {
            ticker.tick().await;
            if !step(&driven) {
                break;
            }
            window.send(UserEvent::RequestRedraw);
        }
    });
    Some(run)
}

fn step(run: &Rc<RefCell<Run>>) -> bool {
    let mut r = run.borrow_mut();
    if r.ended {
        return false;
    }
    let now = Instant::now();
    // shortcut: retaken every RETAKE ms whatever moves (Freya lists no running animations), cheap as it is a GPU copy.
    if !r.fixed && (now - r.taken_at).as_secs_f64() * 1000. >= RETAKE {
        r.taken_at = now;
        r.want_take = true;
    }
    let t = (now - r.began).as_secs_f64() * 1000.;
    let (from, reach) = (r.from, r.reach);
    let Some(page) = r.frame(t, from, reach) else {
        drop(r);
        end(run);
        return false;
    };
    r.gather = page.gather;
    // How far out of the point this frame can show anything: all of the field while a ripple runs.
    r.far = if page.ring > 0. {
        reach
    } else {
        shown_within(page.gather.abs() * GATHER.pull, page.haze.abs() * r.haze_px, r.fades, reach)
    };
    r.frame = Some(page);
    true
}

/// Takes the field's picture when one is wanted: everything painted under the `SweepLayer` so far.
pub(crate) fn take(canvas: &Canvas, surface: Option<&mut Surface>, sf: f32) {
    let Some(run) = RUNNING.with(|r| r.borrow().clone()) else { return };
    let mut r = run.borrow_mut();
    if !r.want_take || r.fixed && r.levels.is_some() {
        return;
    }
    let Some(surface) = surface else { return };
    let bounds = sk::IRect::from_ltrb(
        (r.left as f32 * sf).round() as i32,
        (r.top as f32 * sf).round() as i32,
        (r.right as f32 * sf).round() as i32,
        (r.bottom as f32 * sf).round() as i32,
    );
    let Some(sharp) = surface.image_snapshot_with_bounds(bounds) else { return };
    // What is kept is left out of the picture (`skip`).
    let sharp = match r.keep {
        Some(kept) => {
            let rect = sk::Rect::from_xywh(
                kept.min_x() * sf - bounds.left as f32,
                kept.min_y() * sf - bounds.top as f32,
                kept.width() * sf,
                kept.height() * sf,
            );
            let radius = (r.keep_radius as f32).min(kept.width() / 2.).min(kept.height() / 2.) * sf;
            without(canvas, &sharp, rect, radius)
        }
        None => sharp,
    };
    // Level n: 2^n times smaller, as a mip level is, blurred as much as its box and its bilinear read blur.
    let level = |n: i32| blurred(canvas, &sharp, 2f32.powi(n - 1), 2f32.powi(n));
    if let (Some(l1), Some(l2), Some(l3), Some(l4)) = (level(1), level(2), level(3), level(4)) {
        r.levels = Some([sharp, l1, l2, l3, l4]);
        r.want_take = false;
    }
}

/// Draws the field, clipped to `clip` (device px) when given.
pub(crate) fn draw(canvas: &Canvas, sf: f32, clip: Option<&Path>) {
    let Some(run) = RUNNING.with(|r| r.borrow().clone()) else { return };
    let r = run.borrow();
    let (Some(page), Some(levels)) = (r.frame, r.levels.as_ref()) else { return };
    if r.far <= 0. {
        // Nothing of it shows.
        return;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let to_local = sk::Matrix::scale((1. / sf, 1. / sf));
    let names = ["page0", "page1", "page2", "page3", "page4"];
    let children: Vec<(&str, sk::Shader)> = levels
        .iter()
        .zip(names)
        .filter_map(|(image, name)| {
            image
                .to_shader(
                    (sk::TileMode::Clamp, sk::TileMode::Clamp),
                    sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None),
                    &scaled(&to_local, image, &levels[0]),
                )
                .map(|s| (name, s))
        })
        .collect();
    EFFECT.with(|effect| {
        let mut u = Uniforms::new(effect);
        u.f("uRes", &[w as f32, h as f32]);
        u.f("uDpr", &[sf]);
        u.f("uO", &[(r.point.0 - r.left) as f32, (r.point.1 - r.top) as f32]);
        u.f("uSpan", &[r.span as f32]);
        u.f("uReach", &[r.reach as f32]);
        u.f("uScale", &[r.scale as f32]);
        u.f("uWidth", &[r.width as f32]);
        u.f("uLean", &[GATHER.pull as f32, GATHER.falloff as f32]);
        u.f("uWave", &[r.haze_opt as f32, GATHER.crest as f32, GATHER.trough as f32, GATHER.wake as f32]);
        u.f("uSplit", &[GATHER.split as f32]);
        // What is left as it is, is followed for as long as the picture is taken.
        match r.keep {
            Some(kept) => {
                u.f(
                    "uKeep",
                    &[
                        (kept.min_x() as f64 + kept.width() as f64 / 2. - r.left) as f32,
                        (kept.min_y() as f64 + kept.height() as f64 / 2. - r.top) as f32,
                        kept.width() / 2.,
                        kept.height() / 2.,
                    ],
                );
                u.f("uKeepR", &[(kept.width() / 2.).min(kept.height() / 2.).min(r.keep_radius as f32)]);
            }
            None => {
                u.f("uKeep", &[0., 0., 0., 0.]);
                u.f("uKeepR", &[0.]);
            }
        }
        u.f("uGather", &[page.gather as f32]);
        u.f("uHaze", &[page.haze as f32]);
        u.f("uFront", &[page.front as f32]);
        u.f("uRing", &[page.ring as f32]);
        let Some(shader) = u.shader(&children) else { return };
        let mut paint = sk::Paint::default();
        paint.set_shader(shader);
        // Only as far as it shows (a px to spare): past that every pixel would come out empty.
        let (pw, ph) = ((w as f32 * sf).round(), (h as f32 * sf).round());
        let (ox, oy) = (((r.point.0 - r.left) as f32), ((r.point.1 - r.top) as f32));
        let far = r.far as f32;
        let x0 = ((ox - far - 1.) * sf).floor().max(0.);
        let x1 = ((ox + far + 1.) * sf).ceil().min(pw);
        let y0 = ((oy - far - 1.) * sf).floor().max(0.);
        let y1 = ((oy + far + 1.) * sf).ceil().min(ph);
        let saved = canvas.save();
        if let Some(clip) = clip {
            canvas.clip_path(clip, sk::ClipOp::Intersect, true);
        }
        canvas.translate(((r.left as f32 * sf).round(), (r.top as f32 * sf).round()));
        canvas.scale((sf, sf));
        canvas.draw_rect(sk::Rect::from_ltrb(x0 / sf, y0 / sf, x1 / sf, y1 / sf), &paint);
        canvas.restore_to_count(saved);
    });
}

/// The kept element has moved or changed size (a button whose label changed): the lean follows it.
pub(crate) fn follow_keep(area: Area) {
    if let Some(run) = RUNNING.with(|r| r.borrow().clone()) {
        let mut r = run.borrow_mut();
        if r.keep.is_some() && !r.fixed {
            r.keep = Some(area);
        }
    }
}

/// The picture is of the page where it was: a scroll ends it (once fixed, its caller ends it).
pub(crate) fn scrolled() {
    if let Some(run) = RUNNING.with(|r| r.borrow().clone()) {
        let fixed = run.borrow().fixed;
        if !fixed {
            end(&run);
        }
    }
}

/// A new window size ends it.
pub(crate) fn resized() {
    if let Some(run) = RUNNING.with(|r| r.borrow().clone()) {
        end(&run);
    }
}

/// Gathers the page towards a point of the window (logical px), then lets it go. One gather at a
/// time: a second one takes over from the first where the first had the page. Returns what ends
/// it at once, or `None` when nothing was started.
pub fn gather_page(point: (f64, f64), options: GatherOptions) -> Option<impl Fn()> {
    let run = play(point, options, Curve::Gather { top0: 1. })?;
    Some(move || end(&run))
}

/// What a lean makes the first time it is asked for, made ahead of it while nothing moves. Natively
/// that is the shader (the web also takes a picture and throws it away, to read fonts and icons).
/// Nothing happens while a gather is on the page.
pub fn warm_lean() {
    if RUNNING.with(|r| r.borrow().is_some()) {
        return;
    }
    EFFECT.with(|_| ());
}

/// The furthest a lean goes: twice the gather's own. Past 1 the page is drawn in harder than a gather draws it (a blow, before it is let go).
const DEEPEST: f64 = 2.;

/// The lean alone, for as long as its caller says and as far.
#[derive(Clone)]
pub struct PageLean(Rc<RefCell<Run>>);

impl PageLean {
    /// How far in the page is, and how soft the ring around the point is (0 to 1; as far as the
    /// page is in, when `None`). 1 is as far as a gather takes the page; up to 2 is further in still.
    pub fn lean(&self, to: f64, soft: Option<f64>) {
        if let Curve::Lean { gather, haze, .. } = &mut self.0.borrow_mut().curve {
            *gather = to.clamp(0., DEEPEST);
            *haze = clamp01(soft.unwrap_or(to));
        }
    }

    /// The crest of the ripple, on its caller's clock: how far out of the point it is, as a share
    /// of the field (0 to 1), and how strong (0: none; 1: a gather's own).
    pub fn ripple(&self, along: f64, strength: f64) {
        if let Curve::Lean { front, ring, .. } = &mut self.0.borrow_mut().curve {
            *front = clamp01(along);
            *ring = strength.clamp(0., DEEPEST);
        }
    }

    /// The picture is not taken again from here on: the page under it is about to change.
    pub fn still(&self) {
        self.0.borrow_mut().fixed = true;
    }

    /// The field is taken away at once.
    pub fn end(&self) {
        end(&self.0);
    }

    /// Still on the page (not ended by a scroll or a new size).
    pub fn is_connected(&self) -> bool {
        !self.0.borrow().ended
    }
}

/// The lean alone, for a page that waits on something it was asked for, where the caller keeps the
/// time. No ripple follows it unless its caller runs one (`ripple`). It starts flat, and ends on a
/// scroll or a new size as a gather does.
pub fn lean_page(point: (f64, f64), options: GatherOptions) -> Option<PageLean> {
    play(point, options, Curve::Lean { gather: 0., haze: 0., front: 0., ring: 0. }).map(PageLean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_compiles() {
        EFFECT.with(|e| assert_eq!(e.children().len(), 5));
    }

    #[test]
    fn shown_within_matches_the_ts() {
        // A flat page shows nowhere.
        assert_eq!(shown_within(0., 0., 189., 483.), 0.);
        // A full lean (gather 1: a = 0.16) on a span of 420 shows all the way out.
        let l = 0.45 * 420.;
        let reach = 420. * 1.15;
        let most = |d: f64| d * 0.16 * (-d / l).exp();
        assert!(most(reach) >= SHOWS);
        assert_eq!(shown_within(0.16, 0., l, reach), reach);
        // A slight one stops where the move falls under a fifth of a pixel.
        let a = 0.004;
        let far = shown_within(a, 0., l, reach);
        assert!(far > l && far < reach);
        assert!((far * a * (-far / l).exp() - SHOWS).abs() < 1e-3);
    }
}

/// The gather's shader, for the engine's warm-up (the GPU compiles a program the first time it draws it).
pub(crate) fn warm_gpu(draw: &mut dyn FnMut(&RuntimeEffect)) {
    EFFECT.with(|e| draw(e));
}
