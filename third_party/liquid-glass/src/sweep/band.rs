//! glass-sweep.ts, its band: what plays where there is no WebGL2, and for a turn tuned to be drawn
//! as glimm's own (`look: Band`, such as the site's theme switch). It is glimm's band (glimm.dev,
//! MIT, Noman Ijaz), the "Upgrade to Pro" demo captioned "Click button": a Gaussian crest,
//! exp(−d² × tight), whose ends trail its middle by `curve` of the screen, coloured by a cosine
//! palette read across a made-up slope of the crest (or four colours of your own: a front with a
//! wake), with a short wake and a faint halo; the old page held over the new one and cut to what is
//! still ahead of the band, on a polygon that follows the band's front (or run into the new page
//! over `soft` half-widths of the band, glimm's dissolve). The lean and the blow before it are the
//! wave's, to the number; after them a crest leaves the slide through the old page (`ripple`).
//! COPY THIS FILE VERBATIM. MIT — https://github.com/bilalgursen/liquid-glass
//!
//! Native port, what is not word for word and why:
//! - FRAGMENT is SkSL, drawn as a paint over the window in device px: `gl_FragCoord` is
//!   `fragCoord`, the window's pixel counted from the bottom as GL counts it, so every line that
//!   reads it is unchanged; `gl_FragColor` is returned.
//! - The old page and the lean are cut together (they are one picture natively, the old page's):
//!   on `ahead`'s polygon, or under the veil. The veil is worked out per pixel from `veilOf`'s
//!   formula (a SkSL mask over the layer) instead of a picture of it 4 px a row, stretched.
//! - `uBrightness` takes `brightness` (the web takes `dim` on a page whose `data-theme` is dark:
//!   natively nothing says so). `uHue` is drawn once per run of the app, as the web's per page.
//! - What the band comes out from under is shown through a hole (see the wave's note); its picture
//!   fading (`passed`) is the hole closing as the band leaves it.

use std::{
    cell::RefCell,
    f64::consts::PI,
    time::Instant,
};

use freya::prelude::*;
use skia_safe::{
    self as sk,
    Canvas,
    Image,
    RuntimeEffect,
    Surface,
};

use super::{
    GATHER,
    PageLean,
    Phase,
    Sinking,
    Sweep,
    SweepFrom,
    Uniforms,
    Want,
    clamp01,
    ease,
    land,
    ms,
    sink_to,
    without,
};

// (No backticks in here, not even in a comment: the web's is a template string.)
const FRAGMENT: &str = r#"
uniform float2 uRes;
uniform float uTime;
uniform float uProgress;    // 0..1 along the travel
uniform float uAlpha;
uniform float uTight;
uniform float2 uTravel;     // where the crest starts and ends, in screens from the side it leaves
uniform float uFrom;        // 0 top, 1 bottom, 2 left, 3 right, 4 a ring from uOrigin
uniform float2 uOrigin;     // where the ring opens, in pixels from the top left corner
uniform float uEdge;        // how far in from the edges its colour is left, in pixels (0: none)
uniform float uWake;        // how long the wake behind the front is, in pixels (0: a crest)
uniform float uLine;        // how thick the pale line at the front is, in pixels
uniform float uDots;        // how many specks of light the wake carries, 0..1
uniform float uDpr;
uniform float uLinger;      // how far past an edge the front is when its colour has gone, in screens
uniform float4 uUnder;      // what a ring comes out from under: its centre and half size, in pixels (no size: nothing)
uniform float uUnderR;      // its corner radius, in pixels
uniform float uUnderA;      // 0..1, how much of it is still kept clear of the band
uniform float uDusk;        // 0..1, how much the page away from uOrigin darkens (while it leans in)
uniform float uTones;       // how far the colours run across the band and along it
uniform float uStops;       // 1: four colours of its own, 0: the palette
uniform float3 uC0;
uniform float3 uC1;
uniform float3 uC2;
uniform float3 uC3;
uniform float uHue;
uniform float uBrightness;
uniform float uSwell;
uniform float uCurve;       // how far the ends trail the middle, in screen heights
uniform float uCenter;      // where the curve centres, 0..1 across
uniform float3 uPalA;
uniform float3 uPalB;
uniform float3 uPalC;
uniform float3 uPalD;

const float PI = 3.14159265359;

vec3 pal(float t) {
  if (uStops < 0.5) return uPalA + uPalB * cos(2.0 * PI * (uPalC * t + uPalD));
  // Four colours in a ring, each run into the next.
  float f = fract(t) * 4.0;
  float k = smoothstep(0.0, 1.0, fract(f));
  if (f < 1.0) return mix(uC0, uC1, k);
  if (f < 2.0) return mix(uC1, uC2, k);
  if (f < 3.0) return mix(uC2, uC3, k);
  return mix(uC3, uC0, k);
}

// The page under the band darkens a little while it leans in, least at the point it leans towards.
vec4 dusked(vec4 c, vec2 fragCoord) {
  if (uDusk <= 0.0) return c;
  vec2 at = vec2(fragCoord.x, uRes.y - fragCoord.y);
  float near = exp(-distance(at, uOrigin) / (0.45 * min(uRes.x, uRes.y)));
  return vec4(c.rgb, c.a + (1.0 - c.a) * uDusk * (1.0 - near));
}

half4 main(float2 xy) {
  vec2 fragCoord = vec2(xy.x, uRes.y - xy.y);
  vec2 uv = fragCoord.xy / uRes;
  vec2 s = vec2(uv.x, 1.0 - uv.y);   // from the top left corner
  // What a ring comes out from under is left clear: the band is drawn around it, not over it.
  float clear = 1.0;
  if (uUnder.z > 0.0) {
    vec2 q = abs(s * uRes - uUnder.xy) - uUnder.zw + uUnderR;
    float edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - uUnderR;
    clear = mix(1.0, smoothstep(-0.5 * uDpr, 0.5 * uDpr, edge), uUnderA);
  }
  float pos = uTravel.x + uProgress * (uTravel.y - uTravel.x);
  float cross = s.x;
  float unit = uRes.y;   // what d is measured in, in pixels
  float d;
  if (uFrom > 3.5) {
    // A ring: how far out from where it opened, in screen heights.
    d = distance(s * uRes, uOrigin) / uRes.y - pos;
  } else {
    // A band: away from the side it leaves, down the screen from the top.
    bool sideways = uFrom > 1.5;
    float axis = sideways ? s.x : s.y;
    if (sideways) cross = s.y;
    if (mod(uFrom, 2.0) > 0.5) axis = 1.0 - axis;
    float shape = sideways ? uRes.x / uRes.y : uRes.y / uRes.x;
    if (sideways) unit = uRes.x;

    // The ends trail the middle on a parabola.
    float c = (cross - uCenter) / 0.5;
    float cc = clamp(c, -1.0, 1.0);
    d = axis - pos + uCurve * cc * cc;
    // Measured square to the band, not along its travel: its slanted ends would come out thinner.
    // Past the end of the curve (a band centred on something near a side of the screen runs
    // straight from there on) the measure is let go over a quarter of the screen, not at once:
    // the band would change its width along a line.
    float bend = 2.0 * uCurve * cc / 0.5 * (1.0 - smoothstep(1.0, 1.5, abs(c))) * shape;
    d /= sqrt(1.0 + bend * bend);
  }
  if (uWake > 0.5 && uStops > 0.5) {
    // A front with a wake. From the front back: a pale line, the light colour, the vivid one,
    // then the deep one thinning out; ahead of it, a faint dark haze.
    float far = d * unit;
    vec2 at = s * uRes;
    float turn = uFrom > 3.5 ? atan(at.y - uOrigin.y, at.x - uOrigin.x) / (2.0 * PI) : cross;
    float uneven = 1.0 + uTones * (sin(turn * 2.0 * PI * 3.0 + uTime * 0.6) * 0.18 + sin(turn * 2.0 * PI * 7.0 - uTime * 0.4) * 0.08);
    float b = max(-far, 0.0) / (uWake * uneven);
    float a = max(far, 0.0) / (uWake * 0.3);
    vec3 wakeCol = b < 0.07 ? mix(uC3, uC2, b / 0.07) : b < 0.22 ? mix(uC2, uC1, (b - 0.07) / 0.15) : mix(uC1, uC0, clamp((b - 0.22) / 0.4, 0.0, 1.0));
    float wakeA = step(far, 0.0) * min(0.9 * exp(-b * 4.5) + 0.35 * (1.0 - smoothstep(0.35, 1.0, b)), 1.0);
    float hazeA = step(0.0, far) * 0.45 * exp(-a * a * 1.6);
    vec3 rgb = uC0 * 0.45 * hazeA + wakeCol * wakeA;
    float alpha = hazeA + wakeA;

    // Specks of light in the wake, each in a cell of its own, coming and going.
    vec2 cell = floor(at / (16.0 * uDpr));
    float h = fract(sin(dot(cell, vec2(127.1, 311.7))) * 43758.5453);
    vec2 spot = (cell + 0.2 + 0.6 * vec2(fract(h * 17.0), fract(h * 71.0))) * 16.0 * uDpr;
    float speck = step(1.0 - uDots * 0.35, h) * (1.0 - smoothstep(0.5 * uDpr, 1.5 * uDpr, distance(at, spot)));
    speck *= (0.5 + 0.5 * sin(uTime * 3.0 + h * 40.0)) * step(far, 0.0) * (1.0 - smoothstep(0.1, 1.0, b));
    rgb = rgb * (1.0 - speck) + vec3(speck);
    alpha = alpha * (1.0 - speck) + speck;

    // The colour it leaves on the edges of the screen: pale as it arrives, then vivid, then deep, then gone.
    float behindIt = max(-d, 0.0);
    float inset = min(min(at.x, uRes.x - at.x), min(at.y, uRes.y - at.y)) / max(uEdge, 1.0);
    float age = clamp(behindIt / uLinger, 0.0, 1.0);
    vec3 rimCol = age < 0.12 ? mix(uC3, uC2, age / 0.12) : age < 0.4 ? mix(uC2, uC1, (age - 0.12) / 0.28) : mix(uC1, uC0, (age - 0.4) / 0.6);
    rimCol = mix(rimCol, uC0, clamp(inset * 0.6, 0.0, 1.0));
    float rimA = exp(-inset * inset) * smoothstep(0.0, 0.04, behindIt) * (1.0 - smoothstep(0.55, 1.0, age)) * step(0.5, uEdge);
    rgb = rgb * (1.0 - rimA) + rimCol * rimA;
    alpha = alpha * (1.0 - rimA) + rimA;

    // The line at the front, over all of it.
    float line = 0.85 * exp(-far * far / (uLine * uLine));
    rgb = rgb * (1.0 - line) + mix(uC3, vec3(1.0), 0.6) * line;
    alpha = alpha * (1.0 - line) + line;

    float k = min(uAlpha, 1.0);
    return half4(dusked(vec4(rgb * uBrightness * k, alpha * k) * clear, fragCoord));
  }

  float band = exp(-d * d * uTight);

  // The slope of the crest, as if it stood up from the page: the colours turn with it.
  float slope = -2.0 * d * uTight * band;
  vec3 N = normalize(vec3(0.0, -slope * 0.18, 1.0));

  // A short, faint wake behind the crest, and a halo while it is mid-screen.
  float behind = max(-d, 0.0);
  float trail = smoothstep(0.0, 0.08, behind) * (1.0 - smoothstep(0.12, 0.65, behind)) * 0.10;
  float halo = exp(-d * d * 2.5) * 0.05 * 4.0 * uProgress * (1.0 - uProgress);
  // The colour it leaves on the edges of the screen, where it has passed.
  vec2 px = s * uRes;
  float inset = min(min(px.x, uRes.x - px.x), min(px.y, uRes.y - px.y)) / max(uEdge, 1.0);
  float rim = exp(-inset * inset) * smoothstep(0.0, 0.12, behind) * step(0.5, uEdge);
  float intensity = clamp(max(band, trail) + halo * (1.0 - band) + rim, 0.0, 1.0);

  float ripple = sin(cross * 12.0 + uv.y * 3.0 + uTime * 0.40) * 0.015;
  float t = N.y * 0.08 + uv.y * 0.90 + cross * 0.16 + ripple + uHue + uTime * 0.04;
  // Several tones at once: the colours run across the band, front to back, and drift along it.
  float along = uFrom > 3.5 ? atan(s.y * uRes.y - uOrigin.y, s.x * uRes.x - uOrigin.x) / (2.0 * PI) : cross;
  t += uTones * (d * 2.4 + sin(along * 2.0 * PI * 2.0 + uTime * 0.30) * 0.14 + sin(along * 2.0 * PI * 5.0 - uTime * 0.22) * 0.06);
  // Neighbouring hues run into one another instead of standing in lanes (less so with tones on: they would run into one).
  float near = mix(0.18, 0.05, clamp(uTones, 0.0, 1.0));
  vec3 col = (pal(t) * 0.50 + pal(t - near) * 0.25 + pal(t + near) * 0.25) * uBrightness;

  vec3 H = normalize(normalize(vec3(0.35, 0.55, 0.9)) + vec3(0.0, 0.0, 1.0));
  float fresnel = pow(1.0 - clamp(N.z, 0.0, 1.0), 3.0);
  float spec = pow(clamp(dot(N, H), 0.0, 1.0), 80.0);

  // Weaker as it comes on and as it leaves the screen.
  float entry = mix(0.2, 1.0, 4.0 * uProgress * (1.0 - uProgress));
  float bodyA = intensity * uAlpha * entry;
  float high = band * uAlpha * entry * uSwell;
  vec3 emit = (col * fresnel * 0.55 + vec3(spec) * 1.1) * high;
  return half4(dusked(vec4(col * bodyA + emit, min(bodyA + (fresnel * 0.4 + spec * 0.9) * high, 1.0)) * clear, fragCoord));
}
"#;

/// `veilOf` as a mask: clear behind the band's crest, whole ahead of it, and running from one to
/// the other over `zone` either side of the crest, along the band's own curve (its ends trail its
/// middle by `lag`). Worked out per pixel where the web draws a picture of it and moves it with the
/// band. Lengths in logical px; `a0` is where the veil's first row is along the travel.
const VEIL: &str = r#"
uniform float2 uSize;     // the window, logical px
uniform float uZone;
uniform float uLag;
uniform float uCrest;
uniform float uLength;
uniform float uCenter;
uniform float uSideways;
uniform float uFar;
uniform float uA0;
uniform float uScale;     // device px per logical px

half4 main(float2 xy) {
  vec2 p = xy / uScale;
  float along = uSideways > 0.5 ? uSize.x : uSize.y;
  float a = uSideways > 0.5 ? p.x : p.y;
  float across = (uSideways > 0.5 ? p.y : p.x) / (uSideways > 0.5 ? uSize.y : uSize.x);
  // Where the first row sits, from the side the band leaves (far: the rows run the other way).
  float j = uFar > 0.5 ? (along - uA0) - a : a - uA0;
  if (j < 0.0 || j > uLength) return half4(0.0);
  float cc = clamp((across - uCenter) / 0.5, -1.0, 1.0);
  float front = uCrest - uLag * cc * cc;
  float t = clamp((j - front + uZone) / (2.0 * uZone), 0.0, 1.0);
  return half4(t * t * (3.0 - 2.0 * t));
}
"#;

thread_local! {
    static EFFECT: RuntimeEffect = RuntimeEffect::make_for_shader(FRAGMENT, None).unwrap_or_else(|e| panic!("band shader: {e}"));
    static VEIL_EFFECT: RuntimeEffect = RuntimeEffect::make_for_shader(VEIL, None).unwrap_or_else(|e| panic!("veil shader: {e}"));
    /// The one band of the app: its hue and when it was made (`bandOf`).
    static BORN: RefCell<Option<(f64, Instant)>> = const { RefCell::new(None) };
    pub(super) static BAND: RefCell<Option<Band>> = const { RefCell::new(None) };
}

/// Makes the shaders ahead of the first band (`warmSweep`).
pub fn warm() {
    EFFECT.with(|_| ());
    VEIL_EFFECT.with(|_| ());
}

fn hex3(c: Color) -> [f32; 3] {
    [c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255.]
}

#[derive(Clone, Copy, Debug)]
struct Veil {
    zone: f64,
    lag: f64,
    length: f64,
    crest: f64,
    center: f64,
    sideways: bool,
    far: bool,
}

/// `veilOf`'s measures (it draws them; here they are kept for the mask).
fn veil_of(zone: f64, along: f64, lag: f64, center: f64, sideways: bool, far: bool) -> Veil {
    // CSS px to one of its rows, along the travel.
    let coarse = 4.;
    let crest = lag + zone;
    // (Past the ramp it is whole for a screen and a half: wherever the band is, it reaches the far side.)
    let rows = ((crest + zone + 1.5 * along) / coarse).ceil();
    Veil { zone, lag, length: rows * coarse, crest, center, sideways, far }
}

pub(super) struct Band {
    pub(super) id: u64,
    s: Sweep,
    keep: Option<Area>,
    keep_radius: f64,
    under: Option<Area>,
    over: bool,
    lean: Option<PageLean>,
    lean_from: f64,
    haze_from: f64,
    sink: Option<Sinking>,
    point: (f64, f64),
    w: f64,
    h: f64,
    from: SweepFrom,
    colors: Option<[Color; 4]>,
    ring: bool,
    sideways: bool,
    far: bool,
    waked: bool,
    linger: f64,
    travel: (f64, f64),
    center: f64,
    along: f64,
    veil: Option<Veil>,
    gone: f64,
    passed: [f64; 2],
    whole: bool,
    pub(super) phase: Phase,
    began: Instant,
    pub(super) ready_at: Instant,
    pub(super) snap_from: f64,
    run_at: Instant,
    ramp_from: f64,
    break_from: f64,
    /// gather, haze, progress, strength.
    pub(super) now: (f64, f64, f64, f64),
    pub(super) transition: bool,
    change: Option<Box<dyn FnOnce()>>,
    old: Option<Image>,
    want: Want,
    failed: bool,
    hue: f64,
    born: Instant,
    time: f64,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn start(
    id: u64,
    s: Sweep,
    at: super::SweepAt,
    from: SweepFrom,
    colors: Option<[Color; 4]>,
    lean: Option<PageLean>,
    lean_from: f64,
    haze_from: f64,
    sink: Option<Sinking>,
    change: Option<Box<dyn FnOnce()>>,
    w: f64,
    h: f64,
) -> Band {
    let (hue, born) = BORN.with(|b| {
        *b.borrow_mut().get_or_insert_with(|| {
            // (Math.random() × 0.4, once.)
            let n = Instant::now().elapsed().subsec_nanos() as f64 + std::process::id() as f64;
            (((n * 12.9898).sin() * 43758.5453).fract().abs() * 0.4, Instant::now())
        })
    });
    let point = at.at;
    // Where the band comes from. A band is measured along the side it crosses (top and bottom: the
    // screen's height, left and right: its width), a ring in screen heights out from the point.
    let ring = from == SweepFrom::Center;
    let sideways = from == SweepFrom::Left || from == SweepFrom::Right;
    let far = from == SweepFrom::Bottom || from == SweepFrom::Right;
    // How long the band is still seen behind its crest: until its edge is under a hundredth.
    let waked = s.wake > 0. && colors.is_some();
    // (With a wake it goes on until the colour on the last edge has gone: that colour ages by how far behind the front it is.)
    let linger = s.linger.max(0.2);
    let tail = if waked { linger } else { (4.6 / s.tight).sqrt().max(0.2) };
    // The farthest corner of the screen from the point, in screen heights.
    let reach = point.0.max(w - point.0).hypot(point.1.max(h - point.1)) / h;
    // The crest's travel: a band starts off the screen and goes on past the other side, its
    // trailing ends with it; a ring opens from nothing and goes on past the farthest corner.
    let travel = if ring { (0., reach + tail) } else { (-0.2, 1. + tail + s.curve) };
    let center = clamp01(if sideways { point.1 / h } else { point.0 / w });
    // The old page runs into the new one under the band (`soft`): this far either side of the
    // crest, in px. glimm's own: 1.2 half-widths of the band, a half-width being half the travel
    // over the root of `tight`. A band from a side only: a ring cuts.
    let along = if sideways { w } else { h };
    let zone = if ring { 0. } else { (s.soft.max(0.) * 0.5 * along) / s.tight.sqrt() };
    let veil = (zone > 0.).then(|| veil_of(zone, along, s.curve * along, center, sideways, far));
    // The band's front has left the screen from here on: nothing of the old page is left.
    let gone = ((if ring { reach } else { 1. + s.curve + zone / along }) - travel.0) / (travel.1 - travel.0);
    // A ring comes out from under what was pressed. That one is kept clear of the band until the
    // ring's front is well past it: from `passed[0]` to `passed[1]` of the travel, it goes.
    let over = ring && at.under.is_some();
    let farthest = at.under.filter(|_| over).map_or(0., |o| {
        let (l, t, r, b) = (o.min_x() as f64, o.min_y() as f64, o.max_x() as f64, o.max_y() as f64);
        (l - point.0)
            .hypot(t - point.1)
            .max((r - point.0).hypot(t - point.1))
            .max((l - point.0).hypot(b - point.1))
            .max((r - point.0).hypot(b - point.1))
    });
    let p0 = (farthest + 24.) / (travel.1 * h);
    let passed = [p0.clamp(0., 0.98), (p0 + 0.3 / travel.1).clamp(0., 0.98)];
    let now = Instant::now();
    Band {
        id,
        s,
        keep: at.keep,
        keep_radius: at.keep_radius,
        under: at.under,
        over,
        lean,
        lean_from,
        haze_from,
        sink,
        point,
        w,
        h,
        from,
        colors,
        ring,
        sideways,
        far,
        waked,
        linger,
        travel,
        center,
        along,
        veil,
        gone,
        passed,
        // The page goes all the way in while it waits (`hold` is no less than `strike`: glimm's
        // `anticipate`). Nothing is left for a blow, so the ring softens and the band comes up to
        // its strength with the lean itself, not with the blow.
        whole: s.hold >= s.strike,
        phase: Phase::Waiting,
        began: now,
        ready_at: now,
        snap_from: 0.,
        run_at: now,
        ramp_from: 1.,
        break_from: 1.,
        now: (lean_from, haze_from, 0., 0.),
        transition: false,
        change,
        old: None,
        want: Want::Nothing,
        failed: false,
        hue,
        born,
        time: 0.,
    }
}

pub(super) enum Step {
    Go,
    Finish,
}

impl Band {
    fn kept(&self, progress: f64) -> f64 {
        1. - ease(clamp01((progress - self.passed[0]) / (self.passed[1] - self.passed[0]).max(0.001)))
    }

    /// The old page goes, and the lean with it, however far in the page still is.
    pub(super) fn leave(&mut self) {
        self.transition = false;
        if let Some(lean) = self.lean.take() {
            lean.end();
        }
    }

    pub(super) fn lean(&self) -> Option<&PageLean> {
        self.lean.as_ref()
    }

    fn run(&mut self) {
        self.run_at = Instant::now();
        self.ramp_from = self.now.3;
        self.break_from = self.now.0;
        self.phase = Phase::Run;
    }

    /// The pages are swapped: the old page's picture is taken, then `change` turns the page under it.
    fn turn(&mut self) {
        self.phase = Phase::Turn;
        // The page under the lean is about to be another page: its picture stays as it is.
        if let Some(lean) = &self.lean {
            lean.still();
        }
        self.want = Want::Old;
        self.transition = true;
    }

    pub(super) fn step(&mut self, change: &mut Option<Box<dyn FnOnce()>>) -> Step {
        let s = self.s;
        let time = Instant::now();
        let (mut gather, mut haze, mut progress, mut strength) = self.now;
        // The crest that leaves the slide: how far out it is, as a share of the lean's field, and how strong.
        let mut crest = (0., 0.);
        match self.phase {
            Phase::Waiting | Phase::Snap => {
                // (Over the beat as well: the page must not stand still while the blow waits.)
                let pull = clamp01(ms(time - self.began) / (s.gather + s.beat));
                gather = self.lean_from + (s.hold - self.lean_from).max(0.) * ease(pull) * pull;
                haze = if self.whole { self.haze_from.max(gather.min(1.)) } else { self.haze_from };
                strength = (if self.whole { 1. } else { 0.55 }) * ease(pull);
                progress = s.peek * ease(pull);
                if self.phase == Phase::Snap {
                    // The blow: the rest of the way in to `strike`, in a share of `snap`.
                    let top = s.strike.max(self.snap_from);
                    let length = if top > 0. { s.snap * (1. - self.snap_from / top) } else { 0. };
                    let k = if length > 0. { clamp01(ms(time - self.ready_at) / length) } else { 1. };
                    gather = self.snap_from + (top - self.snap_from) * land(k);
                    haze = self.haze_from + (1. - self.haze_from) * ease(k);
                    strength = strength.max(ease(k));
                    if k >= 1. {
                        self.turn();
                    }
                }
            }
            Phase::Turn => {
                if self.failed {
                    return Step::Finish;
                }
                // The old page's picture is up: the page is turned under it, and the band runs.
                if self.want == Want::OldTaken {
                    *change = self.change.take();
                    self.want = Want::Nothing;
                    self.run();
                }
            }
            Phase::Run => {
                let since = ms(time - self.run_at);
                let k = clamp01(since / s.run);
                let go = (1. - since / s.release).max(0.).powi(2);
                gather = self.break_from * go;
                haze = self.break_from.min(1.) * go;
                // The blow lands: a crest leaves the slide as the page is let go, on a gather's own curves.
                let r = if s.ripple_run > 0. { clamp01(since / s.ripple_run) } else { 1. };
                crest = (
                    GATHER.peek + (1. - GATHER.peek) * (1. - (1. - r).powf(2.4)),
                    s.ripple * (1. - r).powf(1.2) * ease(clamp01(since / s.ramp)),
                );
                progress = s.peek + (1. - s.peek) * (1. - (1. - k).powf(2.4));
                // A crest fades all the way along; a front with a wake stays whole while it crosses, and goes at the end.
                strength = (if self.waked { 1. - ease(clamp01((k - 0.7) / 0.3)) } else { (1. - k).powf(1.2) })
                    * (self.ramp_from + (1. - self.ramp_from) * ease(clamp01(since / s.ramp)));
                // Nothing of the old page is left on the screen: the transition ends, and the lean with it.
                if self.transition && progress >= self.gone {
                    self.leave();
                }
                if k >= 1. {
                    return Step::Finish;
                }
            }
        }
        self.now = (gather, haze, progress, strength);
        if let Some(lean) = &self.lean {
            lean.lean(gather, Some(haze));
            lean.ripple(crest.0, crest.1);
        }
        sink_to(self.sink, gather);
        self.time = (time - self.born).as_secs_f64();
        Step::Go
    }

    /// What is still ahead of the band at `k` of its travel, as a polygon of the window (device px).
    fn ahead(&self, k: f64, sf: f32) -> sk::Path {
        let (w, h) = (self.w, self.h);
        let pos = self.travel.0 + (self.travel.1 - self.travel.0) * k;
        let mut points: Vec<(f64, f64)> = vec![];
        if self.ring {
            // The screen with a hole in it: its corners, then round the ring.
            for (x, y) in [(-0.02, -0.02), (1.02, -0.02), (1.02, 1.02), (-0.02, 1.02), (-0.02, -0.02)] {
                points.push((x * w, y * h));
            }
            for i in 0..=48 {
                let turn = (i as f64 / 48.) * PI * 2.;
                points.push((self.point.0 + turn.cos() * pos * h, self.point.1 + turn.sin() * pos * h));
            }
        } else {
            let place = |across: f64, along: f64| {
                let a = if self.far { 1. - along } else { along };
                if self.sideways { (a * w, across * h) } else { (across * w, a * h) }
            };
            for i in 0..=32 {
                let u = -0.02 + (1.04 * i as f64) / 32.;
                let cc = ((u - self.center) / 0.5).clamp(-1., 1.);
                points.push(place(u, pos - self.s.curve * cc * cc));
            }
            points.push(place(1.02, pos + 3.));
            points.push(place(-0.02, pos + 3.));
        }
        let points: Vec<sk::Point> = points.iter().map(|p| sk::Point::new(p.0 as f32 * sf, p.1 as f32 * sf)).collect();
        sk::Path::polygon(&points, true, if self.ring { sk::PathFillType::EvenOdd } else { sk::PathFillType::Winding }, None)
    }

    pub(super) fn paint(&mut self, canvas: &Canvas, surface: Option<&mut Surface>, sf: f32) {
        if self.want == Want::Old {
            match surface.map(|s| s.image_snapshot()) {
                Some(image) => {
                    let image = match self.keep {
                        Some(kept) => {
                            let r = (self.keep_radius as f32).min(kept.width() / 2.).min(kept.height() / 2.) * sf;
                            without(canvas, &image, sk::Rect::from_xywh(kept.min_x() * sf, kept.min_y() * sf, kept.width() * sf, kept.height() * sf), r)
                        }
                        None => image,
                    };
                    self.old = Some(image);
                    self.want = Want::OldTaken;
                }
                None => self.failed = true,
            }
        }
        let progress = clamp01(self.now.2);
        let saved = canvas.save();
        // What a ring comes out from under is a layer of its own, over the band: here, a hole, for
        // as long as the transition is up.
        if self.transition
            && self.over
            && let Some(kept) = self.keep
        {
            let r = (self.keep_radius as f32).min(kept.width() / 2.).min(kept.height() / 2.) * sf;
            let rect = sk::Rect::from_xywh(kept.min_x() * sf, kept.min_y() * sf, kept.width() * sf, kept.height() * sf);
            canvas.clip_rrect(sk::RRect::new_rect_xy(rect, r, r), sk::ClipOp::Difference, true);
        }
        if self.transition {
            // The old page and its lean, cut to what is still ahead of the band (or under its veil).
            let layer = canvas.save_layer(&sk::canvas::SaveLayerRec::default());
            match self.veil {
                Some(_) => {}
                None => {
                    canvas.clip_path(&self.ahead(if self.phase == Phase::Run { progress } else { 0. }, sf), sk::ClipOp::Intersect, true);
                }
            }
            if let Some(old) = &self.old {
                canvas.draw_image(old, (0, 0), None);
            }
            super::gather::draw(canvas, sf, None);
            if let Some(v) = self.veil.filter(|_| self.phase == Phase::Run || self.old.is_some()) {
                // Where the veil's first row is along the travel (px from the side the band leaves).
                let k = if self.phase == Phase::Run { progress } else { 0. };
                let a0 = (self.travel.0 + (self.travel.1 - self.travel.0) * k) * self.along - v.crest;
                VEIL_EFFECT.with(|effect| {
                    let mut u = Uniforms::new(effect);
                    u.f("uSize", &[self.w as f32, self.h as f32]);
                    u.f("uZone", &[v.zone as f32]);
                    u.f("uLag", &[v.lag as f32]);
                    u.f("uCrest", &[v.crest as f32]);
                    u.f("uLength", &[v.length as f32]);
                    u.f("uCenter", &[v.center as f32]);
                    u.f("uSideways", &[if v.sideways { 1. } else { 0. }]);
                    u.f("uFar", &[if v.far { 1. } else { 0. }]);
                    u.f("uA0", &[a0 as f32]);
                    u.f("uScale", &[sf]);
                    if let Some(shader) = u.shader(&[]) {
                        let mut paint = sk::Paint::default();
                        paint.set_shader(shader);
                        paint.set_blend_mode(sk::BlendMode::DstIn);
                        canvas.draw_paint(&paint);
                    }
                });
            }
            canvas.restore_to_count(layer);
        } else {
            super::gather::draw(canvas, sf, None);
        }
        self.draw_band(canvas, sf);
        canvas.restore_to_count(saved);
    }

    fn draw_band(&self, canvas: &Canvas, sf: f32) {
        let s = self.s;
        let (w, h) = (self.w as f32 * sf, self.h as f32 * sf);
        let (gather, _, progress, strength) = self.now;
        EFFECT.with(|effect| {
            let mut u = Uniforms::new(effect);
            u.f("uRes", &[w, h]);
            u.f("uTight", &[s.tight as f32]);
            u.f("uTravel", &[self.travel.0 as f32, self.travel.1 as f32]);
            u.f("uHue", &[self.hue as f32]);
            u.f("uBrightness", &[s.brightness as f32]);
            u.f("uSwell", &[s.swell as f32]);
            u.f("uCurve", &[s.curve as f32]);
            u.f("uCenter", &[self.center as f32]);
            let from = match self.from {
                SweepFrom::Top => 0.,
                SweepFrom::Bottom => 1.,
                SweepFrom::Left => 2.,
                SweepFrom::Right => 3.,
                SweepFrom::Center => 4.,
            };
            u.f("uFrom", &[from]);
            u.f("uOrigin", &[self.point.0 as f32 * sf, self.point.1 as f32 * sf]);
            u.f("uEdge", &[s.edge as f32 * sf]);
            u.f("uTones", &[s.tones as f32]);
            u.f("uWake", &[s.wake as f32 * sf]);
            u.f("uLine", &[s.line.max(0.5) as f32 * sf]);
            u.f("uDots", &[s.dots as f32]);
            u.f("uDpr", &[sf]);
            u.f("uLinger", &[self.linger as f32]);
            // What a ring comes out from under: where it is now (gone, it is kept clear where it was).
            match self.under.filter(|_| self.over) {
                Some(b) if b.width() > 0. => {
                    let corner = (b.width() / 2.).min(b.height() / 2.).min(self.keep_radius as f32);
                    u.f("uUnder", &[(b.min_x() + b.width() / 2.) * sf, (b.min_y() + b.height() / 2.) * sf, b.width() / 2. * sf, b.height() / 2. * sf]);
                    u.f("uUnderR", &[corner * sf]);
                }
                _ => {
                    u.f("uUnder", &[0., 0., 0., 0.]);
                    u.f("uUnderR", &[0.]);
                }
            }
            u.f("uStops", &[if self.colors.is_some() { 1. } else { 0. }]);
            let c = self.colors.unwrap_or([Color::BLACK; 4]);
            for (i, name) in ["uC0", "uC1", "uC2", "uC3"].iter().enumerate() {
                u.f(name, &hex3(c[i]));
            }
            let p = s.palette;
            u.f("uPalA", &p.a.map(|v| v as f32));
            u.f("uPalB", &p.b.map(|v| v as f32));
            u.f("uPalC", &p.c.map(|v| v as f32));
            u.f("uPalD", &p.d.map(|v| v as f32));
            u.f("uTime", &[self.time as f32]);
            u.f("uProgress", &[progress as f32]);
            u.f("uAlpha", &[(strength * s.alpha).clamp(0., 1.5) as f32]);
            u.f("uUnderA", &[if self.phase == Phase::Run { self.kept(progress) as f32 } else { 1. }]);
            u.f("uDusk", &[(clamp01(s.dusk) * clamp01(gather)) as f32]);
            if let Some(shader) = u.shader(&[]) {
                let mut paint = sk::Paint::default();
                paint.set_shader(shader);
                canvas.draw_rect(sk::Rect::from_wh(w, h), &paint);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_compile() {
        EFFECT.with(|e| assert!(e.find_uniform("uPalD").is_some()));
        VEIL_EFFECT.with(|e| assert!(e.find_uniform("uA0").is_some()));
    }

    #[test]
    fn veil_measures_are_the_ts_ones() {
        // soft 1.2 on a 800 px tall screen, tight 15: zone = 1.2 × 0.5 × 800 / √15
        let zone = 1.2 * 0.5 * 800. / 15f64.sqrt();
        let v = veil_of(zone, 800., 0.4 * 800., 0.5, false, false);
        assert!((v.crest - (320. + zone)).abs() < 1e-9);
        assert_eq!(v.length, ((v.crest + zone + 1200.) / 4.).ceil() * 4.);
    }
}

/// The band's shaders, for the engine's warm-up.
pub(crate) fn warm_gpu(draw: &mut dyn FnMut(&RuntimeEffect)) {
    EFFECT.with(|e| draw(e));
    VEIL_EFFECT.with(|e| draw(e));
}
