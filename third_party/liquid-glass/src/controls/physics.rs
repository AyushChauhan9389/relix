//! controls/glass/physics.ts: springs and the rest → pressed lens morph, ported from the hero
//! slider engine.

/// `Spring`: a value and its velocity.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

impl Spring {
    pub const fn at(x: f32) -> Self {
        Self { x, v: 0. }
    }
}

/// Damped spring toward `target` (omega = speed, zeta = damping ratio; 1 = critical). Returns
/// whether it still moves. (Not the engine's `step`: this one's velocity threshold is not scaled.)
pub fn step_spring(s: &mut Spring, target: f32, omega: f32, zeta: f32, dt: f32) -> bool {
    let d = s.x - target;
    if zeta > 0.9995 {
        let b = s.v + omega * d;
        let e = (-omega * dt).exp();
        s.x = target + (d + b * dt) * e;
        s.v = (s.v - omega * b * dt) * e;
    } else {
        let wd = omega * (1. - zeta * zeta).sqrt();
        let b = (s.v + zeta * omega * d) / wd;
        let e = (-zeta * omega * dt).exp();
        let cos = (wd * dt).cos();
        let sin = (wd * dt).sin();
        let x = (d * cos + b * sin) * e;
        s.x = target + x;
        s.v = e * wd * (b * cos - d * sin) - zeta * omega * x;
    }
    let settled = (s.x - target).abs() < 5e-4 * target.abs().max(1.) && s.v.abs() < 0.005;
    if settled {
        s.x = target;
        s.v = 0.;
    }
    !settled
}

/// Omega and zeta of a spring.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Motion {
    pub omega: f32,
    pub zeta: f32,
}

/// The slider's press spring: pressSpeed 16, pressBounce 0.4.
pub const PRESS: Motion = Motion { omega: 16., zeta: 0.6 };

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn saturate(v: f32) -> f32 {
    v.clamp(0., 1.)
}

/// `LensState`: all values in design units (the slider's 750 × 532 frame). `frost_center` and
/// `frost_edge` (0xRRGGBB) replace the theme's when set.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct LensState {
    pub x: f32,
    pub y: f32,
    pub hx: f32,
    pub hy: f32,
    pub radius: f32,
    pub bevel: f32,
    pub refract: f32,
    pub mag: f32,
    pub disp: f32,
    pub blur_center: f32,
    pub blur_edge: f32,
    pub frost: f32,
    pub rim: f32,
    pub caustic: f32,
    pub inner: f32,
    pub top_refl: f32,
    pub shadow_opacity: f32,
    pub shadow_softness: f32,
    pub shadow_offset: f32,
    pub stretch_x: f32,
    pub stretch_y: f32,
    pub shift_x: f32,
    pub frost_center: Option<u32>,
    pub frost_edge: Option<u32>,
    /// `visible === false` hides the lens.
    pub hidden: bool,
}

/// `GlassOptics`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GlassOptics {
    pub refraction: f32,
    pub rest_refraction: f32,
    pub bevel_width: f32,
    pub corner_radius: f32,
    pub magnification: f32,
    pub dispersion: f32,
    pub blur_center: f32,
    pub blur_edge: f32,
    pub frost_blur: f32,
    pub rim_intensity: f32,
    pub top_reflection: f32,
    pub inner_shading: f32,
    pub caustic_strength: f32,
    pub shadow_opacity: f32,
    pub shadow_softness: f32,
    pub shadow_offset: f32,
}

/// Defaults of the hero slider (params.ts).
pub const SLIDER_OPTICS: GlassOptics = GlassOptics {
    refraction: 37.,
    rest_refraction: 6.,
    bevel_width: 62.,
    corner_radius: 126.,
    magnification: 0.,
    dispersion: 0.12,
    blur_center: 0.35,
    blur_edge: 2.2,
    frost_blur: 4.,
    rim_intensity: 0.55,
    top_reflection: 0.3,
    inner_shading: 0.1,
    caustic_strength: 0.08,
    shadow_opacity: 0.12,
    shadow_softness: 34.,
    shadow_offset: 22.,
};

/// Morph between a small resting pill and the big pressed lens (engine applyPress). `press` may
/// overshoot 0…1 with the spring; `frost_at_rest` is the resting frost amount. `rest` and `lens`
/// are (w, h). Leaves x, y, stretch and shift at their defaults for the caller.
pub fn pressed_lens(press: f32, rest: (f32, f32), lens: (f32, f32), frost_at_rest: f32, o: &GlassOptics) -> LensState {
    let p = press.clamp(-0.12, 1.15);
    let pc = saturate(press);
    let hx = lerp(rest.0 / 2., lens.0 / 2., p);
    let hy = lerp(rest.1 / 2., lens.1 / 2., p);
    let frost = frost_at_rest * (1. - pc);
    let clear = 1. - frost;
    LensState {
        hx,
        hy,
        radius: lerp(rest.1 / 2., o.corner_radius, pc).min(hx.min(hy) - 1.),
        bevel: lerp(rest.1 * 0.42, o.bevel_width, pc).max(2.),
        refract: lerp(o.rest_refraction, o.refraction, pc) * lerp(0.06, 1., clear),
        mag: o.magnification * pc,
        disp: o.dispersion * clear,
        blur_center: lerp(o.blur_center, o.frost_blur, frost),
        blur_edge: lerp(o.blur_edge, o.frost_blur, frost),
        frost,
        rim: o.rim_intensity * lerp(0.04, 1., clear),
        caustic: o.caustic_strength * clear,
        // A fully frosted (white) pill is flat: no inner shading bands or top dimming.
        inner: o.inner_shading * clear,
        top_refl: o.top_reflection * clear,
        // Only clear glass casts a shadow; a frosted pill sits flat.
        shadow_opacity: o.shadow_opacity * lerp(0.55, 1., pc) * clear,
        shadow_softness: o.shadow_softness * lerp(0.6, 1., pc),
        shadow_offset: o.shadow_offset * lerp(0.5, 1., pc),
        stretch_x: 1.,
        stretch_y: 1.,
        ..LensState::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_spring_matches_closed_form() {
        // TS: x = target + (d + (v + w d) t) e^(-w t), from x 0, v 0 toward 1, w 30, one 1/60 s step.
        let mut s = Spring::at(0.);
        assert!(step_spring(&mut s, 1., 30., 1., 1. / 60.));
        let e = (-0.5f32).exp();
        assert!((s.x - (1. + (-1. + 30. * -1. / 60.) * e)).abs() < 1e-6);
        assert!((s.v - (0. - 30. * -30. / 60.) * e).abs() < 1e-5);
    }

    #[test]
    fn press_spring_overshoots_and_settles() {
        let (mut s, mut peak, mut n) = (Spring::at(0.), 0f32, 0);
        while step_spring(&mut s, 1., PRESS.omega, PRESS.zeta, 1. / 60.) {
            peak = peak.max(s.x);
            n += 1;
            assert!(n < 600);
        }
        assert!(peak > 1.05 && peak < 1.2, "{peak}");
        assert_eq!(s, Spring::at(1.));
    }

    #[test]
    fn pressed_lens_ends() {
        // RangeSlider: REST 132 × 68, LENS 245 × 120, frost 1.
        let rest = pressed_lens(0., (132., 68.), (245., 120.), 1., &SLIDER_OPTICS);
        assert_eq!((rest.hx, rest.hy, rest.radius), (66., 34., 33.));
        assert!((rest.bevel - 68. * 0.42).abs() < 1e-5);
        assert_eq!(rest.frost, 1.);
        assert!((rest.refract - 6. * 0.06).abs() < 1e-6);
        assert!((rest.rim - 0.55 * 0.04).abs() < 1e-6);
        assert_eq!((rest.disp, rest.caustic, rest.inner, rest.top_refl, rest.shadow_opacity), (0., 0., 0., 0., 0.));
        assert_eq!((rest.blur_center, rest.blur_edge), (4., 4.));
        assert!((rest.shadow_softness - 34. * 0.6).abs() < 1e-5 && (rest.shadow_offset - 11.).abs() < 1e-5);

        let held = pressed_lens(1., (132., 68.), (245., 120.), 1., &SLIDER_OPTICS);
        assert_eq!((held.hx, held.hy, held.radius, held.bevel), (122.5, 60., 59., 62.));
        assert_eq!((held.frost, held.refract, held.disp, held.rim), (0., 37., 0.12, 0.55));
        assert_eq!((held.blur_center, held.blur_edge, held.shadow_opacity), (0.35, 2.2, 0.12));

        // Overshoot widens past the lens; the clear amount does not pass 1.
        let over = pressed_lens(1.3, (132., 68.), (245., 120.), 1., &SLIDER_OPTICS);
        assert!((over.hx - lerp(66., 122.5, 1.15)).abs() < 1e-4);
        assert_eq!(over.frost, 0.);
    }
}
