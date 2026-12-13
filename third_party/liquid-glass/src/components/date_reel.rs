//! Spin.
//!
//! GlassDateReel, ported from the web kit's `glass-date-reel.tsx` (MIT) statement for statement: a
//! date and time picker of wheels that turn like a drum through one band across them.
//!
//! ```text
//!        Sep   24   2026    8   55   AM
//!      ( Oct   25   2027    9   00   PM )      <- the band: one quiet fill across every reel
//!        Nov   26   2028   10   05
//! ```
//!
//! Flick a reel and it glides on and lands on an entry; drag it past its first or last entry and it
//! stretches and comes back; a tap above or below the band turns that entry in; the wheel turns it
//! too. The month, the day, the hour and the minute go round; the year and AM/PM end. The band is
//! not glass: a flat fill, no engine, no picture of the page. Above it, a sharp copy of the reels
//! shows what the band holds.
//!
//! On the web every reel is a segment of UI SDK's Date Input (Time Input with `mode="time"`). Here
//! each reel is a focusable spinbutton that does what that segment does: the arrow keys and Page
//! Up/Down step it, Home and End go to its ends, typed digits set it, Left and Right move between
//! reels, and the value is the same ISO string (`"2026-12-10T09:00"`, `"2026-12-10"`, `"09:00"`).

use std::{
    cell::RefCell,
    f32::consts::PI,
    rc::Rc,
    time::{Duration, Instant},
};

use freya::prelude::*;

use crate::engine::{Spring, cubic_bezier, rubber_band, step as step_spring, use_sim};

/// The reels' geometry and motion, in rows (one row = `row` px). Measured on Arc UI's Date reel:
/// do not tune casually. Same numbers as the web's `DATE_REEL`.
#[derive(Clone, Copy, Debug)]
pub struct DateReelNumbers {
    pub row: f32,
    /// A row turns the drum this far (radians: 20°).
    pub angle: f32,
    /// The drum's radius, in rows.
    pub radius: f32,
    /// How far the eye is, in radii (the perspective that narrows a row as it turns away).
    pub depth: f32,
    /// A row's opacity is cos(angle)^fade.
    pub fade: f32,
    /// px the finger moves for one row (about a row of the drum's arc at the band).
    pub drag: f32,
    /// A flick glides on with velocity × e^(−friction·t), and lands on the entry it reaches.
    pub friction: f32,
    /// A reel let go or stepped by a key settles on this spring.
    pub spring: Spring,
    /// A value set from outside (the controller, a reset) turns the reels on this softer one.
    pub set: Spring,
    /// Past its first or last entry a reel follows the finger through rubber_band(d, limit, resistance).
    pub stretch_limit: f32,
    pub stretch_resistance: f32,
    /// px of a wheel's deltaY for one row, followed on a stiffer spring (`wheel_spring`).
    pub wheel: f32,
    pub wheel_spring: Spring,
    /// Seconds between two reels setting off together (the way in, a value set from outside).
    pub stagger: f32,
    /// Rows each reel turns on its way in (one more for each reel after the first).
    pub intro: i32,
    /// The reels' fade on their way in: its length, its curve (`cubic-bezier`), and how long after
    /// its start the reel turns.
    pub reveal_duration: f32,
    pub reveal_ease: [f32; 4],
    pub reveal_turn: f32,
}

pub const DATE_REEL: DateReelNumbers = DateReelNumbers {
    row: 36.,
    angle: 20. * PI / 180.,
    radius: 3.36,
    depth: 4.,
    fade: 1.5,
    drag: 42.,
    friction: 3.,
    spring: Spring { omega: 17.5, zeta: 1.04 },
    set: Spring { omega: 12.75, zeta: 1.04 },
    stretch_limit: 3.,
    stretch_resistance: 0.5,
    wheel: 60.,
    wheel_spring: Spring { omega: 52.5, zeta: 1.18 },
    stagger: 0.07,
    intro: 6,
    reveal_duration: 0.36,
    reveal_ease: [0.22, 1., 0.36, 1.],
    reveal_turn: 0.12,
};

// Rows drawn on each side of the band: past 4, a row has turned away (its angle passes 90°).
const SIDE: i32 = 5;

/// Which reels: date and time (default), the date alone, or the time alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DateReelMode {
    #[default]
    DateTime,
    Date,
    Time,
}

/// UI SDK's segment types (the editable ones).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Type {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    DayPeriod,
}

/// One editable segment as UI SDK hands it to the render function.
#[derive(Clone, PartialEq, Debug)]
struct Segment {
    ty: Type,
    value: Option<i32>,
    min: i32,
    max: i32,
}

/// The names UI SDK and `Intl` give a locale. Only English and Turkish (the kit's two languages).
#[derive(Clone, PartialEq, Debug)]
struct Locale {
    months: [&'static str; 12],
    periods: [&'static str; 2],
    /// The date's order: month first (en-US) or day first (tr).
    month_first: bool,
    hour12: bool,
}

impl Locale {
    fn of(tag: Option<&str>) -> Self {
        if tag.is_some_and(|t| t.to_ascii_lowercase().starts_with("tr")) {
            Self {
                months: ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"],
                periods: ["ÖÖ", "ÖS"],
                month_first: false,
                hour12: false,
            }
        } else {
            Self {
                months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
                periods: ["AM", "PM"],
                month_first: true,
                hour12: true,
            }
        }
    }
}

/// What a reel shows: its entries (min + i × step, i < count), whether it goes round, and their names.
#[derive(Clone, PartialEq, Debug)]
struct Spec {
    ty: Type,
    min: i32,
    count: i32,
    step: i32,
    cyclic: bool,
    names: Vec<&'static str>,
    two_digits: bool,
}

impl Spec {
    fn label(&self, v: i32) -> String {
        match self.ty {
            Type::Month => self.names.get((v - 1) as usize).copied().unwrap_or("").to_string(),
            Type::DayPeriod => self.names.get(v as usize).copied().unwrap_or("").to_string(),
            Type::Year => v.to_string(),
            _ if self.two_digits => pad2(v),
            _ => v.to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Motion {
    Rest,
    Drag,
    Glide,
    Spring,
    Wheel,
}

#[derive(Clone, Debug)]
struct Drag {
    y0: f32,
    pos0: f32,
    samples: Vec<(Instant, f32)>,
    moved: f32,
}

#[derive(Clone, Debug)]
struct Reel {
    spec: Spec,
    /// Position in entries (fractional while it turns; a cyclic reel's may leave 0…count, its names go round).
    pos: f32,
    /// The entry the reel was last sent to (an index), and the value UI SDK holds for it.
    target: i32,
    value: Option<i32>,
    motion: Motion,
    /// The web's `spring: { x, v }`.
    x: f32,
    v: f32,
    /// The spring it settles on (DATE_REEL.spring, or DATE_REEL.set for a value set from outside).
    pace: Spring,
    /// Glide: the rate the remaining distance falls at (per second).
    rate: f32,
    /// Seconds before its motion starts (a stagger).
    wait: f32,
    /// The motion is the user's: commit the entry it lands on.
    commit: bool,
    wheel_target: f32,
    wheel_idle: f32,
    drag: Option<Drag>,
    /// The reel's box on screen (top, height): what a tap is measured from.
    top: f32,
    height: f32,
    /// Its widest entry (the sizer's width): what its rows are laid across.
    width: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Intro {
    Wait,
    Play,
    Done,
}

/// JavaScript's `Math.round` (halves go up, also below zero).
fn js_round(x: f32) -> f32 {
    (x + 0.5).floor()
}

fn modi(a: i32, n: i32) -> i32 {
    a.rem_euclid(n)
}

fn pad2(v: i32) -> String {
    format!("{v:02}")
}

fn index(spec: &Spec, value: i32) -> i32 {
    js_round((value - spec.min) as f32 / spec.step as f32) as i32
}

fn value_at(spec: &Spec, i: i32) -> i32 {
    spec.min + (if spec.cyclic { modi(i, spec.count) } else { i.clamp(0, spec.count - 1) }) * spec.step
}

/// The entry a reel would land on from where it is (clamped when it ends).
fn land(spec: &Spec, at: f32) -> i32 {
    let i = js_round(at) as i32;
    if spec.cyclic { i } else { i.clamp(0, spec.count - 1) }
}

/// A row `off` entries from the band, laid on the drum: (its y from the band, its scale x and y,
/// its opacity), or None once it has turned away. The web's CSS transform
/// `translate3d(0, R·sinθ, 0) scale(p, p·cosθ)` and `opacity: cos^fade`.
fn drum_row(off: f32) -> Option<(f32, f32, f32, f32)> {
    let n = DATE_REEL;
    let r = n.radius * n.row;
    let d = n.depth * r;
    let theta = off * n.angle;
    if theta.abs() >= PI / 2. - 1e-3 {
        return None;
    }
    let cos = theta.cos();
    let p = d / (d + r * (1. - cos));
    Some((r * theta.sin(), p, p * cos, cos.powf(n.fade)))
}

/// Where a dragged reel is with the finger `raw` entries on: free on a reel that goes round, through
/// the rubber band past the first or last entry of one that ends.
fn stretched(spec: &Spec, raw: f32) -> f32 {
    let (limit, resistance) = (DATE_REEL.stretch_limit, DATE_REEL.stretch_resistance);
    let last = (spec.count - 1) as f32;
    if spec.cyclic {
        raw
    } else if raw < 0. {
        -rubber_band(-raw, limit, resistance)
    } else if raw > last {
        last + rubber_band(raw - last, limit, resistance)
    } else {
        raw
    }
}

impl Reel {
    fn new(spec: Spec, at: i32, value: Option<i32>) -> Self {
        Self {
            spec,
            pos: at as f32,
            target: at,
            value,
            motion: Motion::Rest,
            x: at as f32,
            v: 0.,
            pace: DATE_REEL.spring,
            rate: DATE_REEL.friction,
            wait: 0.,
            commit: false,
            wheel_target: at as f32,
            wheel_idle: 0.,
            drag: None,
            top: 0.,
            height: 0.,
            width: 0.,
        }
    }

    /// Sends the reel to an entry on the spring, from where it is and as fast as it goes.
    fn settle(&mut self, target: i32, commit: bool, wait: f32, pace: Spring) {
        self.target = target;
        self.pace = pace;
        self.commit = commit;
        self.wait = wait;
        self.motion = Motion::Spring;
        self.x = self.pos;
    }

    fn step(&mut self, dt: f32, commits: &mut Vec<(Type, i32)>) -> bool {
        if self.motion == Motion::Rest || self.motion == Motion::Drag {
            return false;
        }
        if self.wait > 0. {
            self.wait -= dt;
            return true;
        }
        if self.motion == Motion::Glide {
            let left = (self.target as f32 - self.pos) * (-self.rate * dt).exp();
            self.pos = self.target as f32 - left;
            self.v = self.rate * left;
            if left.abs() < 0.002 {
                self.pos = self.target as f32;
                return self.rest(commits);
            }
            return true;
        }
        if self.motion == Motion::Wheel {
            self.wheel_idle += dt;
            if self.wheel_idle > 0.15 {
                self.wheel_target = land(&self.spec, self.wheel_target) as f32;
            }
            let moving = !step_spring(&mut self.x, &mut self.v, self.wheel_target, DATE_REEL.wheel_spring, dt);
            self.pos = self.x;
            if !moving && self.wheel_idle > 0.15 {
                self.target = self.wheel_target as i32;
                return self.rest(commits);
            }
            return true;
        }
        let moving = !step_spring(&mut self.x, &mut self.v, self.target as f32, self.pace, dt);
        self.pos = self.x;
        moving || !self.rest(commits)
    }

    /// The reel has landed: keep its position small, and hand the value the entry if the user turned it there.
    fn rest(&mut self, commits: &mut Vec<(Type, i32)>) -> bool {
        self.motion = Motion::Rest;
        self.v = 0.;
        if self.spec.cyclic {
            let wrapped = modi(self.target, self.spec.count);
            self.pos += (wrapped - self.target) as f32;
            self.target = wrapped;
        }
        self.x = self.pos;
        if self.commit {
            self.commit = false;
            let value = value_at(&self.spec, self.target);
            if Some(value) != self.value {
                self.value = Some(value);
                commits.push((self.spec.ty, value));
            }
        }
        false
    }

    /// The finger moved to `y`: one row per row of arc at the band, the drum's face moves with it.
    fn drag_to(&mut self, y: f32, now: Instant) {
        let Some(drag) = &mut self.drag else { return };
        drag.moved = drag.moved.max((y - drag.y0).abs());
        drag.samples.push((now, y));
        if drag.samples.len() > 8 {
            drag.samples.remove(0);
        }
        let raw = drag.pos0 - (y - drag.y0) / DATE_REEL.drag;
        self.pos = stretched(&self.spec, raw);
    }

    /// The finger let go at `y`. Returns whether the reel moves on.
    fn release(&mut self, y: f32, now: Instant) -> bool {
        let Some(drag) = self.drag.take() else { return false };
        let n = DATE_REEL;
        // A tap off the band turns the entry that was tapped in.
        if drag.moved < 4. {
            let r = n.radius * n.row;
            let at = ((y - (self.top + self.height / 2.)) / r).clamp(-1., 1.);
            let rows = at.asin() / n.angle;
            self.settle(land(&self.spec, self.pos + rows), true, 0., n.spring);
            return true;
        }
        // The finger's speed over its last moves (60 ms), in entries a second: none if it had stopped.
        let recent: Vec<_> = drag.samples.iter().filter(|s| now.duration_since(s.0) < Duration::from_millis(60)).collect();
        let v = match (recent.first(), recent.last()) {
            (Some(first), Some(end)) => {
                let span = end.0.duration_since(first.0).as_secs_f32();
                if span > 0.004 { -((end.1 - first.1) / n.drag) / span } else { 0. }
            }
            _ => 0.,
        };
        self.fling(v);
        true
    }

    /// Let go at `v` entries a second.
    fn fling(&mut self, v: f32) {
        let n = DATE_REEL;
        self.v = v;
        let past = !self.spec.cyclic && (self.pos < 0. || self.pos > (self.spec.count - 1) as f32);
        if !past && v.abs() > 0.5 {
            // A flick glides on and slows by friction; it lands on the entry it reaches, and the glide
            // is reshaped a little so that it ends there exactly.
            let target = land(&self.spec, self.pos + v / n.friction);
            let rate = v / (target as f32 - self.pos);
            if rate > 1. && rate < 8. {
                self.target = target;
                self.rate = rate;
                self.motion = Motion::Glide;
                self.commit = true;
                self.wait = 0.;
                return;
            }
            self.settle(target, true, 0., n.spring);
            self.v = v;
            return;
        }
        self.settle(land(&self.spec, self.pos), true, 0., n.spring);
    }

    /// A wheel turned `dy` px (the web's deltaY: down is positive).
    fn wheel(&mut self, dy: f32) {
        if self.motion != Motion::Wheel {
            self.wheel_target = if self.motion == Motion::Rest { self.target as f32 } else { self.pos };
            self.x = self.pos;
        }
        self.motion = Motion::Wheel;
        self.commit = true;
        self.wait = 0.;
        self.wheel_idle = 0.;
        self.wheel_target += dy / DATE_REEL.wheel;
        if !self.spec.cyclic {
            self.wheel_target = self.wheel_target.clamp(0., (self.spec.count - 1) as f32);
        }
    }
}

/// All the reels of one picker, and what the one loop that turns them needs.
struct Reels {
    reels: Vec<Reel>,
    /// When a key last went down in a reel: a value that changes just after it is the key's.
    key_at: Option<Instant>,
    commits: Vec<(Type, i32)>,
    /// The segments, mode and controller of the last render (the web's `segmentsRef` and `commit`).
    segments: Vec<Segment>,
    mode: DateReelMode,
    ctl: Option<DateReelController>,
    /// The segments the reels last turned to.
    seen: Vec<Segment>,
    intro: Intro,
    /// Seconds since the way in began.
    played: f32,
    /// Reels focused by a press (no focus ring until a key), the reel that has focus, digits typed in it.
    pressed: Vec<Type>,
    focus: Option<Type>,
    typed: String,
    dragging: bool,
    /// The picker's width: the band's.
    width: f32,
}

impl Reels {
    fn new(intro: bool) -> Self {
        Self {
            reels: vec![],
            key_at: None,
            commits: vec![],
            segments: vec![],
            mode: DateReelMode::DateTime,
            ctl: None,
            seen: vec![],
            intro: if intro { Intro::Wait } else { Intro::Done },
            played: 0.,
            pressed: vec![],
            focus: None,
            typed: String::new(),
            dragging: false,
            width: 0.,
        }
    }

    fn get(&mut self, ty: Type) -> Option<&mut Reel> {
        self.reels.iter_mut().find(|r| r.spec.ty == ty)
    }

    fn frame(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0., 0.05);
        let mut moving = false;
        for reel in &mut self.reels {
            if reel.step(dt, &mut self.commits) {
                moving = true;
            }
        }
        if self.intro == Intro::Play {
            self.played += dt;
            // Keep the frames coming until the last reel has faded in.
            let n = DATE_REEL;
            if self.played < self.reels.len() as f32 * n.stagger + n.reveal_duration {
                moving = true;
            }
        }
        moving
    }

    /// The fade of a reel on its way in, after the reels before it (the web's CSS opacity transition).
    fn fade(&self, order: usize) -> f32 {
        let n = DATE_REEL;
        match self.intro {
            Intro::Wait => 0.,
            Intro::Done => 1.,
            Intro::Play => {
                let t = ((self.played - order as f32 * n.stagger) / n.reveal_duration).clamp(0., 1.);
                let [x1, y1, x2, y2] = n.reveal_ease;
                cubic_bezier(x1, y1, x2, y2, t)
            }
        }
    }

    /// The way in: each reel turns in from DATE_REEL.intro rows back (a reel that ends comes from
    /// its other end), one after another, as it fades in.
    fn play(&mut self) {
        let n = DATE_REEL;
        for (order, reel) in self.reels.iter_mut().enumerate() {
            let order = order as i32;
            let spec = &reel.spec;
            let to = reel.target;
            let mut from = to - n.intro - order;
            if !spec.cyclic && from < 0 {
                from = if to + n.intro + order < spec.count {
                    to + n.intro + order
                } else if to == 0 {
                    (spec.count - 1).min(1)
                } else {
                    0
                };
            }
            reel.pos = from as f32;
            reel.motion = Motion::Glide;
            reel.rate = n.friction;
            reel.wait = order as f32 * n.stagger + n.reveal_turn;
            reel.commit = false;
        }
        self.intro = Intro::Play;
        self.played = 0.;
    }

    /// The reels' models kept up to date with the segments (the web's two layout effects). Returns
    /// whether a reel was sent moving.
    fn sync(&mut self, segments: &[Segment], locale: &Locale, step: i32, years: (i32, i32)) -> bool {
        // ReelColumn: the reel's model, made once, its entries kept up to date (a month changes the days).
        self.reels.retain(|r| segments.iter().any(|s| s.ty == r.spec.ty));
        for s in segments {
            let spec = spec_of(s, locale, step, years);
            let raw = s.value.map_or(0, |v| index(&spec, v));
            let at = if spec.cyclic { raw } else { raw.clamp(0, spec.count - 1) };
            match self.get(s.ty) {
                None => self.reels.push(Reel::new(spec, at, s.value)),
                Some(reel) if reel.spec != spec => {
                    let resting = reel.motion == Motion::Rest;
                    reel.spec = spec;
                    if resting {
                        reel.pos = at as f32;
                        reel.target = at;
                        reel.x = at as f32;
                    }
                }
                _ => {}
            }
        }
        // ReelRow: a value that changed from outside the reels (a key, a typed digit, the controller,
        // a month that shortens the day) turns the reels to it on the spring, the shorter way round,
        // one after another. A key or a typed digit turns them on the spring a release lands on; the
        // controller, on a softer one.
        if self.seen == segments {
            return false;
        }
        self.seen = segments.to_vec();
        let pace = if self.key_at.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) { DATE_REEL.spring } else { DATE_REEL.set };
        let mut order = 0;
        let mut woke = false;
        for s in segments {
            let Some(reel) = self.get(s.ty) else { continue };
            let Some(value) = s.value else { continue };
            // A value past a reel that ends (a year typed outside its wheel) holds the reel at its end.
            let spec = &reel.spec;
            let want = if spec.cyclic { index(spec, value) } else { index(spec, value).clamp(0, spec.count - 1) };
            let current = if spec.cyclic { modi(reel.target, spec.count) } else { reel.target };
            reel.value = Some(value);
            if want == current || reel.motion == Motion::Drag {
                continue;
            }
            let mut to = want;
            if spec.cyclic {
                let n = spec.count;
                let mut d = modi(want - current, n);
                if d as f32 > n as f32 / 2. {
                    d -= n;
                }
                to = reel.target + d;
            }
            reel.settle(to, false, order as f32 * DATE_REEL.stagger, pace);
            order += 1;
            woke = true;
        }
        woke
    }

    /// The segments as the reels last saw them (for composing a value from a key the reel took over).
    fn reel_segments(&self) -> Vec<Segment> {
        self.reels
            .iter()
            .map(|r| Segment { ty: r.spec.ty, value: r.value, min: r.spec.min, max: r.spec.min + (r.spec.count - 1) * r.spec.step })
            .collect()
    }
}

/// The names of a type's entries in this locale.
fn spec_of(segment: &Segment, locale: &Locale, step: i32, years: (i32, i32)) -> Spec {
    let ty = segment.ty;
    let spec = |min, count, step, cyclic, names: Vec<&'static str>, two_digits| Spec { ty, min, count, step, cyclic, names, two_digits };
    match ty {
        Type::Month => spec(1, 12, 1, true, locale.months.to_vec(), false),
        Type::Year => spec(years.0, years.1 - years.0 + 1, 1, false, vec![], false),
        Type::DayPeriod => spec(0, 2, 1, false, locale.periods.to_vec(), false),
        _ => {
            let s = if ty == Type::Minute { step } else { 1 };
            let two = ty == Type::Minute || (ty == Type::Hour && segment.min == 0);
            spec(segment.min, (segment.max - segment.min) / s + 1, s, true, vec![], two)
        }
    }
}

/// A value's fields, as UI SDK reads `"2026-12-10T09:00"`, `"2026-12-10"` or `"09:00"`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Fields {
    date: Option<(i32, i32, i32)>,
    time: Option<(i32, i32)>,
}

fn parse(value: &str) -> Option<Fields> {
    let num = |s: &str| s.parse::<i32>().ok();
    let time = |s: &str| {
        let mut p = s.split(':');
        let (h, m) = (num(p.next()?)?, num(p.next()?)?);
        ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
    };
    let date = |s: &str| {
        let mut p = s.split('-');
        let (y, m, d) = (num(p.next()?)?, num(p.next()?)?, num(p.next()?)?);
        ((1..=12).contains(&m) && d >= 1 && d <= days_in(y, m)).then_some((y, m, d))
    };
    match value.split_once('T') {
        Some((d, t)) => Some(Fields { date: Some(date(d)?), time: Some(time(t)?) }),
        None if value.contains(':') => Some(Fields { date: None, time: Some(time(value)?) }),
        None => Some(Fields { date: Some(date(value)?), time: None }),
    }
}

/// UI SDK's editable segments for a value: their order in the locale, their ranges.
fn segments_of(mode: DateReelMode, fields: Option<Fields>, hour12: bool, locale: &Locale) -> Vec<Segment> {
    let date = fields.and_then(|f| f.date);
    let time = fields.and_then(|f| f.time);
    let seg = |ty, value, min, max| Segment { ty, value, min, max };
    let mut out = vec![];
    if mode != DateReelMode::Time {
        let month = seg(Type::Month, date.map(|d| d.1), 1, 12);
        let day = seg(Type::Day, date.map(|d| d.2), 1, date.map_or(31, |d| days_in(d.0, d.1)));
        if locale.month_first {
            out.extend([month, day]);
        } else {
            out.extend([day, month]);
        }
        out.push(seg(Type::Year, date.map(|d| d.0), 1, 9999));
    }
    if mode != DateReelMode::Date {
        let hour = time.map(|t| t.0);
        if hour12 {
            out.push(seg(Type::Hour, hour.map(|h| if h % 12 == 0 { 12 } else { h % 12 }), 1, 12));
        } else {
            out.push(seg(Type::Hour, hour, 0, 23));
        }
        out.push(seg(Type::Minute, time.map(|t| t.1), 0, 59));
        if hour12 {
            out.push(seg(Type::DayPeriod, hour.map(|h| (h >= 12) as i32), 0, 1));
        }
    }
    out
}

/// The ISO value for these segments with one of them changed (empty ones take now).
fn compose(segments: &[Segment], mode: DateReelMode, change: Option<(Type, i32)>, now: LocalTime) -> String {
    let f = |t: Type| match change {
        Some((ty, v)) if ty == t => Some(v),
        _ => segments.iter().find(|s| s.ty == t).and_then(|s| s.value),
    };
    let has = |t: Type| segments.iter().any(|s| s.ty == t);
    let (h, now_h) = (f(Type::Hour), now.hour as i32);
    let hour24 = if !has(Type::Hour) {
        0
    } else if has(Type::DayPeriod) {
        let h12 = if now_h % 12 == 0 { 12 } else { now_h % 12 };
        h.unwrap_or(h12) % 12 + if f(Type::DayPeriod).unwrap_or((now_h >= 12) as i32) == 1 { 12 } else { 0 }
    } else {
        h.unwrap_or(now_h)
    };
    let time = format!("{}:{}", pad2(hour24), pad2(f(Type::Minute).unwrap_or(0)));
    if mode == DateReelMode::Time {
        return time;
    }
    let year = f(Type::Year).unwrap_or(now.year);
    let month = f(Type::Month).unwrap_or(now.month as i32);
    let day = f(Type::Day).unwrap_or(now.day as i32).min(days_in(year, month));
    let date = format!("{year:04}-{}-{}", pad2(month), pad2(day));
    if mode == DateReelMode::Date { date } else { format!("{date}T{time}") }
}

/// Now, as the value of this mode, on the minute step.
fn now_value(mode: DateReelMode, step: i32, now: LocalTime) -> String {
    let mut d = now;
    let total = d.hour as i32 * 60 + js_round(d.minute as f32 / step as f32) as i32 * step;
    if total >= 24 * 60 {
        d = d.plus_days(1);
    }
    let total = total % (24 * 60);
    let time = format!("{}:{}", pad2(total / 60), pad2(total % 60));
    let date = format!("{}-{}-{}", d.year, pad2(d.month as i32), pad2(d.day as i32));
    match mode {
        DateReelMode::Time => time,
        DateReelMode::Date => date,
        DateReelMode::DateTime => format!("{date}T{time}"),
    }
}

fn days_in(year: i32, month: i32) -> i32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A local date and time on this machine's clock (what the web reads from `new Date()`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl LocalTime {
    #[cfg(windows)]
    pub fn now() -> Self {
        // SYSTEMTIME: year, month, day of week, day, hour, minute, second, milliseconds.
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(time: *mut [u16; 8]);
        }
        let mut t = [0u16; 8];
        unsafe { GetLocalTime(&mut t) };
        Self { year: t[0] as i32, month: t[1] as u32, day: t[3] as u32, hour: t[4] as u32, minute: t[5] as u32 }
    }

    // shortcut: UTC off Windows (std reads no time zone); read the zone once a time crate is a dependency.
    #[cfg(not(windows))]
    pub fn now() -> Self {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
        let s = secs.rem_euclid(86_400);
        Self { year, month, day, hour: (s / 3600) as u32, minute: (s % 3600 / 60) as u32 }
    }

    /// The same time `n` days on.
    pub fn plus_days(self, n: i64) -> Self {
        let (year, month, day) = civil_from_days(days_from_civil(self.year, self.month, self.day) + n);
        Self { year, month, day, ..self }
    }

    /// 0 is Sunday, as `Date.getDay()`.
    pub fn weekday(self) -> u32 {
        (days_from_civil(self.year, self.month, self.day) + 4).rem_euclid(7) as u32
    }
}

// Howard Hinnant's days from 1970-01-01 and back.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m, d)
}

/// The picker's value, to set it from elsewhere: the reels turn to it (UI SDK's
/// `createDateInputController()`). Make it in a component: `use_hook(DateReelController::new)`.
#[derive(Clone)]
pub struct DateReelController {
    /// None until a value is set: the picker's own start value holds.
    value: State<Option<Option<String>>>,
    start: Rc<RefCell<Option<String>>>,
    on_change: Rc<RefCell<Option<EventHandler<Option<String>>>>>,
}

impl PartialEq for DateReelController {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value && Rc::ptr_eq(&self.on_change, &other.on_change)
    }
}

impl DateReelController {
    pub fn new() -> Self {
        Self { value: State::create(None), start: Rc::default(), on_change: Rc::default() }
    }

    /// Sets the value (an ISO string, or None to clear it). False if it cannot be read.
    pub fn set_value(&self, value: Option<String>) -> bool {
        if value.as_deref().is_some_and(|v| parse(v).is_none()) {
            return false;
        }
        if self.get_value() == value {
            return true;
        }
        let mut state = self.value;
        state.set(Some(value.clone()));
        let on_change = self.on_change.borrow().clone();
        if let Some(f) = on_change {
            f.call(value);
        }
        true
    }

    pub fn get_value(&self) -> Option<String> {
        self.value.peek().clone().unwrap_or_else(|| self.start.borrow().clone())
    }

    fn read(&self) -> Option<String> {
        self.value.read().clone().unwrap_or_else(|| self.start.borrow().clone())
    }
}

impl Default for DateReelController {
    fn default() -> Self {
        Self::new()
    }
}

/// A date and time picker of wheels that turn through one band across them.
///
/// ```rust, ignore
/// GlassDateReel::new().a11y_label("Send at").default_value("2026-12-10T09:00")
/// GlassDateReel::new().mode(DateReelMode::Date).min("2026-01-01").max("2027-12-31")
/// GlassDateReel::new().mode(DateReelMode::Time).minute_step(5).hour_cycle(24)
/// ```
#[derive(Clone, PartialEq)]
pub struct GlassDateReel {
    mode: DateReelMode,
    value: Option<Option<String>>,
    default_value: Option<Option<String>>,
    on_value_change: Option<EventHandler<Option<String>>>,
    min: Option<String>,
    max: Option<String>,
    hour_cycle: Option<u8>,
    locale: Option<String>,
    minute_step: i32,
    intro: bool,
    disabled: bool,
    read_only: bool,
    controller: Option<DateReelController>,
    label: Option<String>,
    light: bool,
    key: DiffKey,
}

impl GlassDateReel {
    pub fn new() -> Self {
        Self {
            mode: DateReelMode::DateTime,
            value: None,
            default_value: None,
            on_value_change: None,
            min: None,
            max: None,
            hour_cycle: None,
            locale: None,
            minute_step: 1,
            intro: true,
            disabled: false,
            read_only: false,
            controller: None,
            label: None,
            light: false,
            key: DiffKey::None,
        }
    }

    /// Which reels: date and time (default), the date alone, or the time alone.
    pub fn mode(mut self, mode: DateReelMode) -> Self {
        self.mode = mode;
        self
    }

    /// The value: `"2026-12-10T09:00"`, `"2026-12-10"` or `"09:00"`. Pass it to control the picker.
    pub fn value(mut self, value: Option<String>) -> Self {
        self.value = Some(value);
        self
    }

    /// The value it starts with when uncontrolled. Left out, the reels start at now.
    pub fn default_value(mut self, value: impl Into<Option<String>>) -> Self {
        self.default_value = Some(value.into());
        self
    }

    /// Runs once a reel has come to rest on a new entry, and on every change from the keyboard.
    pub fn on_value_change(mut self, f: impl Into<EventHandler<Option<String>>>) -> Self {
        self.on_value_change = Some(f.into());
        self
    }

    /// The earliest value (ISO). Also where the year reel begins (default: 100 years back).
    pub fn min(mut self, min: impl Into<String>) -> Self {
        self.min = Some(min.into());
        self
    }

    /// The latest value (ISO). Also where the year reel ends (default: 20 years ahead).
    pub fn max(mut self, max: impl Into<String>) -> Self {
        self.max = Some(max.into());
        self
    }

    /// A 12 or 24 hour clock. Defaults to the locale's.
    pub fn hour_cycle(mut self, hours: u8) -> Self {
        self.hour_cycle = Some(hours);
        self
    }

    /// The language for the reels' order, month names and AM/PM: English (default) or Turkish (`"tr"`).
    pub fn locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = Some(locale.into());
        self
    }

    /// Minutes between two entries of the minute reel: 1 (default), 5, 10, 15 or 30.
    pub fn minute_step(mut self, step: u8) -> Self {
        self.minute_step = step.max(1) as i32;
        self
    }

    /// The reels turn in, one after another, the first time the picker is seen. Default `true`.
    pub fn intro(mut self, intro: bool) -> Self {
        self.intro = intro;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// To set the value from elsewhere: the reels turn to it.
    pub fn controller(mut self, controller: DateReelController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// The picker's accessible name (the web's `aria-label`).
    pub fn a11y_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The light theme's colours (the web's default, without `dark:`). Dark by default.
    pub fn light(mut self, light: bool) -> Self {
        self.light = light;
        self
    }
}

impl Default for GlassDateReel {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyExt for GlassDateReel {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

/// UI SDK's segment keys: the arrows and Page Up/Down step a segment round its range, Home and End
/// go to its ends, digits type it, `a` and `p` pick AM or PM. Returns the new value.
fn segment_key(seg: &Segment, key: &Key, typed: &mut String) -> (Option<i32>, bool) {
    let span = seg.max - seg.min + 1;
    let cycle = |v: i32| seg.min + modi(v - seg.min, span);
    let page = match seg.ty {
        Type::Year => 5,
        Type::Month | Type::Hour => 2,
        Type::Day => 7,
        Type::Minute => 15,
        Type::DayPeriod => 1,
    };
    let v = seg.value;
    let stepped = |by: i32| Some(v.map_or(if by > 0 { seg.min } else { seg.max }, |v| cycle(v + by)));
    match key {
        Key::Named(NamedKey::ArrowUp) => (stepped(1), false),
        Key::Named(NamedKey::ArrowDown) => (stepped(-1), false),
        Key::Named(NamedKey::PageUp) => (stepped(page), false),
        Key::Named(NamedKey::PageDown) => (stepped(-page), false),
        Key::Named(NamedKey::Home) => (Some(seg.min), false),
        Key::Named(NamedKey::End) => (Some(seg.max), false),
        Key::Character(c) if seg.ty == Type::DayPeriod => match c.to_lowercase().as_str() {
            "a" => (Some(0), true),
            "p" => (Some(1), true),
            _ => (None, false),
        },
        Key::Character(c) if c.len() == 1 && c.as_bytes()[0].is_ascii_digit() => {
            // Digits gather until no further digit could fit, then focus moves on.
            let mut next = format!("{typed}{c}");
            let mut n: i32 = next.parse().unwrap_or(0);
            if n > seg.max {
                next = c.clone();
                n = next.parse().unwrap_or(0);
            }
            let full = n * 10 > seg.max || next.len() >= seg.max.to_string().len();
            *typed = if full { String::new() } else { next };
            ((n >= seg.min).then_some(n), full)
        }
        _ => (None, false),
    }
}

impl Component for GlassDateReel {
    fn render(&self) -> impl IntoElement {
        let n = DATE_REEL;
        let mode = self.mode;
        let (disabled, read_only, step) = (self.disabled, self.read_only, self.minute_step);
        let own = use_hook(DateReelController::new);
        let ctl = self.controller.clone().unwrap_or(own);
        let reels = use_hook(|| Rc::new(RefCell::new(Reels::new(self.intro))));
        let ids = use_hook(|| (0..6).map(|_| AccessibilityId::new_unique()).collect::<Vec<_>>());
        let sim = use_sim(|| 0u32, {
            let reels = reels.clone();
            move |tick: &mut u32, dt: f32| {
                *tick = tick.wrapping_add(1);
                frame(&reels, dt)
            }
        });
        // Each frame of the loop draws the reels anew.
        let _ = *sim.state.read();
        let start = use_hook(|| {
            if self.value.is_none() && self.default_value.is_none() {
                Some(now_value(mode, step, LocalTime::now()))
            } else {
                self.default_value.clone().flatten()
            }
        });

        *ctl.start.borrow_mut() = start;
        *ctl.on_change.borrow_mut() = self.on_value_change.clone();
        let shown = match &self.value {
            Some(v) => v.clone(),
            None => ctl.read(),
        };
        let locale = Locale::of(self.locale.as_deref());
        let hour12 = self.hour_cycle.map_or(locale.hour12, |h| h == 12);
        let segments = segments_of(mode, shown.as_deref().and_then(parse), hour12, &locale);
        let this_year = LocalTime::now().year;
        let year_of = |v: &Option<String>, or: i32| v.as_ref().and_then(|v| v.get(..4)?.parse::<i32>().ok()).filter(|y| *y != 0).unwrap_or(or);
        let years = (year_of(&self.min, this_year - 100), year_of(&self.max, this_year + 20));
        // UI SDK's data-invalid: a value outside min and max.
        let invalid = shown.as_deref().is_some_and(|v| {
            let cut = |b: &str| &v[..v.len().min(b.len())];
            self.min.as_deref().is_some_and(|m| cut(m) < m) || self.max.as_deref().is_some_and(|m| cut(m) > m)
        });

        let focused = *Platform::get().current_window().focused_accessibility_id.read();
        let focus = segments.iter().zip(&ids).find(|(_, id)| **id == focused).map(|(s, _)| s.ty);
        let woke = {
            let mut r = reels.borrow_mut();
            r.mode = mode;
            r.ctl = Some(ctl.clone());
            r.segments = segments.clone();
            let woke = r.sync(&segments, &locale, step, years);
            // A reel left: its press mark goes, and a typed minute between two entries is taken to the nearer one.
            if r.focus != focus {
                if let Some(left) = r.focus {
                    r.pressed.retain(|t| *t != left);
                    let seg = segments.iter().find(|s| s.ty == left);
                    let spec = r.reels.iter().find(|x| x.spec.ty == left).map(|x| x.spec.clone());
                    if let (Some(seg), Some(spec)) = (seg, spec)
                        && let Some(v) = seg.value
                        && spec.step != 1
                        && v % spec.step != 0
                    {
                        let next = compose(&r.reel_segments(), mode, Some((Type::Minute, value_at(&spec, index(&spec, v)))), LocalTime::now());
                        let ctl = ctl.clone();
                        spawn(async move {
                            ctl.set_value(Some(next));
                        });
                    }
                }
                r.focus = focus;
                r.typed.clear();
            }
            woke
        };
        if woke {
            sim.wake();
        }

        let r = reels.borrow();
        let (drum_color, lens_color, band) = if self.light {
            ((115, 115, 115), if invalid { (255, 59, 48) } else { (23, 23, 23) }, Color::from_argb(13, 0, 0, 0))
        } else {
            ((161, 161, 161), if invalid { (255, 69, 58) } else { (255, 255, 255) }, Color::from_argb(26, 255, 255, 255))
        };
        let rgba = |(cr, cg, cb): (u8, u8, u8), a: f32| Color::from_argb((a.clamp(0., 1.) * 255.).round() as u8, cr, cg, cb);
        let height = 2. * n.radius * n.row;
        let band_top = height / 2. - n.row / 2.;

        let mut root = rect()
            .horizontal()
            .a11y_role(AccessibilityRole::Group)
            .maybe(self.label.is_some(), |el| el.a11y_alt(self.label.clone().unwrap_or_default()))
            // Torin sizes a parent before an absolute child that fills it: the band and the rows take
            // the measured widths instead, one frame after the first layout.
            .on_sized({
                let (reels, sim) = (reels.clone(), sim.clone());
                move |e: Event<SizedEventData>| {
                    let mut r = reels.borrow_mut();
                    if r.width != e.area.width() {
                        r.width = e.area.width();
                        drop(r);
                        *sim.state.clone().write() += 1;
                    }
                }
            })
            .on_visible({
                let (reels, sim) = (reels.clone(), sim.clone());
                move |_| {
                    let mut r = reels.borrow_mut();
                    if r.intro != Intro::Wait {
                        return;
                    }
                    r.play();
                    drop(r);
                    sim.wake();
                }
            })
            // The band: one flat fill across every reel, behind the entry each one holds.
            .child(
                rect()
                    .layer(1)
                    .position(Position::new_absolute().top(band_top).left(0.))
                    .width(Size::px(r.width))
                    .height(Size::px(n.row))
                    .corner_radius(12.)
                    .background(band),
            );

        for (order, seg) in segments.iter().enumerate() {
            let Some(reel) = r.reels.iter().find(|x| x.spec.ty == seg.ty) else { continue };
            let ty = seg.ty;
            let id = ids[order];
            let fade = r.fade(order);
            let spec = &reel.spec;
            let ring = focus == Some(ty) && !r.pressed.contains(&ty);

            // Every row, faint, under the band; and what the band holds, sharp, over it.
            let (mut drum, mut lens) = (vec![], vec![]);
            let base = js_round(reel.pos) as i32;
            for k in -SIDE..=SIDE {
                let i = base + k;
                if !(spec.cyclic || (0..spec.count).contains(&i)) {
                    continue;
                }
                let Some((y, sx, sy, opacity)) = drum_row(i as f32 - reel.pos) else { continue };
                let text = spec.label(value_at(spec, i));
                let row = |top: f32, color: Color, text: String| {
                    rect()
                        .position(Position::new_absolute().top(top + y).left(0.))
                        .width(Size::fill())
                        .height(Size::px(n.row))
                        .center()
                        .scale((sx, sy))
                        .color(color)
                        .child(label().text(text).max_lines(1))
                };
                drum.push(row(band_top, rgba(drum_color, opacity * fade), text.clone()).into_element());
                lens.push(row(0., rgba(lens_color, fade), text).into_element());
            }
            let sizer = (0..spec.count.min(400)).map(|i| spec.label(spec.min + i * spec.step)).collect::<Vec<_>>().join("\n");

            let on_down = {
                let (reels, sim) = (reels.clone(), sim.clone());
                move |e: Event<PointerEventData>| {
                    if disabled || !e.is_primary() {
                        return;
                    }
                    // The press focuses the reel (for the keyboard) without the focus ring: the ring waits for a key.
                    let mut r = reels.borrow_mut();
                    if !r.pressed.contains(&ty) {
                        r.pressed.push(ty);
                    }
                    id.request_focus();
                    if !read_only {
                        let y = e.global_location().y as f32;
                        if let Some(reel) = r.get(ty) {
                            // A reel caught while it turns stops where it is.
                            reel.motion = Motion::Drag;
                            reel.wait = 0.;
                            reel.drag = Some(Drag { y0: y, pos0: reel.pos, samples: vec![(Instant::now(), y)], moved: 0. });
                        }
                        r.dragging = true;
                    }
                    drop(r);
                    *sim.state.clone().write() += 1;
                }
            };
            let on_move = {
                let (reels, sim) = (reels.clone(), sim.clone());
                move |e: Event<PointerEventData>| {
                    let mut r = reels.borrow_mut();
                    let Some(reel) = r.get(ty).filter(|x| x.drag.is_some()) else { return };
                    e.prevent_default();
                    reel.drag_to(e.global_location().y as f32, Instant::now());
                    drop(r);
                    *sim.state.clone().write() += 1;
                }
            };
            let on_up = {
                let (reels, sim) = (reels.clone(), sim.clone());
                move |e: Event<PointerEventData>| {
                    let mut r = reels.borrow_mut();
                    let Some(reel) = r.get(ty) else { return };
                    if !reel.release(e.global_location().y as f32, Instant::now()) {
                        return;
                    }
                    r.dragging = false;
                    drop(r);
                    sim.wake();
                }
            };
            let on_wheel = {
                let (reels, sim) = (reels.clone(), sim.clone());
                move |e: Event<WheelEventData>| {
                    if disabled || read_only {
                        return;
                    }
                    // The wheel turns the reel (not the page). Freya's delta is up-positive, ×53 a line, ×2 a touchpad px;
                    // a browser's deltaY is down-positive, 100 px a notch.
                    e.stop_propagation();
                    let dy = match e.source {
                        WheelSource::Line => -e.delta_y / 53. * 100.,
                        WheelSource::Pixel => -e.delta_y / 2.,
                        WheelSource::Custom => -e.delta_y,
                    } as f32;
                    if let Some(reel) = reels.borrow_mut().get(ty) {
                        reel.wheel(dy);
                    }
                    sim.wake();
                }
            };
            let on_key = {
                let (reels, sim, ctl, ids, segments) = (reels.clone(), sim.clone(), ctl.clone(), ids.clone(), segments.clone());
                let seg = seg.clone();
                move |e: Event<KeyboardEventData>| {
                    let mut r = reels.borrow_mut();
                    r.key_at = Some(Instant::now());
                    if e.key != Key::Named(NamedKey::Shift) && r.pressed.contains(&ty) {
                        r.pressed.retain(|t| *t != ty);
                        *sim.state.clone().write() += 1;
                    }
                    // Keys the reel takes over: with a minute step the arrows go from entry to entry, and
                    // the year reel ends where its wheel ends (Home and End go to its first and last year).
                    if !read_only && !disabled
                        && let Some(value) = seg.value
                        && let Some(spec) = r.get(ty).map(|x| x.spec.clone())
                    {
                        let at = index(&spec, value);
                        let named = |k| e.key == Key::Named(k);
                        let mut to = None;
                        if ty == Type::Year {
                            let by = [(NamedKey::ArrowUp, 1), (NamedKey::ArrowDown, -1), (NamedKey::PageUp, 5), (NamedKey::PageDown, -5)].into_iter().find(|(k, _)| named(*k)).map(|x| x.1);
                            if named(NamedKey::Home) {
                                to = Some(0);
                            } else if named(NamedKey::End) {
                                to = Some(spec.count - 1);
                            } else if let Some(by) = by {
                                to = Some((at + by).clamp(0, spec.count - 1));
                            }
                        } else if spec.step > 1 {
                            let by = [(NamedKey::ArrowUp, 1), (NamedKey::ArrowDown, -1), (NamedKey::PageUp, 3), (NamedKey::PageDown, -3)].into_iter().find(|(k, _)| named(*k)).map(|x| x.1);
                            to = by.map(|by| at + by);
                        }
                        if let Some(to) = to {
                            e.prevent_default();
                            e.stop_propagation();
                            let next = compose(&r.reel_segments(), mode, Some((ty, value_at(&spec, to))), LocalTime::now());
                            drop(r);
                            ctl.set_value(Some(next));
                            return;
                        }
                    }
                    // UI SDK's segment.
                    let order = segments.iter().position(|s| s.ty == ty).unwrap_or(0);
                    match e.key {
                        Key::Named(NamedKey::ArrowLeft) if order > 0 => return ids[order - 1].request_focus(),
                        Key::Named(NamedKey::ArrowRight) if order + 1 < segments.len() => return ids[order + 1].request_focus(),
                        _ => {}
                    }
                    if read_only || disabled {
                        return;
                    }
                    let (value, advance) = segment_key(&seg, &e.key, &mut r.typed);
                    drop(r);
                    if let Some(v) = value {
                        e.prevent_default();
                        ctl.set_value(Some(compose(&segments, mode, Some((ty, v)), LocalTime::now())));
                    }
                    if advance && order + 1 < segments.len() {
                        ids[order + 1].request_focus();
                    }
                }
            };
            let on_sized = {
                let reels = reels.clone();
                move |e: Event<SizedEventData>| {
                    if let Some(reel) = reels.borrow_mut().get(ty) {
                        reel.top = e.area.min_y();
                        reel.height = e.area.height();
                    }
                }
            };
            let on_sizer = {
                let (reels, sim) = (reels.clone(), sim.clone());
                move |e: Event<SizedEventData>| {
                    let mut r = reels.borrow_mut();
                    let Some(reel) = r.get(ty).filter(|x| x.width != e.area.width()) else { return };
                    reel.width = e.area.width();
                    drop(r);
                    *sim.state.clone().write() += 1;
                }
            };
            let width = reel.width;

            root = root.child(
                rect()
                    .a11y_id(id)
                    .a11y_focusable(!disabled)
                    .a11y_role(AccessibilityRole::SpinButton)
                    .a11y_alt(seg.value.map(|v| spec.label(v)).unwrap_or_default())
                    .height(Size::px(height))
                    .padding((0., 8.))
                    .font_size(18.)
                    .font_feature(FontFeature::TABULAR_NUMBERS)
                    .corner_radius(12.)
                    .cursor(if disabled {
                        CursorIcon::Default
                    } else if r.dragging {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::Grab
                    })
                    .maybe(disabled, |el| el.opacity(0.5))
                    .maybe(ring, |el| el.border(Border::new().fill((50, 145, 255)).width(2.).alignment(BorderAlignment::Outer)))
                    .on_sized(on_sized)
                    .on_pointer_down(on_down)
                    .on_capture_global_pointer_move(on_move)
                    .on_global_pointer_up(on_up)
                    .on_wheel(on_wheel)
                    .on_key_down(on_key)
                    // As wide as its widest entry.
                    .child(
                        rect()
                            .margin((band_top, 0., 0., 0.))
                            .height(Size::px(n.row))
                            .overflow(Overflow::Clip)
                            .font_weight(FontWeight::MEDIUM)
                            .color(Color::TRANSPARENT)
                            .on_sized(on_sizer)
                            .child(label().text(sizer)),
                    )
                    .child(rect().position(Position::new_absolute().top(0.).left(0.)).width(Size::px(width)).height(Size::px(height)).children(drum))
                    .child(
                        rect()
                            .layer(2)
                            .position(Position::new_absolute().top(band_top).left(0.))
                            .width(Size::px(width))
                            .height(Size::px(n.row))
                            .overflow(Overflow::Clip)
                            .font_weight(FontWeight::MEDIUM)
                            .children(lens),
                    ),
            );
        }
        root
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// One frame of the loop that turns the reels; the entries the user turned them to are handed to the value.
fn frame(reels: &Rc<RefCell<Reels>>, dt: f32) -> bool {
    let (moving, commits, segments, mode, ctl) = {
        let mut r = reels.borrow_mut();
        let moving = r.frame(dt);
        (moving, std::mem::take(&mut r.commits), r.segments.clone(), r.mode, r.ctl.clone())
    };
    if let Some(ctl) = ctl {
        for (ty, v) in commits {
            ctl.set_value(Some(compose(&segments, mode, Some((ty, v)), LocalTime::now())));
        }
    }
    moving
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(ty: Type, min: i32, count: i32, step: i32, cyclic: bool) -> Spec {
        Spec { ty, min, count, step, cyclic, names: vec![], two_digits: false }
    }

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() < eps
    }

    #[test]
    fn drum_rows_match_the_css_transform() {
        // R = 3.36 × 36 = 120.96, D = 4R = 483.84.
        let (y, sx, sy, o) = drum_row(0.).unwrap();
        assert_eq!((y, sx, sy, o), (0., 1., 1., 1.));
        // One row off: θ = 20°, cos = 0.939693, sin = 0.342020.
        // y = 120.96 × 0.342020 = 41.3708; p = 483.84 / (483.84 + 120.96 × 0.060307) = 0.985143;
        // sy = p cos = 0.925732; opacity = 0.939693^1.5 = 0.910916.
        let (y, sx, sy, o) = drum_row(1.).unwrap();
        assert!(close(y, 41.3708, 1e-3), "{y}");
        assert!(close(sx, 0.985143, 1e-5), "{sx}");
        assert!(close(sy, 0.925732, 1e-5), "{sy}");
        assert!(close(o, 0.910916, 1e-5), "{o}");
        assert!(close(drum_row(-1.).unwrap().0, -41.3708, 1e-3));
        // Four rows: 80°, still on; 4.5 rows: 90°, turned away.
        let (y, _, _, o) = drum_row(4.).unwrap();
        assert!(close(y, 119.122, 1e-2), "{y}");
        assert!(close(o, 0.072364, 1e-4), "{o}");
        assert!(drum_row(4.5).is_none());
    }

    #[test]
    fn a_flick_glides_and_lands_on_an_entry() {
        let mut reel = Reel::new(spec(Type::Minute, 0, 60, 1, true), 10, Some(10));
        reel.pos = 10.2;
        // 6 entries a second: friction 3 reaches 10.2 + 2 = 12.2, lands on 12; rate = 6 / 1.8 = 3.333.
        reel.fling(6.);
        assert_eq!(reel.motion, Motion::Glide);
        assert_eq!(reel.target, 12);
        assert!(close(reel.rate, 3.33333, 1e-4));
        // The glide: left = (target − pos) e^(−rate dt).
        let mut commits = vec![];
        reel.step(0.1, &mut commits);
        assert!(close(reel.pos, 12. - 1.8 * (-0.333333f32).exp(), 1e-4), "{}", reel.pos);
        let mut frames = 0;
        while reel.step(1. / 60., &mut commits) {
            frames += 1;
            assert!(frames < 600);
        }
        assert_eq!((reel.pos, reel.target), (12., 12));
        assert_eq!(commits, vec![(Type::Minute, 12)]);
    }

    #[test]
    fn a_slow_release_settles_on_the_nearest_entry() {
        let mut reel = Reel::new(spec(Type::Day, 1, 31, 1, true), 4, Some(5));
        reel.pos = 4.4;
        reel.fling(0.3);
        assert_eq!((reel.motion, reel.target), (Motion::Spring, 4));
        // A flick that would glide too fast or too slow for its target goes on the spring instead.
        reel.pos = 4.49;
        reel.fling(0.6); // lands on round(4.69) = 5, rate = 0.6 / 0.51 = 1.18: glides.
        assert_eq!((reel.motion, reel.target), (Motion::Glide, 5));
        reel.pos = 4.;
        reel.fling(0.6); // lands on round(4.2) = 4, rate = 0.6 / 0 = ∞: the spring.
        assert_eq!((reel.motion, reel.target), (Motion::Spring, 4));
    }

    #[test]
    fn a_reel_that_ends_stretches_past_it() {
        let year = spec(Type::Year, 1926, 121, 1, false);
        // rubberBand(d, 3, 0.5) = 3 (1 − 1 / (d·0.5/3 + 1)).
        assert!(close(stretched(&year, -2.), -0.75, 1e-6));
        assert!(close(stretched(&year, 122.), 120. + 3. * (1. - 1. / (2. * 0.5 / 3. + 1.)), 1e-4));
        assert_eq!(stretched(&year, 50.5), 50.5);
        assert!(stretched(&year, -1000.) > -3.);
        // Let go past its end, it springs back to the end, however fast it was going.
        let mut reel = Reel::new(year, 0, Some(1926));
        reel.pos = -0.75;
        reel.fling(-20.);
        assert_eq!((reel.motion, reel.target), (Motion::Spring, 0));
        // A reel that goes round follows the finger.
        assert_eq!(stretched(&spec(Type::Month, 1, 12, 1, true), -2.), -2.);
    }

    #[test]
    fn a_drag_follows_the_finger() {
        let mut reel = Reel::new(spec(Type::Year, 1926, 121, 1, false), 100, Some(2026));
        let t = Instant::now();
        reel.motion = Motion::Drag;
        reel.drag = Some(Drag { y0: 300., pos0: 100., samples: vec![(t, 300.)], moved: 0. });
        // 84 px up is two rows on.
        reel.drag_to(216., t + Duration::from_millis(16));
        assert!(close(reel.pos, 102., 1e-5));
        // A tap (moved < 4 px) on the row above the band turns it in: asin(−41.37 / 120.96) / 20° = −1.
        let mut tap = Reel::new(spec(Type::Day, 1, 31, 1, true), 9, Some(10));
        tap.top = 0.;
        tap.height = 241.92;
        tap.drag = Some(Drag { y0: 79.59, pos0: 9., samples: vec![], moved: 1. });
        tap.release(120.96 - 41.3708, t);
        assert_eq!((tap.motion, tap.target), (Motion::Spring, 8));
    }

    #[test]
    fn the_way_in_starts_back_and_ends_from_the_other_side() {
        let mut reels = Reels::new(true);
        reels.reels.push(Reel::new(spec(Type::Month, 1, 12, 1, true), 11, Some(12)));
        reels.reels.push(Reel::new(spec(Type::Year, 1926, 121, 1, false), 3, Some(1929)));
        reels.reels.push(Reel::new(spec(Type::DayPeriod, 0, 2, 1, false), 0, Some(0)));
        reels.play();
        assert_eq!(reels.reels[0].pos, 5.); // 11 − 6 − 0
        assert_eq!(reels.reels[1].pos, 10.); // 3 − 7 < 0: 3 + 7
        assert_eq!(reels.reels[2].pos, 1.); // 0 − 8 < 0, 0 + 8 ≥ 2, at 0: min(1, 1)
        assert!(close(reels.reels[2].wait, 2. * 0.07 + 0.12, 1e-6));
        assert_eq!(reels.fade(0), 0.);
        reels.played = 0.36;
        assert_eq!(reels.fade(0), 1.);
    }

    #[test]
    fn values_compose_and_parse_as_ui_sdk_does() {
        let now = LocalTime { year: 2026, month: 12, day: 8, hour: 15, minute: 7 };
        let en = Locale::of(None);
        let segs = segments_of(DateReelMode::DateTime, parse("2026-01-31T09:05"), true, &en);
        assert_eq!(segs.iter().map(|s| s.ty).collect::<Vec<_>>(), [Type::Month, Type::Day, Type::Year, Type::Hour, Type::Minute, Type::DayPeriod]);
        assert_eq!(compose(&segs, DateReelMode::DateTime, None, now), "2026-01-31T09:05");
        // February shortens the day; PM adds twelve hours; 12 AM is midnight.
        assert_eq!(compose(&segs, DateReelMode::DateTime, Some((Type::Month, 2)), now), "2026-02-28T09:05");
        assert_eq!(compose(&segs, DateReelMode::DateTime, Some((Type::DayPeriod, 1)), now), "2026-01-31T21:05");
        assert_eq!(compose(&segs, DateReelMode::DateTime, Some((Type::Hour, 12)), now), "2026-01-31T00:05");
        let tr = Locale::of(Some("tr"));
        let segs = segments_of(DateReelMode::Date, parse("2024-02-29"), tr.hour12, &tr);
        assert_eq!(segs.iter().map(|s| s.ty).collect::<Vec<_>>(), [Type::Day, Type::Month, Type::Year]);
        assert_eq!(segs[0].max, 29);
        assert_eq!(compose(&segs, DateReelMode::Date, Some((Type::Year, 2025)), now), "2025-02-28");
        assert_eq!(now_value(DateReelMode::Time, 5, now), "15:05");
        assert_eq!(now_value(DateReelMode::DateTime, 5, LocalTime { hour: 23, minute: 58, ..now }), "2026-12-09T00:00");
        assert!(parse("2026-02-30").is_none());
        assert_eq!(LocalTime { year: 2026, month: 12, day: 7, hour: 0, minute: 0 }.weekday(), 1);
        assert_eq!(now.plus_days(24).day, 1);
    }

    #[test]
    fn keys_step_type_and_round() {
        let seg = Segment { ty: Type::Month, value: Some(12), min: 1, max: 12 };
        let mut typed = String::new();
        assert_eq!(segment_key(&seg, &Key::Named(NamedKey::ArrowUp), &mut typed), (Some(1), false));
        assert_eq!(segment_key(&seg, &Key::Named(NamedKey::PageDown), &mut typed), (Some(10), false));
        // "1" waits for a second digit, "2" then makes 12 and moves on; "3" alone moves on.
        assert_eq!(segment_key(&seg, &Key::Character("1".into()), &mut typed), (Some(1), false));
        assert_eq!(segment_key(&seg, &Key::Character("2".into()), &mut typed), (Some(12), true));
        assert_eq!(segment_key(&seg, &Key::Character("3".into()), &mut typed), (Some(3), true));
        // The rounding JavaScript does.
        assert_eq!(land(&spec(Type::Day, 1, 31, 1, true), -2.5), -2);
        assert_eq!(index(&spec(Type::Minute, 0, 12, 5, true), 7), 1);
        assert_eq!(index(&spec(Type::Minute, 0, 12, 5, true), 58), 12);
    }
}
