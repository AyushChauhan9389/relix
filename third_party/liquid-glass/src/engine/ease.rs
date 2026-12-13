//! CSS timing functions, for the kit's CSS transitions (`cubic-bezier(...)`), evaluated natively.

/// `cubic-bezier(x1, y1, x2, y2)` at progress `t` (0..1), as a browser evaluates it.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t == 0. || t == 1. {
        return t;
    }
    let curve = |a: f32, b: f32, s: f32| {
        let u = 1. - s;
        3. * u * u * s * a + 3. * u * s * s * b + s * s * s
    };
    let slope = |a: f32, b: f32, s: f32| {
        let u = 1. - s;
        3. * u * u * a + 6. * u * s * (b - a) + 3. * s * s * (1. - b)
    };
    // Find the parameter whose x is t: Newton's method, then bisection if it stalls.
    let mut s = t;
    for _ in 0..8 {
        let dx = slope(x1, x2, s);
        if dx.abs() < 1e-6 {
            break;
        }
        let next = s - (curve(x1, x2, s) - t) / dx;
        if !(0. ..=1.).contains(&next) {
            break;
        }
        s = next;
    }
    if (curve(x1, x2, s) - t).abs() > 1e-5 {
        let (mut lo, mut hi) = (0f32, 1f32);
        for _ in 0..40 {
            s = (lo + hi) / 2.;
            if curve(x1, x2, s) < t { lo = s } else { hi = s }
        }
    }
    curve(y1, y2, s)
}

/// The kit's `ease` for size transitions: `cubic-bezier(.2, .8, .2, 1)`.
pub fn ease_kit(t: f32) -> f32 {
    cubic_bezier(0.2, 0.8, 0.2, 1., t)
}

/// The quick tempo's strong ease-out: `cubic-bezier(0.23, 1, 0.32, 1)`.
pub fn ease_strong(t: f32) -> f32 {
    cubic_bezier(0.23, 1., 0.32, 1., t)
}

/// CSS `ease-out`: `cubic-bezier(0, 0, .58, 1)`.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(0., 0., 0.58, 1., t)
}

/// engine.ts `smooth`: smoothstep from a to b.
pub fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_matches_known_points() {
        // `linear` as a bezier is the identity.
        for t in [0.1, 0.5, 0.9] {
            assert!((cubic_bezier(0., 0., 1., 1., t) - t).abs() < 1e-4);
        }
        // CSS `ease` (0.25, 0.1, 0.25, 1) at 0.5 is 0.8024 in every browser.
        assert!((cubic_bezier(0.25, 0.1, 0.25, 1., 0.5) - 0.8024).abs() < 1e-3);
        assert_eq!(ease_kit(0.), 0.);
        assert_eq!(ease_kit(1.), 1.);
    }
}
