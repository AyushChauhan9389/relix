// glass-wave-renderer — the WebGL2 renderer of the wave that Sweep turns a page behind: the lens, the progressive blur, the colour on the front and on the edges, the particles.
//
// Not ours: taken whole from Distortion Waves 0.1.0 by Jakub Antalik (libraries.dev/waves),
// github.com/Jakubantalik/Libraries.dev, packages/distortion-waves/src/renderer.ts. Changed: the formatting, and one option of ours, `release` (uRelease in the shader, marked there).
// It is driven by glass-sweep.ts (a page that turns behind the wave).
// COPY THIS FILE VERBATIM, this notice included.
//
// MIT License. Copyright (c) 2026 Jakub Antalik.
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
// associated documentation files (the "Software"), to deal in the Software without restriction,
// including without limitation the rights to use, copy, modify, merge, publish, distribute,
// sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions: The above copyright notice and this
// permission notice shall be included in all copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
// NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
// NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
// DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

//! Distortion waves — the renderer. The SwiftUI library's three shaders
//! (waveLens, waveBlurMask, waveBand in DistortionWaveShaders.metal) become one
//! pass here: each pixel works out the field once, samples the screen through
//! the lens with its progressive blur, and lays the colour on top. The dots are
//! a second, tiny pass.
//!
//! The screen's blurred copies are made only when it changes, so most frames
//! are a single draw over the window.
//!
//! Over a page (`alpha`): the pass lies over live content and only covers the
//! pixels the wave is changing — where the lens moves or blurs them, and where
//! the revealed screen shows. Everywhere else it stays clear, so the page
//! underneath is the real thing, sharp and interactive, and the colour is laid
//! straight over it.
//!
//! Native port (Freya/Skia), what is not word for word and why:
//! - WebGL2 programs become one SkSL runtime shader drawn as a paint; the screens are images
//!   (snapshots of the window) bound as child shaders. `textureLod(.., 0.0)` is `eval`.
//! - `gl_FragCoord` gives way to the shader's local coordinates, which the caller's matrix makes
//!   the wave's points (mirrored for a wave from the top or the right): `p` is them directly, so
//!   `uPx` is not needed. The dither reads the window's pixel, `fragCoord`, worked out from them
//!   (`sk_FragCoord` is not open to runtime shaders).
//! - SkSL cannot pass a sampler to a function, so `side` is written once per screen (`side0`,
//!   `side1`); it indexes a uniform array only with a loop index, so `paletteAt` finds its two
//!   colours in a loop; it has no array constructor, so `spectrum` is a function; it has no `min`
//!   of two ints, so `paletteAt` holds `i` with an `if`.
//! - `pow(x, 2.0)` of a negative `x` is undefined in GLSL; `sq(x)` is the square every driver that
//!   runs the kit returns for it.
//! - The blur passes (BLUR_FRAG, COPY_FRAG) are Skia's own Gaussian blur at the same sigma; the
//!   dot pass is Skia's antialiased circles (the same disc, one pixel of edge).

use skia_safe::{
    self as sk,
    Canvas,
    Image,
    Matrix,
    Paint,
    RuntimeEffect,
    Shader,
};

use super::{
    Uniforms,
    blurred,
    scaled,
    wave_model::{
        COVER_ZONE,
        Front,
        LUMPS,
        WaveStyle,
        oklab,
    },
};

const MAIN_FRAG: &str = r#"
uniform float2 uSize;
uniform float4 uDevice;  // the window's pixel of a point: scale x, y, then offset x, y
uniform float uF[19];
uniform shader uC0;
uniform shader uC1;
uniform shader uC2;
uniform shader uR0;
uniform shader uR1;
uniform shader uR2;
uniform int uContent;
uniform int uRevealed;
uniform int uLens;
uniform int uLive;
uniform int uSame;
uniform int uRound;
uniform float uFloor;
uniform float uRelease;
uniform float uAmplitude;
uniform float uLensWidth;
uniform float uAberration;
uniform float uBlur;
uniform float uBlurAhead;
uniform float uBlurBehind;
uniform float uNear;
uniform float3 uPal[9];
uniform int uPalCount;
uniform float3 uAhead;
uniform float3 uBehind;
uniform float uLead;
uniform float uTail;
uniform float uStrength;
uniform float uRimWidth;
uniform float uRimSoftness;
uniform float uCorner;
uniform float uUneven;
uniform float uPulse;
uniform float uHairW;
uniform float uHairO;
uniform float uHairWhite;
uniform float3 uLumps[LUMPS];

const float coverZone = COVER_ZONE;
const float PI = 3.14159265;

float sq(float x) { return x * x; }

struct Field { float d; vec2 n; vec2 q; vec2 raw; float g; };

float heldAt(vec2 p) {
  if (uF[16] <= 0.0) return 1.0;
  return smoothstep(uF[16] * 0.9, uF[16] * 1.8, length(p - vec2(uF[0], uF[1])));
}

Field fieldAt(vec2 p) {
  vec2 raw = p - vec2(uF[0], uF[1]);
  float cs = cos(uF[14]), sn = sin(uF[14]);
  vec2 q = vec2(cs * raw.x + sn * raw.y, -sn * raw.x + cs * raw.y);
  float spine = uF[2], radius = uF[3], squash = uF[4], time = uF[5], swell = uF[7];
  float mx = q.x * squash;
  vec2 v = vec2(max(abs(mx) - spine, 0.0), q.y);
  float l = max(length(v), 1e-3);
  vec2 grad = vec2(v.x * sign(q.x) * squash, v.y) / l;
  float g = max(length(grad), 1e-3);
  float bend;
  if (uF[15] > 0.5) {
    float a = atan(q.y, q.x);
    bend = 0.62 * sin(2.0 * a + time * 1.1) + 0.38 * sin(3.0 * a - time * 1.5 + 1.7);
  } else {
    float s = mx * 0.0058;
    bend = 0.62 * sin(s + time * 1.1) + 0.38 * sin(s * 2.1 - time * 1.5 + 1.7);
  }
  vec2 n = grad / g;
  Field o;
  o.d = (l - radius) / g + swell * bend;
  o.n = vec2(cs * n.x - sn * n.y, sn * n.x + cs * n.y);
  o.q = q;
  o.raw = raw;
  o.g = g;
  return o;
}

/* The progressive blur, as the stacked blurred copies: near over sharp, far
   over that, each taking over where the last ends. */
vec3 side0(vec2 s, float tn, float tf) {
  vec2 uv = clamp(s, vec2(0.5), uSize - 0.5) / uSize;
  vec3 col = vec3(uC0.eval(uv * uSize).rgb);
  if (tn > 0.0) col = mix(col, vec3(uC1.eval(uv * uSize).rgb), tn);
  if (tf > 0.0) col = mix(col, vec3(uC2.eval(uv * uSize).rgb), tf);
  return col;
}
vec3 side1(vec2 s, float tn, float tf) {
  vec2 uv = clamp(s, vec2(0.5), uSize - 0.5) / uSize;
  vec3 col = vec3(uR0.eval(uv * uSize).rgb);
  if (tn > 0.0) col = mix(col, vec3(uR1.eval(uv * uSize).rgb), tn);
  if (tf > 0.0) col = mix(col, vec3(uR2.eval(uv * uSize).rgb), tf);
  return col;
}

vec3 spectrum(int i) {
  if (i == 0) return vec3(0.571, 0.0, 0.0);
  if (i == 1) return vec3(0.343, 0.206, 0.0);
  if (i == 2) return vec3(0.086, 0.588, 0.086);
  if (i == 3) return vec3(0.0, 0.206, 0.343);
  return vec3(0.0, 0.0, 0.571);
}

vec3 lensed(int which, vec2 s, vec2 split, float tn, float tf) {
  if (dot(split, split) < 0.0625) {
    return which == 0 ? side0(s, tn, tf) : side1(s, tn, tf);
  }
  vec3 o = vec3(0.0);
  for (int i = 0; i < 5; i++) {
    float along = float(i) / 4.0 * 2.0 - 1.0;
    vec3 c = which == 0 ? side0(s + split * along, tn, tf) : side1(s + split * along, tn, tf);
    o += c * spectrum(i);
  }
  return o;
}

float continuousRectSDF(vec2 p, vec2 halfSize, float radius) {
  float a = min(radius * 1.528665, min(halfSize.x, halfSize.y));
  vec2 q = abs(p) - (halfSize - a);
  if (q.x <= 0.0 || q.y <= 0.0) return max(abs(p.x) - halfSize.x, abs(p.y) - halfSize.y);
  const float n = 3.26;
  vec2 u = q / a;
  float norm = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
  vec2 gg = pow(u / max(norm, 1e-4), vec2(n - 1.0));
  return (norm - 1.0) * a / max(length(gg), 1e-3);
}

/* The area's edge: the continuous corners of an iOS screen, or the circular
   ones CSS draws. */
float edgeSDF(vec2 p, vec2 halfSize, float radius) {
  if (uRound == 0) return continuousRectSDF(p, halfSize, radius);
  float r = min(radius, min(halfSize.x, halfSize.y));
  vec2 q = abs(p) - (halfSize - r);
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

vec2 perimeterAt(vec2 p, vec2 halfSize, float r) {
  float ex = max(halfSize.x - r, 0.0);
  float ey = max(halfSize.y - r, 0.0);
  float arc = 0.5 * PI * r;
  float P = 4.0 * (ex + ey + arc);
  float ax = abs(p.x), ay = abs(p.y);
  if (ax > ex && ay > ey) {
    vec2 v = p - vec2(sign(p.x) * ex, sign(p.y) * ey);
    float a = 0.0, base = 0.0;
    if (p.x >= 0.0 && p.y < 0.0) { a = atan(v.x, -v.y); base = ex; }
    else if (p.x >= 0.0) { a = atan(v.y, v.x); base = ex + arc + 2.0 * ey; }
    else if (p.y >= 0.0) { a = atan(-v.x, v.y); base = 3.0 * ex + 2.0 * arc + 2.0 * ey; }
    else { a = atan(-v.y, -v.x); base = 3.0 * ex + 3.0 * arc + 4.0 * ey; }
    return vec2(base + r * clamp(a, 0.0, 0.5 * PI), P);
  }
  bool sideHit = ax > ex ? true : (ay > ey ? false : (halfSize.x - ax) < (halfSize.y - ay));
  if (sideHit) return vec2(p.x >= 0.0 ? ex + arc + (p.y + ey) : 3.0 * ex + 3.0 * arc + 2.0 * ey + (ey - p.y), P);
  return vec2(p.y < 0.0 ? (p.x >= 0.0 ? p.x : P + p.x) : ex + 2.0 * arc + 2.0 * ey + (ex - p.x), P);
}

float rimThickness(float s, float P) {
  float t = 0.08;
  for (int i = 0; i < LUMPS; i++) {
    float ds = s - uLumps[i].x;
    ds -= P * floor(ds / P + 0.5);
    float k = ds / uLumps[i].y;
    t += uLumps[i].z * exp(-k * k);
  }
  return t / 1.0498;
}

float dither(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))) - 0.5; }

vec3 paletteAt(float u) {
  float x = fract(u) * float(uPalCount);
  int i = int(x);
  if (i > uPalCount - 1) i = uPalCount - 1;
  int j = i + 1 == uPalCount ? 0 : i + 1;
  float m = fract(x);
  m = m * m * (3.0 - 2.0 * m);
  vec3 a = uPal[0];
  vec3 b = uPal[0];
  for (int k = 0; k < 9; k++) {
    if (k == i) a = uPal[k];
    if (k == j) b = uPal[k];
  }
  return mix(a, b, m);
}

vec3 oklabToSRGB(vec3 c) {
  float l = c.x + 0.3963377774 * c.y + 0.2158037573 * c.z;
  float m = c.x - 0.1055613458 * c.y - 0.0638541728 * c.z;
  float s = c.x - 0.0894841775 * c.y - 1.2914855480 * c.z;
  l = l * l * l; m = m * m * m; s = s * s * s;
  vec3 lin = clamp(vec3(
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
  ), 0.0, 1.0);
  return mix(12.92 * lin, 1.055 * pow(lin, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), lin));
}

half4 main(float2 xy) {
  vec2 p = xy;
  vec2 fragCoord = xy * uDevice.xy + uDevice.zw;

  if (uLive == 0) {
    return half4(uRevealed == 1 ? vec3(uR0.eval(p).rgb) : vec3(uC0.eval(p).rgb), 1.0);
  }

  Field w = fieldAt(p);
  float energy = uF[6], gravity = uF[10];
  float held = heldAt(p);

  // ─── The two screens, through the swell (waveLens) ───
  vec2 s = p;
  vec2 split = vec2(0.0);
  if (uLens == 1) {
    float u = w.d / (uLensWidth * (w.d > 0.0 ? 0.85 : 1.5));
    float lift = exp(-u * u);
    float r = max(length(w.raw), 1.0);
    vec2 swollen = w.n * energy * uAmplitude * lift * held;
    vec2 inward = w.raw / r;
    s = p - swollen + inward * gravity * exp(-r / 900.0) * held;
    split = (swollen - inward * gravity * exp(-r / 240.0) * held) * uAberration;
  }
  // The progressive blur, read where the pixel is (waveBlurMask).
  float bu = w.d / (w.d > 0.0 ? uBlurAhead : uBlurBehind);
  float radius = energy * uBlur * exp(-bu * bu) * held;
  float tn = clamp(radius / max(uNear, 1e-3), 0.0, 1.0);
  tn = tn * tn * (3.0 - 2.0 * tn);
  float tf = clamp((radius - uNear) / max(uBlur - uNear, 1e-3), 0.0, 1.0);
  tf = tf * tf * (3.0 - 2.0 * tf);

  float cover = 1.0;
  if (uContent == 1 && uF[17] > 0.5) cover = smoothstep(-coverZone, coverZone, w.d);
  if (uContent == 0) cover = 0.0;

  // How much of this pixel the canvas owns. All of it when opaque; over a
  // page, only what the wave changes: where the lens moves, splits or blurs
  // the screen, and where the revealed screen has taken over from the
  // content the page is still showing. Each reaches 1 well before its
  // effect can be seen, so the hand-over to the page has no seam.
  float own = uFloor;
  if (own < 1.0) {
    float moved = max(smoothstep(0.03, 0.4, length(s - p)), smoothstep(0.03, 0.4, length(split)));
    own = max(own, max(moved, smoothstep(0.0, 0.6, radius)));
    // (Ours, for a whole page: behind the front the page itself is the revealed screen already, so
    // the canvas lets go of it uRelease points behind the front. 0: it keeps all of it, as the package does.)
    float kept = uRelease > 0.0 ? smoothstep(-uRelease - 40.0, -uRelease, w.d) : 1.0;
    if (uSame == 0 && uContent == 1) own = max(own, (1.0 - smoothstep(0.9, 1.0, cover)) * kept);
  }

  vec3 col = vec3(0.0);
  if (own > 0.0) {
    if (uSame == 1) {
      col = lensed(0, s, split, tn, tf);
    } else {
      bool showRevealed = uRevealed == 1 && w.d <= coverZone + 6.0 && cover < 1.0;
      if (showRevealed) col = lensed(1, s, split, tn, tf);
      if (cover > 0.0) col = mix(col, lensed(0, s, split, tn, tf), cover);
    }
  }

  // ─── The colour (waveBand) ───
  float d = w.d, time = uF[5], glow = uF[11], rim = uF[13];
  vec2 c = p - uSize * 0.5;
  float inset = max(-edgeSDF(c, uSize * 0.5, uCorner), 0.0);
  bool nearEdge = rim > 0.0 && inset < max(uRimWidth * 2.2 * (1.0 + 1.9 * uUneven), uHairW * 0.5 + 0.75);
  if (glow <= 0.0 && !nearEdge) {
    return half4((col + dither(fragCoord) / 255.0) * own, own);
  }
  bool ring = uF[15] > 0.5;
  float turn = atan(w.q.y, w.q.x);
  float along = w.q.x * 0.0068;
  float lobes = ring
    ? 0.5 + 0.5 * sin(2.0 * turn + time * 1.4) * cos(turn - time * 0.7 + 1.2)
    : 0.5 + 0.5 * sin(along * 1.3 + time * 1.4) * cos(along * 0.6 - time * 0.7 + 1.2);
  float bandA = 0.0;
  if (glow > 0.0 && d < uLead) {
    if (d >= 0.0) {
      float k = 1.0 - d / uLead;
      bandA = k * k * k * (k * (k * 6.0 - 15.0) + 10.0);
    } else {
      bandA = pow(1.0 - clamp(-d / (uTail * mix(0.6, 1.3, lobes)), 0.0, 1.0), 2.3);
    }
    bandA *= glow * uStrength * mix(0.6, 1.0, exp(-inset / 140.0)) * held;
  }
  float aroundA = atan(c.y / uSize.y, c.x / uSize.x);
  float rimA = 0.0;
  float hairA = 0.0;
  float shimmer = 0.5;
  if (nearEdge) {
    vec2 edge = perimeterAt(c, uSize * 0.5, uCorner);
    float thickness = 1.0;
    if (uUneven > 0.0) thickness = max(1.0 + (rimThickness(edge.x, edge.y) - 1.0) * uUneven, 0.04);
    float hk = inset / (uRimWidth * thickness);
    float hug = exp(-hk * hk);
    float reached = 1.0 - smoothstep(-uLead * 0.7, uLead * 0.5, d);
    float kept = smoothstep(-uRimSoftness, uRimSoftness, d + (uF[3] - uF[12]) / w.g);
    shimmer = 0.5 + 0.5 * sin(time * 3.4 - edge.x / edge.y * 4.0 * PI);
    rimA = hug * reached * kept * rim * mix(1.0, 0.7 + 0.3 * shimmer, uPulse);
    if (uHairW > 0.0) {
      float line = 1.0 - smoothstep(uHairW * 0.5, uHairW * 0.5 + 0.75, inset);
      float hairKept = smoothstep(-uRimSoftness, uRimSoftness, d + (uF[3] - uF[18]) / w.g);
      hairA = line * reached * hairKept * rim * uHairO
        * mix(0.5, 1.0, smoothstep(0.1, 1.5, thickness))
        * mix(1.0, 0.55 + 0.45 * shimmer, uPulse);
    }
  }
  float a = 1.0 - (1.0 - bandA) * (1.0 - rimA);
  float total = 1.0 - (1.0 - a) * (1.0 - hairA);
  if (total <= 0.0005) {
    return half4((col + dither(fragCoord) / 255.0) * own, own);
  }
  float flow = 0.62 + (ring ? turn / (2.0 * PI) : along * 0.2) + time * 0.13 + d * 0.0015 + (ring ? 0.0 : 0.05 * sin(w.q.y * 0.009 + time));
  vec3 lab = paletteAt(flow);
  lab = mix(lab, uAhead, 0.5 * exp(-sq((d - 30.0) / 50.0)));
  lab = mix(lab, uBehind, 0.5 * exp(-sq((d + 84.0) / 72.0)));
  lab.yz *= 1.22;
  lab = mix(lab, vec3(0.99, 0.0, 0.0), 0.7 * exp(-sq((d + 8.0) / 26.0)));
  vec3 rimLab = paletteAt(aroundA / (2.0 * PI) + time * (0.12 + 0.25 * uPulse) + inset * 0.0012);
  rimLab.yz *= 1.1;
  lab = mix(lab, rimLab, rimA / (rimA + bandA + 1e-4));
  vec3 rgb = oklabToSRGB(lab);
  if (hairA > 0.0) {
    vec3 hair = mix(oklabToSRGB(rimLab), vec3(1.0), uHairWhite * (0.5 + 0.5 * shimmer));
    rgb = (rgb * a * (1.0 - hairA) + hair * hairA) / total;
  }
  float noise = dither(fragCoord) * 2.0 / 255.0;
  // The colour over the screens, as the band view over the transition —
  // premultiplied, so it lies as well over the page where the canvas is clear.
  float over = clamp(total + noise, 0.0, 1.0);
  return half4(col * own * (1.0 - over) + clamp(rgb + noise, 0.0, 1.0) * over, 1.0 - (1.0 - own) * (1.0 - over));
}
"#;

thread_local! {
    static MAIN: RuntimeEffect = {
        let src = MAIN_FRAG
            .replace("uLumps[LUMPS]", &format!("uLumps[{LUMPS}]"))
            .replace("i < LUMPS", &format!("i < {LUMPS}"))
            .replace("= COVER_ZONE;", &format!("= {COVER_ZONE:.1};"));
        RuntimeEffect::make_for_shader(src, None).unwrap_or_else(|e| panic!("wave shader: {e}"))
    };
}

/// Makes the shader ahead of the first wave (`warmSweep`).
pub fn warm() {
    MAIN.with(|_| ());
}

/// The wave's shader, for the engine's warm-up (the GPU compiles a program the first time it draws it).
pub(crate) fn warm_gpu(draw: &mut dyn FnMut(&RuntimeEffect)) {
    MAIN.with(|e| draw(e));
}

/// One screen: sharp, and its near and far blurred copies, and where its pixels are in points.
struct Screen {
    sharp: Image,
    near: Image,
    far: Image,
    /// From the picture's pixels to the wave's points (the web takes the picture already mirrored).
    to_pt: Matrix,
}

/// Which of the two screens a picture is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScreenSlot {
    Content,
    Revealed,
}

/// A frame's dots: x, y and, packed in the third, opacity (fraction) and size in pt (integer part / 10).
#[derive(Default, Clone, Debug)]
pub struct DotBuffer {
    pub data: Vec<[f32; 3]>,
    pub count: usize,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct FrameOptions {
    /// The least share of every pixel the canvas owns, 0–1. At 1 the canvas is
    /// the whole picture; at 0 it covers only what the wave changes. Defaults
    /// to 1 for an opaque renderer and 0 for one over a page.
    pub floor: Option<f64>,
    /// Scales the lens and the blur, 0–1 — to ease them in when a screen
    /// arrives after the wave has started. Default 1.
    pub gain: Option<f64>,
    /// Circular corners, as CSS draws them, rather than an iOS screen's
    /// continuous ones. Default false.
    pub round: bool,
    /// One screen on both sides of the wave, whatever was given for the
    /// revealed one. Default false.
    pub same: bool,
    /// Ours: how far behind the front the canvas lets go of the revealed screen, in points (the
    /// page under it is that screen already). Default 0: it keeps all of it.
    pub release: f64,
}

/// Near copy's blur radius, pt, as the SwiftUI stage's.
const NEAR: f64 = 7.;

/// A blurred copy of `sharp` (`blurred` in the web file): downsampled so the kernel stays short,
/// then blurred. `sigma_px` is the blur radius in the picture's pixels.
fn copy(canvas: &Canvas, sharp: &Image, sigma_px: f64) -> Option<Image> {
    let f = (sigma_px / 5.).round().max(1.);
    blurred(canvas, sharp, sigma_px as f32, f as f32)
}

pub struct WaveRenderer {
    screens: [Option<Screen>; 2],
    size_pt: (f64, f64),
    far_blur: f64,
    alpha: bool,
}

impl WaveRenderer {
    /// `alpha`: draw over a page, clear wherever the wave leaves the pixels alone.
    pub fn new(alpha: bool) -> Self {
        Self { screens: [None, None], size_pt: (1., 1.), far_blur: -1., alpha }
    }

    /// Whether a screen has been given for this slot.
    pub fn has(&self, which: ScreenSlot) -> bool {
        self.screens[which as usize].is_some()
    }

    /// A screen — a picture of the window, with `to_pt` from its pixels to the wave's points — with
    /// its blurred copies. `width_pt` × `height_pt` is the wave's area. Called again: replaced.
    #[allow(clippy::too_many_arguments)]
    pub fn set_screen(
        &mut self,
        canvas: &Canvas,
        source: Image,
        to_pt: Matrix,
        width_pt: f64,
        height_pt: f64,
        blur_pt: f64,
        which: ScreenSlot,
    ) {
        self.size_pt = (width_pt, height_pt);
        let px_per_pt = source.width() as f64 / width_pt;
        let near = copy(canvas, &source, NEAR * px_per_pt);
        let far = copy(canvas, &source, blur_pt.max(NEAR) * px_per_pt);
        let (Some(near), Some(far)) = (near, far) else { return };
        self.screens[which as usize] = Some(Screen { sharp: source, near, far, to_pt });
        self.far_blur = blur_pt;
    }

    /// The wave's area in points, where no screen has said it.
    pub fn set_size(&mut self, width_pt: f64, height_pt: f64) {
        self.size_pt = (width_pt.max(1.), height_pt.max(1.));
    }

    /// Lets a screen go.
    pub fn clear_screen(&mut self, which: ScreenSlot) {
        self.screens[which as usize] = None;
    }

    /// Remake the far copies when the style's blur radius moves.
    pub fn set_blur(&mut self, canvas: &Canvas, blur_pt: f64) {
        if blur_pt == self.far_blur {
            return;
        }
        self.far_blur = blur_pt;
        let w_pt = self.size_pt.0;
        for s in self.screens.iter_mut().flatten() {
            let px_per_pt = s.sharp.width() as f64 / w_pt;
            if let Some(far) = copy(canvas, &s.sharp, blur_pt.max(NEAR) * px_per_pt) {
                s.far = far;
            }
        }
    }

    /// One frame, drawn on `canvas` through `to_device` (the wave's points to the canvas's pixels).
    /// `front` None draws the content at rest — or, over a page, nothing: the page is the picture.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        canvas: &Canvas,
        to_device: &Matrix,
        front: Option<&Front>,
        style: &WaveStyle,
        lumps: &[f32; LUMPS * 3],
        dots: Option<&DotBuffer>,
        options: FrameOptions,
    ) {
        let content = self.screens[0].as_ref();
        if content.is_none() && !self.alpha {
            return;
        }
        if front.is_none() && self.alpha {
            return;
        }
        let revealed = if options.same { content } else { self.screens[1].as_ref().or(content) };
        let blank = sk::shaders::color(sk::Color::TRANSPARENT);
        let child = |s: Option<&Screen>, i: usize| -> Shader {
            let Some(s) = s else { return blank.clone() };
            let image = [&s.sharp, &s.near, &s.far][i];
            image
                .to_shader(
                    (sk::TileMode::Clamp, sk::TileMode::Clamp),
                    sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None),
                    &scaled(&s.to_pt, image, &s.sharp),
                )
                .unwrap_or_else(|| blank.clone())
        };
        let children = [
            ("uC0", child(content, 0)),
            ("uC1", child(content, 1)),
            ("uC2", child(content, 2)),
            ("uR0", child(revealed, 0)),
            ("uR1", child(revealed, 1)),
            ("uR2", child(revealed, 2)),
        ];
        MAIN.with(|effect| {
            let mut u = Uniforms::new(effect);
            u.f("uSize", &[self.size_pt.0 as f32, self.size_pt.1 as f32]);
            u.f(
                "uDevice",
                &[to_device.scale_x(), to_device.scale_y(), to_device.translate_x(), to_device.translate_y()],
            );
            let live = front.is_some();
            u.i("uLive", live as i32);
            let draw = |u: &Uniforms| {
                let Some(shader) = u.shader(&children) else { return };
                let mut paint = Paint::default();
                paint.set_shader(shader);
                let saved = canvas.save();
                canvas.concat(to_device);
                canvas.draw_rect(sk::Rect::from_wh(self.size_pt.0 as f32, self.size_pt.1 as f32), &paint);
                canvas.restore_to_count(saved);
            };
            let Some(front) = front else {
                u.i("uRevealed", 0);
                draw(&u);
                return;
            };
            let gain = if content.is_some() { options.gain.unwrap_or(1.).clamp(0., 1.) } else { 0. };
            let energy = front.energy * gain;
            let gravity = front.gravity * gain;
            let f = [
                front.ox,
                front.oy,
                front.spine,
                front.radius,
                front.squash,
                front.time,
                energy,
                front.swell,
                front.width,
                front.height,
                gravity,
                front.glow,
                front.clear_radius,
                front.rim,
                front.tilt,
                if front.ring { 1. } else { 0. },
                front.hold,
                if front.launched { 1. } else { 0. },
                front.hair_clear_radius,
            ]
            .map(|v| v as f32);
            u.f("uF", &f);
            let acting = energy > 0.;
            u.i("uContent", if front.has_cleared { 0 } else { 1 });
            u.i("uRevealed", if front.launched { 1 } else { 0 });
            u.i("uLens", if acting || gravity > 0. { 1 } else { 0 });
            let same_screen = match (revealed, content) {
                (Some(a), Some(b)) => std::ptr::eq(a, b),
                (None, None) => true,
                _ => false,
            };
            u.i("uSame", if options.same || same_screen { 1 } else { 0 });
            u.i("uRound", options.round as i32);
            let floor = options.floor.unwrap_or(if self.alpha { 0. } else { 1. }).clamp(0., 1.);
            u.f("uFloor", &[floor as f32]);
            u.f("uRelease", &[options.release.max(0.) as f32]);
            u.f("uAmplitude", &[style.amplitude as f32]);
            u.f("uLensWidth", &[style.lens_width as f32]);
            u.f("uAberration", &[style.aberration as f32]);
            u.f("uBlur", &[if acting { style.blur.max(NEAR) as f32 } else { 0. }]);
            u.f("uBlurAhead", &[style.blur_ahead as f32]);
            u.f("uBlurBehind", &[style.blur_behind as f32]);
            u.f("uNear", &[NEAR as f32]);
            let colors = style.palette.colors.len().min(9);
            let mut pal = [0f32; 27];
            for i in 0..colors {
                let lab = oklab(style.palette.colors[i]);
                for j in 0..3 {
                    pal[i * 3 + j] = lab[j] as f32;
                }
            }
            u.f("uPal", &pal);
            u.i("uPalCount", colors.max(1) as i32);
            u.f("uAhead", &oklab(style.palette.ahead).map(|v| v as f32));
            u.f("uBehind", &oklab(style.palette.behind).map(|v| v as f32));
            u.f("uLead", &[style.lead as f32]);
            u.f("uTail", &[style.tail as f32]);
            u.f("uStrength", &[style.strength as f32]);
            u.f("uRimWidth", &[style.rim_width as f32]);
            u.f("uRimSoftness", &[style.rim_softness as f32]);
            u.f("uCorner", &[style.corner_radius as f32]);
            u.f("uUneven", &[style.rim_unevenness as f32]);
            u.f("uPulse", &[style.rim_pulse as f32]);
            u.f("uHairW", &[style.hairline_width as f32]);
            u.f("uHairO", &[style.hairline_opacity as f32]);
            u.f("uHairWhite", &[style.hairline_white as f32]);
            u.f("uLumps", lumps);
            draw(&u);

            if let Some(dots) = dots.filter(|d| d.count > 0) {
                // Premultiplied white over what is there (blendFunc ONE, ONE_MINUS_SRC_ALPHA).
                let saved = canvas.save();
                canvas.concat(to_device);
                let mut paint = Paint::default();
                paint.set_anti_alias(true);
                for dot in &dots.data[..dots.count] {
                    let a = dot[2].fract();
                    let size = dot[2].floor() / 10.;
                    paint.set_color(sk::Color4f::new(1., 1., 1., a).to_color());
                    canvas.draw_circle((dot[0], dot[1]), size * 0.5, &paint);
                }
                canvas.restore_to_count(saved);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shader_compiles() {
        super::MAIN.with(|e| {
            let lumps = e.find_uniform("uLumps").expect("uLumps");
            // Tightly packed float3s: what `Uniforms` writes.
            assert_eq!(lumps.size_in_bytes(), 7 * 12);
            assert_eq!(e.find_uniform("uF").unwrap().size_in_bytes(), 19 * 4);
            assert_eq!(e.children().len(), 6);
        });
    }
}
