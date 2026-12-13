// glass-wave-model — the timeline of the wave that Sweep turns a page behind: where its front, its colour, its edges and its particles are at each moment.
//
// Not ours: taken whole from Distortion Waves 0.1.0 by Jakub Antalik (libraries.dev/waves),
// github.com/Jakubantalik/Libraries.dev, packages/distortion-waves/src/model.ts. Only the formatting is changed.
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

//! Distortion waves — the timeline, ported line for line from DistortionWavesKit
//! (packages/distortion-waves/ports/ios/DistortionWavesKit: WaveFront.swift,
//! WaveParticles.swift, WaveRim.swift, DistortionWaveStyle.swift). Everything on
//! screen is a pure function of one progress number, so the React component and
//! the SwiftUI library move alike. Lengths are in points (CSS pixels on the
//! web), times in seconds.
//!
//! (Rust port of glass-wave-model.ts: numbers are `f64`, as JavaScript's are.)

use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaveType {
    Vertical,
    Horizontal,
    Center,
}

pub type Rgb = [f64; 3];

#[derive(Clone, PartialEq, Debug)]
pub struct Palette {
    pub colors: Vec<Rgb>,
    /// The fringe riding ahead of the front.
    pub ahead: Rgb,
    /// The fringe trailing behind it.
    pub behind: Rgb,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaletteName {
    Colorful,
    Green,
    Ocean,
    Sunset,
    Mono,
}

pub fn palette(name: PaletteName) -> Palette {
    match name {
        PaletteName::Colorful => Palette {
            colors: vec![
                [255., 201., 21.],
                [126., 196., 255.],
                [180., 40., 230.],
                [235., 100., 160.],
                [255., 176., 122.],
                [154., 160., 255.],
                [127., 217., 238.],
            ],
            ahead: [255., 122., 182.],
            behind: [90., 190., 255.],
        },
        PaletteName::Green => Palette {
            colors: vec![
                [53., 186., 0.],
                [140., 235., 90.],
                [0., 196., 110.],
                [190., 250., 130.],
                [40., 160., 60.],
                [110., 225., 160.],
                [90., 210., 40.],
            ],
            ahead: [196., 255., 120.],
            behind: [0., 150., 70.],
        },
        PaletteName::Ocean => Palette {
            colors: vec![
                [40., 120., 255.],
                [90., 200., 255.],
                [20., 80., 200.],
                [120., 230., 240.],
                [60., 150., 255.],
                [150., 180., 255.],
                [0., 180., 220.],
            ],
            ahead: [150., 230., 255.],
            behind: [30., 70., 220.],
        },
        PaletteName::Sunset => Palette {
            colors: vec![
                [255., 140., 60.],
                [255., 90., 120.],
                [255., 200., 80.],
                [240., 70., 90.],
                [255., 170., 120.],
                [220., 90., 200.],
                [255., 120., 80.],
            ],
            ahead: [255., 220., 120.],
            behind: [200., 60., 160.],
        },
        PaletteName::Mono => Palette {
            colors: vec![
                [240., 240., 245.],
                [200., 205., 215.],
                [255., 255., 255.],
                [170., 175., 190.],
                [225., 228., 235.],
                [190., 195., 205.],
                [245., 245., 250.],
            ],
            ahead: [255., 255., 255.],
            behind: [160., 165., 180.],
        },
    }
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// One colour, lighter ahead of the front and deeper behind it (DistortionWavePalette.single).
pub fn single_palette(c: Rgb) -> Palette {
    Palette {
        colors: vec![c, mix(c, [255., 255., 255.], 0.25), c, mix(c, [0., 0., 0.], 0.15)],
        ahead: mix(c, [255., 255., 255.], 0.45),
        behind: mix(c, [0., 0., 0.], 0.3),
    }
}

pub fn hex_to_rgb(hex: &str) -> Rgb {
    let v = i64::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [((v >> 16) & 255) as f64, ((v >> 8) & 255) as f64, (v & 255) as f64]
}

pub fn rgb_to_hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0].round() as i64, c[1].round() as i64, c[2].round() as i64)
}

#[derive(Clone, PartialEq, Debug)]
pub struct WaveStyle {
    pub ty: WaveType,
    // Timing
    pub anticipation: f64,
    pub travel: f64,
    pub launch_gap: f64,
    pub linger: f64,
    pub rim_fade: f64,
    pub return_speed: f64,
    /// The front's travel curve, as CSS cubic-bezier(ease_x1, ease_y1, ease_x2,
    /// ease_y2). Left out, it is (0.22, 1, 0.36, 1).
    pub ease_x1: Option<f64>,
    pub ease_y1: Option<f64>,
    pub ease_x2: Option<f64>,
    pub ease_y2: Option<f64>,
    // Gravity
    pub pull: f64,
    pub inhale: f64,
    pub gather_glow: f64,
    pub gather_dots: f64,
    // Swell
    pub amplitude: f64,
    pub lens_width: f64,
    pub aberration: f64,
    pub swell: f64,
    // Progressive blur
    pub blur: f64,
    pub blur_ahead: f64,
    pub blur_behind: f64,
    // Colour on the front
    pub lead: f64,
    pub tail: f64,
    pub strength: f64,
    // Colour on the edges
    pub rim_width: f64,
    pub rim_unevenness: f64,
    pub rim_strength: f64,
    pub rim_softness: f64,
    pub corner_radius: f64,
    pub rim_pulse: f64,
    pub hairline_width: f64,
    pub hairline_opacity: f64,
    pub hairline_white: f64,
    pub hairline_linger: f64,
    pub hairline_fade: f64,
    // Touch
    pub orientation: f64,
    // Particles
    pub particle_count: f64,
    pub particle_size: f64,
    pub particle_reach: f64,
    pub particle_flight: f64,
    pub particle_gap: f64,
    pub particle_life: f64,
    pub particle_spread: f64,
    // Colour
    pub palette: Palette,
}

/// The tuned defaults for a type, as DistortionWaveStyle(type:).
pub fn default_style(ty: WaveType) -> WaveStyle {
    let base = WaveStyle {
        ty,
        anticipation: 0.5,
        travel: 2.28,
        launch_gap: 0.,
        linger: -0.35,
        rim_fade: 3.03,
        return_speed: 1.45,
        ease_x1: None,
        ease_y1: None,
        ease_x2: None,
        ease_y2: None,
        pull: 24.,
        inhale: 56.,
        gather_glow: 0.33,
        gather_dots: 1.,
        amplitude: 34.,
        lens_width: 150.,
        aberration: 0.78,
        swell: 22.,
        blur: 18.,
        blur_ahead: 90.,
        blur_behind: 240.,
        lead: 130.,
        tail: 300.,
        strength: 0.92,
        rim_width: 14.,
        rim_unevenness: 1.,
        rim_strength: 0.82,
        rim_softness: 343.,
        corner_radius: 62.,
        rim_pulse: 0.6,
        hairline_width: 1.5,
        hairline_opacity: 0.9,
        hairline_white: 0.95,
        hairline_linger: 0.47,
        hairline_fade: 3.,
        orientation: 0.5,
        particle_count: 64.,
        particle_size: 1.8,
        particle_reach: 150.,
        particle_flight: 30.,
        particle_gap: 24.,
        particle_life: 2.19,
        particle_spread: 1.,
        palette: palette(PaletteName::Colorful),
    };
    if ty != WaveType::Center {
        return base;
    }
    WaveStyle {
        anticipation: 0.25,
        travel: 3.43,
        rim_fade: 2.51,
        hairline_linger: 0.96,
        strength: 0.6,
        rim_strength: 0.6,
        aberration: 0.,
        gather_glow: 0.,
        gather_dots: 0.,
        particle_count: 89.,
        particle_life: 3.93,
        particle_spread: 0.64,
        palette: palette(PaletteName::Green),
        corner_radius: 48.,
        pull: 14.4,
        inhale: 33.6,
        amplitude: 20.4,
        lens_width: 90.,
        swell: 13.2,
        blur: 10.8,
        blur_ahead: 54.,
        blur_behind: 144.,
        lead: 78.,
        tail: 180.,
        rim_softness: 205.8,
        particle_reach: 90.,
        particle_flight: 18.,
        particle_gap: 11.,
        ..base
    }
}

/// Seconds for the whole of it, by when the swell has settled, the edges have
/// cleared and the last dot has faded.
pub fn duration(s: &WaveStyle) -> f64 {
    s.anticipation
        + (s.travel * 0.6)
            .max(s.linger + s.rim_fade)
            .max(s.linger + s.hairline_linger + s.hairline_fade)
            .max(s.particle_life)
}

/// CSS cubic-bezier(), solved by halving as the Swift easing does.
pub fn bezier_ease(x1: f64, y1: f64, x2: f64, y2: f64) -> impl Fn(f64) -> f64 {
    let b = |s: f64, a: f64, c: f64| {
        let r = 1. - s;
        3. * r * r * s * a + 3. * r * s * s * c + s * s * s
    };
    move |x: f64| {
        if x <= 0. {
            return 0.;
        }
        if x >= 1. {
            return 1.;
        }
        let mut lo = 0.;
        let mut hi = 1.;
        for _ in 0..24 {
            let s = (lo + hi) / 2.;
            if b(s, x1, x2) < x {
                lo = s
            } else {
                hi = s
            }
        }
        b((lo + hi) / 2., y1, y2)
    }
}

// (The web file keeps the last curve asked for, so frames make no new closure. A Rust closure
// allocates nothing, so the curve is made where it is used.)

/// The front's travel curve: the style's own, or the default.
fn front_easing(s: &WaveStyle, x: f64) -> f64 {
    let a = s.ease_x1.unwrap_or(0.22);
    let b = s.ease_y1.unwrap_or(1.);
    let c = s.ease_x2.unwrap_or(0.36);
    let d = s.ease_y2.unwrap_or(1.);
    if a == 0.22 && b == 1. && c == 0.36 && d == 1. {
        return bezier_ease(0.22, 1., 0.36, 1.)(x);
    }
    bezier_ease(a.clamp(0., 1.), b, c.clamp(0., 1.), d)(x)
}

fn rim_easing(x: f64) -> f64 {
    bezier_ease(0.42, 0., 0.58, 1.)(x)
}

pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Front {
    pub ox: f64,
    pub oy: f64,
    pub tilt: f64,
    pub spine: f64,
    pub radius: f64,
    pub moved: f64,
    pub squash: f64,
    pub time: f64,
    pub energy: f64,
    pub swell: f64,
    pub width: f64,
    pub height: f64,
    pub gravity: f64,
    pub glow: f64,
    pub clear_radius: f64,
    pub hair_clear_radius: f64,
    pub rim: f64,
    pub sparkle: f64,
    pub flying: f64,
    pub launched: bool,
    pub has_cleared: bool,
    pub ring: bool,
    pub sideways: bool,
    pub hold: f64,
}

/// A front to hand to `wave_front` as `out`, and keep for the next frame.
pub fn new_front() -> Front {
    Front {
        ox: 0.,
        oy: 0.,
        tilt: 0.,
        spine: 0.,
        radius: 0.,
        moved: 0.,
        squash: 1.,
        time: 0.,
        energy: 0.,
        swell: 0.,
        width: 0.,
        height: 0.,
        gravity: 0.,
        glow: 0.,
        clear_radius: 0.,
        hair_clear_radius: 0.,
        rim: 0.,
        sparkle: 0.,
        flying: 0.,
        launched: false,
        has_cleared: false,
        ring: false,
        sideways: false,
        hold: 0.,
    }
}

impl Default for Front {
    fn default() -> Self {
        new_front()
    }
}

pub const COVER_ZONE: f64 = 60.;
const ARC_SQUASH: f64 = 1.4;
const RELEASE: f64 = 0.22;
const GATHERED_GLOW: f64 = 0.5;
const OVERSHOOT: f64 = 100.;
const MAX_TILT: f64 = 0.45;
const SETTLE_START: f64 = 0.2;
const SETTLE_END: f64 = 0.55;

/// Where the wave is at `progress`, 0–1 of its duration (WaveFront.init).
/// It fills in `out`: a frame loop keeps one front.
pub fn wave_front(
    progress: f64,
    source: Rect,
    width: f64,
    height: f64,
    style: &WaveStyle,
    focus: Option<Point>,
    out: &mut Front,
) {
    let dur = duration(style);
    let t = progress.clamp(0., 1.) * dur;
    let since_launch = t - style.anticipation;
    let gathered = smooth(0., style.anticipation.max(0.001), t);
    let x = (since_launch / style.travel).clamp(0., 1.);
    let moved = front_easing(style, x);

    let ring = style.ty == WaveType::Center;
    let sideways = style.ty == WaveType::Horizontal;
    let full_squash = if ring { 1. } else { ARC_SQUASH };
    let mid_x = source.x + source.w / 2.;
    let mid_y = source.y + source.h / 2.;
    let start_radius = source.w.min(source.h) / 2.;
    let length = if sideways { source.h } else { source.w };
    let start_spine = if ring { 0. } else { (length / 2. - start_radius).max(0.) };
    let turned = if sideways { PI / 2. } else { 0. };
    let ax = turned.cos();
    let ay = turned.sin();

    let mut lean = 0.;
    if let (false, Some(focus)) = (ring, focus) {
        let off = if sideways { focus.y - mid_y } else { focus.x - mid_x };
        lean = (off / (length / 2.).max(1.)).clamp(-1., 1.);
    }
    let full_shift = ((lean * length) / 2.) * style.orientation;
    let full_lean = lean * style.orientation * MAX_TILT;
    let full_tilt = turned + full_lean;
    let opening = smooth(0., 0.45, moved);

    let cs = full_tilt.cos();
    let sn = full_tilt.sin();
    let mut reach: f64 = 0.;
    // The four corners of the area.
    for i in 0..4 {
        let dx = (if i & 1 != 0 { width } else { 0. }) - mid_x - full_shift * ax;
        let dy = (if i & 2 != 0 { height } else { 0. }) - mid_y - full_shift * ay;
        reach = reach.max(((cs * dx + sn * dy) * full_squash).hypot(-sn * dx + cs * dy));
    }
    let crossed = reach + (style.swell + COVER_ZONE) * full_squash;
    let settling = 1. - smooth(SETTLE_START, SETTLE_END, x);
    let launch_radius = start_radius + style.launch_gap.max(0.);
    let radius = if since_launch < 0. {
        launch_radius + style.inhale * (1. - gathered)
    } else {
        launch_radius + (crossed + OVERSHOOT - launch_radius) * moved
    };
    let gathered_glow = (GATHERED_GLOW * style.gather_glow.max(0.)).min(1.);
    let clear_start = start_radius - style.rim_softness;
    let clear_end = reach + (style.rim_softness + style.swell) * full_squash;
    let f = out;
    // The lean toward the press is in place as the front leaves the source: it
    // turns in over the first tenth of the move, not while the front opens.
    let facing = smooth(0., 0.1, moved);
    f.ox = mid_x + full_shift * facing * ax;
    f.oy = mid_y + full_shift * facing * ay;
    f.tilt = turned + full_lean * facing;
    f.spine = start_spine * (1. - opening);
    f.radius = radius;
    f.moved = moved;
    f.squash = 1. + (full_squash - 1.) * smooth(0., 0.5, moved);
    f.time = t;
    f.energy = smooth(0., 0.05, x) * settling;
    f.swell = style.swell * smooth(0., 0.3, moved);
    f.width = width;
    f.height = height;
    f.gravity = style.pull * gathered * (1. - smooth(0., RELEASE, since_launch));
    f.glow = if since_launch < 0. {
        gathered_glow * gathered
    } else {
        (gathered_glow + (1. - gathered_glow) * smooth(0., 0.07, x)) * settling
    };
    f.clear_radius = clear_start
        + (clear_end - clear_start) * rim_easing((since_launch - style.linger) / style.rim_fade.max(0.01));
    f.hair_clear_radius = clear_start
        + (clear_end - clear_start)
            * rim_easing((since_launch - style.linger - style.hairline_linger) / style.hairline_fade.max(0.01));
    f.rim = style.rim_strength * smooth(0., 0.1, x) * (1. - smooth(0.9, 1., t / dur));
    f.sparkle = smooth(0., style.anticipation.max(0.001) * 0.35, t);
    f.flying = since_launch.max(0.);
    f.launched = since_launch > 0.;
    f.has_cleared = radius > crossed;
    f.ring = ring;
    f.sideways = sideways;
    f.hold = if ring { start_radius } else { 0. };
}

/// The lumps on the edges (WaveRim.lumps): centre, length and depth of each,
/// flattened, worked out once a frame.
pub const LUMPS: usize = 7;
fn lump_hash(i: f64, a: f64, b: f64) -> f64 {
    let v = (i * a + b).sin() * 43758.5453;
    v - v.floor()
}
pub fn rim_lumps(time: f64, width: f64, height: f64, corner_radius: f64, pulse: f64) -> [f32; LUMPS * 3] {
    let ex = (width / 2. - corner_radius).max(0.);
    let ey = (height / 2. - corner_radius).max(0.);
    let perimeter = 4. * (ex + ey + 0.5 * PI * corner_radius);
    let mut out = [0f32; LUMPS * 3];
    for i in 0..LUMPS {
        let fi = i as f64;
        let a = lump_hash(fi, 12.9898, 1.3);
        let b = lump_hash(fi, 78.233, 4.1);
        let c = lump_hash(fi, 39.425, 2.7);
        let centre = (perimeter * (fi + 0.35 * a)) / LUMPS as f64 + time * (-22. + 44. * b) * (1. + 2. * pulse);
        let length = (perimeter / LUMPS as f64) * (0.2 + 0.25 * c);
        let breath = (0.25 + 0.3 * pulse) * (time * (1.1 + 1.2 * a) * (1. + pulse) + fi * 2.4).sin();
        out[i * 3] = centre as f32;
        out[i * 3 + 1] = length as f32;
        out[i * 3 + 2] = ((0.2 + 2.6 * b) * (1. + breath)) as f32;
    }
    out
}

/* ── Particles (WaveParticle) ─────────────────────────────────── */

const FAN: f64 = 0.22;
const BOW: f64 = 0.3;
fn p_hash(i: f64, n: f64, salt: f64) -> f64 {
    let v = (i * 12.9898 + n * 78.233 + salt * 37.719).sin() * 43758.5453;
    v - v.floor()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Particle {
    pub index: f64,
    pub column: f64,
    pub heading: f64,
    pub pace: f64,
    pub drift: f64,
    pub sway: f64,
    pub sway_rate: f64,
    pub twinkle_rate: f64,
    pub phase: f64,
    pub life: f64,
    pub size: f64,
    pub brightness: f64,
    pub hop: f64,
    pub hop_offset: f64,
}

pub fn make_particles(style: &WaveStyle) -> Vec<Particle> {
    let mut out = vec![];
    // (Math.round: halves go up.)
    let count = (style.particle_count + 0.5).floor().max(0.) as usize;
    for k in 0..count {
        let i = (k + 1) as f64;
        let scatter = |step: f64| (i * step) % 1.;
        let small = scatter(0.5497004779);
        out.push(Particle {
            index: i,
            column: (scatter(0.7548776662) * 2. - 1.) * 0.92,
            heading: scatter(0.7548776662) * 2. * PI,
            pace: 0.35 + 0.72 * scatter(0.8191725134).sqrt(),
            drift: 15. + 50. * scatter(0.6710436067),
            sway: 3. + 11. * scatter(0.4142135624),
            sway_rate: 2.5 + 3.5 * scatter(0.7320508076),
            twinkle_rate: 8. + 12. * scatter(0.2360679775),
            phase: scatter(0.6180339887) * 2. * PI,
            life: style.particle_life * (0.4 + 0.6 * scatter(0.6457513111)),
            size: style.particle_size * (0.55 + 0.45 * small * small),
            brightness: 0.3 + 0.7 * scatter(0.6055512755),
            hop: 0.16 + 0.14 * scatter(0.1231056256),
            hop_offset: scatter(0.472135955),
        });
    }
    out
}

/// A particle's place and opacity.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub a: f64,
}

/// A particle's place and opacity at this point of the wave, filled into `out`.
pub fn particle_at(p: &Particle, front: &Front, source: Rect, style: &WaveStyle, out: &mut Spot) {
    let twinkle = 0.5 + 0.5 * (front.time * p.twinkle_rate + p.phase).sin();
    let glint = p.brightness * (0.7 + 0.3 * twinkle);
    let spread = style.particle_spread.clamp(0., 1.);
    let mid_x = source.x + source.w / 2.;
    let mid_y = source.y + source.h / 2.;
    if !front.launched {
        let hops = front.time / p.hop + p.hop_offset;
        let count = hops.floor();
        let along = hops - count;
        let hopping = smooth(0., 0.25, along) * (1. - smooth(0.55, 1., along));
        let ending = 1. - smooth(style.anticipation * 0.75, style.anticipation, front.time);
        let a = front.sparkle * hopping * ending * glint * style.gather_dots;
        if front.ring {
            let angle = p_hash(p.index, count, 1.) * 2. * PI;
            let nearest = source.w.min(source.h) / 2. + style.particle_gap + style.particle_flight;
            let away = nearest + (style.particle_reach - nearest).max(0.) * p_hash(p.index, count, 2.);
            let d = away - style.particle_flight * along * along;
            out.x = mid_x + angle.cos() * d;
            out.y = mid_y + angle.sin() * d;
            out.a = a;
            return;
        }
        let half = (if front.sideways { source.h } else { source.w }) / 2.;
        let face = (if front.sideways { source.w } else { source.h }) / 2.;
        let x = (p_hash(p.index, count, 1.) * 2. - 1.) * (half + 24.);
        let nearest = style.particle_gap + style.particle_flight;
        let away = nearest + (style.particle_reach - nearest).max(0.) * p_hash(p.index, count, 2.);
        let corner = source.w.min(source.h) / 2.;
        // From `far` off the source's face to the face itself: `x` along its
        // long side, kept off the rounded ends where it lands.
        let far = face + away;
        let landing = x.max(-half + corner).min(half - corner);
        let start_x = if front.sideways { mid_x + far } else { mid_x + x };
        let start_y = if front.sideways { mid_y + x } else { mid_y - far };
        let dx = (if front.sideways { mid_x + face } else { mid_x + landing }) - start_x;
        let dy = (if front.sideways { mid_y + landing } else { mid_y - face }) - start_y;
        let len = dx.hypot(dy).max(1.);
        let travelled = style.particle_flight * along * along;
        out.x = start_x + (dx / len) * travelled;
        out.y = start_y + (dy / len) * travelled;
        out.a = a;
        return;
    }
    let burning = 1. - smooth(p.life * 0.55, p.life, front.flying);
    let a = burning * glint;
    let swaying = p.sway * (p.sway_rate * front.flying + p.phase).sin() * (front.flying / 0.25).min(1.);
    if front.ring {
        let edge = source.w.min(source.h) / 2.;
        let d = edge + ((front.radius - edge) * p.pace + p.drift * front.flying) * spread;
        let dx = p.heading.cos();
        let dy = p.heading.sin();
        out.x = front.ox + dx * d - dy * swaying;
        out.y = front.oy + dy * d + dx * swaying;
        out.a = a;
        return;
    }
    let start = source.w.min(source.h) / 2.;
    let widening = 1. + FAN * front.moved * p.pace * spread;
    let xx = ((p.column * (if front.sideways { source.h } else { source.w })) / 2.) * widening + swaying;
    let h = (start + (front.radius - start) * p.pace * spread) * (1. - BOW * p.column * p.column)
        + p.drift * front.flying * spread;
    let cs = front.tilt.cos();
    let sn = front.tilt.sin();
    out.x = front.ox + cs * xx + sn * h;
    out.y = front.oy + sn * xx - cs * h;
    out.a = a;
}

/* ── Colour ───────────────────────────────────────────────────── */

pub fn oklab(c: Rgb) -> [f64; 3] {
    let lin = |v: f64| {
        let x = v / 255.;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    };
    let [r, g, b] = [lin(c[0]), lin(c[1]), lin(c[2])];
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn durations_match_the_ts() {
        // vertical: 0.5 + max(1.368, 2.68, 3.12, 2.19)
        close(duration(&default_style(WaveType::Vertical)), 3.62);
        // center: 0.25 + max(2.058, 2.16, 3.61, 3.93)
        close(duration(&default_style(WaveType::Center)), 4.18);
    }

    #[test]
    fn bezier_is_css() {
        let e = bezier_ease(0.22, 1., 0.36, 1.);
        assert_eq!(e(0.), 0.);
        assert_eq!(e(1.), 1.);
        // Halfway along x, this curve is well past half: an ease-out.
        assert!(e(0.5) > 0.9 && e(0.5) < 1.);
        let lin = bezier_ease(0., 0., 1., 1.);
        assert!((lin(0.3) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_ring_opens_and_clears() {
        let style = default_style(WaveType::Center);
        let src = Rect { x: 100., y: 100., w: 58., h: 58. };
        let mut f = new_front();
        wave_front(0., src, 800., 600., &style, None, &mut f);
        // Before launch: the radius is the source's plus the inhale, fully un-gathered.
        close(f.radius, 29. + 33.6);
        assert!(!f.launched && f.ring);
        close(f.hold, 29.);
        wave_front(1., src, 800., 600., &style, None, &mut f);
        assert!(f.launched && f.has_cleared);
        close(f.time, 4.18);
    }

    #[test]
    fn particles_are_the_ts_ones() {
        let ps = make_particles(&default_style(WaveType::Center));
        assert_eq!(ps.len(), 89);
        // k = 0: i = 1, scatter(step) = step.
        close(ps[0].column, (0.7548776662 * 2. - 1.) * 0.92);
        close(ps[0].pace, 0.35 + 0.72 * 0.8191725134f64.sqrt());
        close(ps[0].life, 3.93 * (0.4 + 0.6 * 0.6457513111));
    }

    #[test]
    fn lumps_and_oklab() {
        let l = rim_lumps(0., 100., 100., 0., 0.);
        // centre of lump 0 = perimeter * 0.35 * a / 7, perimeter 400.
        let a = lump_hash(0., 12.9898, 1.3);
        assert!((l[0] as f64 - 400. * 0.35 * a / 7.).abs() < 1e-3);
        let w = oklab([255., 255., 255.]);
        assert!((w[0] - 1.).abs() < 1e-4 && w[1].abs() < 1e-4 && w[2].abs() < 1e-4);
        assert_eq!(rgb_to_hex(hex_to_rgb("#0a6cff")), "#0A6CFF");
    }
}
