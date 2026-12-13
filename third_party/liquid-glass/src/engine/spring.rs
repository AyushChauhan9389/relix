//! Damped springs, stepped once per rendered frame: the motion of the web kit (`SPRINGS` and
//! `stepSpring` in its `engine.ts`), so glass overshoots and wobbles the way it does there.

use std::{
    cell::Cell,
    rc::Rc,
    time::Instant,
};

use freya_core::prelude::*;

/// `omega`: speed. `zeta`: damping ratio (1 = critical, below 1 overshoots).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

/// The web kit's springs, same numbers.
pub mod springs {
    use super::Spring;
    pub const PRESS: Spring = Spring { omega: 16., zeta: 0.6 };
    pub const HOVER_X: Spring = Spring { omega: 17., zeta: 0.42 };
    pub const HOVER_Y: Spring = Spring { omega: 12., zeta: 0.34 };
    /// A droplet separating from the body: slow, one small overshoot.
    pub const DROPLET_OUT: Spring = Spring { omega: 5., zeta: 0.72 };
    /// The droplet melting back in (pointer leaves or presses).
    pub const DROPLET_IN: Spring = Spring { omega: 13., zeta: 0.7 };
    /// A row of droplets budding off (BUD): the body pulling back, a droplet on its way out, and all of it going back in.
    pub const BUD_BODY: Spring = Spring { omega: 9., zeta: 0.6 };
    pub const BUD_OUT: Spring = Spring { omega: 10.8, zeta: 0.75 };
    pub const BUD_IN: Spring = Spring { omega: 31.46, zeta: 1. };
    pub const SLIDE: Spring = Spring { omega: 14., zeta: 0.75 };
    pub const DRAG: Spring = Spring { omega: 40., zeta: 0.999 };
}

/// One step of a damped spring, closed form (exact for any `dt`). Returns whether it settled.
pub fn step(x: &mut f32, v: &mut f32, target: f32, s: Spring, dt: f32) -> bool {
    let d = *x - target;
    if s.zeta > 0.9995 {
        let b = *v + s.omega * d;
        let e = (-s.omega * dt).exp();
        *x = target + (d + b * dt) * e;
        *v = (*v - s.omega * b * dt) * e;
    } else {
        let wd = s.omega * (1. - s.zeta * s.zeta).sqrt();
        let b = (*v + s.zeta * s.omega * d) / wd;
        let e = (-s.zeta * s.omega * dt).exp();
        let (sin, cos) = (wd * dt).sin_cos();
        let off = (d * cos + b * sin) * e;
        *x = target + off;
        *v = e * wd * (b * cos - d * sin) - s.zeta * s.omega * off;
    }
    let scale = target.abs().max(1.);
    let settled = (*x - target).abs() < 5e-4 * scale && v.abs() < 5e-3 * scale;
    if settled {
        *x = target;
        *v = 0.;
    }
    settled
}

/// A value that springs towards `target`, re-rendering the component every frame until it rests.
pub fn use_spring(target: f32, spring: Spring) -> f32 {
    use_spring_v(target, spring).0
}

/// [`use_spring`], with the spring's velocity (units per second): what squash and stretch read.
pub fn use_spring_v(target: f32, spring: Spring) -> (f32, f32) {
    let value = use_state(|| (target, 0f32));
    let (goal, kind, running) = use_hook(|| {
        (Rc::new(Cell::new(target)), Rc::new(Cell::new(spring)), Rc::new(Cell::new(false)))
    });
    let ticker = use_hook(RenderingTicker::get);

    goal.set(target);
    kind.set(spring);
    if !running.get() && value.peek().0 != target {
        running.set(true);
        let platform = Platform::get().current_window();
        let (goal, kind, running) = (goal.clone(), kind.clone(), running.clone());
        let mut value = value;
        spawn(async move {
            let mut prev = Instant::now();
            platform.send(UserEvent::RequestRedraw);
            loop {
                ticker.tick().await;
                let now = Instant::now();
                // A stalled frame must not fling the spring: cap the step like the web kit's frame.
                let dt = (now - prev).as_secs_f32().min(1. / 30.);
                prev = now;
                let (mut x, mut v) = *value.peek();
                let done = step(&mut x, &mut v, goal.get(), kind.get(), dt);
                value.set((x, v));
                if done {
                    break;
                }
                platform.send(UserEvent::RequestRedraw);
            }
            running.set(false);
        });
    }
    value()
}

/// A state stepped once per rendered frame, like the web engine's `GlassView.step`: `step(state, dt)`
/// advances it and says whether it is still moving. Wake it after changing its inputs; it runs
/// until `step` returns false. Each step re-renders the component.
pub struct Sim<T: 'static> {
    pub state: State<T>,
    running: Rc<Cell<bool>>,
    step: Rc<dyn Fn(&mut T, f32) -> bool>,
    ticker: RenderingTicker,
}

impl<T: 'static> Clone for Sim<T> {
    fn clone(&self) -> Self {
        Self { state: self.state, running: self.running.clone(), step: self.step.clone(), ticker: self.ticker.clone() }
    }
}

impl<T: 'static> PartialEq for Sim<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.running, &other.running)
    }
}

impl<T: 'static> Sim<T> {
    pub fn wake(&self) {
        if self.running.get() {
            return;
        }
        self.running.set(true);
        let platform = Platform::get().current_window();
        let this = self.clone();
        spawn(async move {
            let mut prev = Instant::now();
            platform.send(UserEvent::RequestRedraw);
            loop {
                this.ticker.tick().await;
                let now = Instant::now();
                let dt = (now - prev).as_secs_f32().min(1. / 30.);
                prev = now;
                let mut state = this.state;
                let moving = (this.step)(&mut state.write(), dt);
                if !moving {
                    break;
                }
                platform.send(UserEvent::RequestRedraw);
            }
            this.running.set(false);
        });
    }
}

pub fn use_sim<T: 'static>(init: impl FnOnce() -> T, step: impl Fn(&mut T, f32) -> bool + 'static) -> Sim<T> {
    let state = use_state(init);
    let ticker = use_hook(RenderingTicker::get);
    let (running, step) = use_hook(|| (Rc::new(Cell::new(false)), Rc::new(step) as Rc<dyn Fn(&mut T, f32) -> bool>));
    Sim { state, running, step, ticker }
}

/// The web kit's rubber band: follows `offset` freely at first, then ever more stiffly up to `limit`.
pub fn rubber_band(offset: f32, limit: f32, resistance: f32) -> f32 {
    if limit <= 0. {
        return 0.;
    }
    offset.signum() * limit * (1. - 1. / ((offset.abs() * resistance) / limit + 1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_overshoot_then_settle() {
        let (mut x, mut v, mut peak) = (0f32, 0f32, 0f32);
        let mut frames = 0;
        while !step(&mut x, &mut v, 100., springs::SLIDE, 1. / 60.) {
            peak = peak.max(x);
            frames += 1;
            assert!(frames < 600, "never settled");
        }
        assert!(peak > 100., "an underdamped spring overshoots");
        assert_eq!(x, 100.);
    }

    #[test]
    fn rubber_band_never_passes_its_limit() {
        assert_eq!(rubber_band(0., 10., 0.55), 0.);
        assert!(rubber_band(5., 10., 0.55) < 5.);
        assert!(rubber_band(10_000., 10., 0.55) < 10.);
        assert_eq!(rubber_band(-30., 10., 0.55), -rubber_band(30., 10., 0.55));
    }
}
