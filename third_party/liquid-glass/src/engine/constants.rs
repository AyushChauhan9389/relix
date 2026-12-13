//! engine.ts constants the glass's light and look read, exactly: GLOW (and GLOW_SMALL,
//! GLOW_BRIEF, MORPH_GLOW, MORPH_GLOW_SMALL), MIRROR, LIGHT, COHESION and DESIGN_HEIGHT.
//! The web's comments are kept. Do not tune them casually: they define the look.

/// engine.ts GLOW. The light of a press. The rule, kept here and applied by the engine:
///
/// - A button is lit by GLOW: a press lets light in where it lands, the light holds a moment and
///   fades as it spreads. A view says `button: true` and the engine does the rest (Button, Action
///   Button and Button Group, through GlassLayer). The control of a surface that opens (GlassPopup)
///   is a button too and brings the same light itself (`glow` on its lens), because there it goes
///   on to open the surface.
/// - A surface is lit by LIGHT alone: a soft white light where the press lands, for as long as it
///   is held. Every glass that is not a button is a surface: a card, a menu or a list that has
///   opened, a lens, a thumb, a badge. Nothing asks for it; `pointerLight: false` on a lens opts out.
/// - A surface that holds choices also lights up around a choice pressed in it, with GLOW's
///   `select` values: a wide, soft light that stays inside the glass.
/// - A button takes LIGHT too, beneath its GLOW. No light follows the pointer, and a pointer that
///   only rests on the glass lights nothing.
/// - A button that swells by itself at the end of something takes the same GLOW at its centre, as
///   if pressed there once. A surface that lands by itself takes the soft light of a choice.
///
/// GLOW: a press lets light into the glass where it lands. The light paints nothing: it brightens what
/// is already there, keeping its colour (luminance L becomes L^(1 / (1 + amount)) at the centre,
/// so black stays black and white stays white). These are
/// the values for wider controls; GLOW_SMALL, below, holds the same set for small ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    /// One press, at the centre of the light. Presses that land before the last has faded add up, to `stack` presses at most.
    pub amount: f32,
    pub stack: f32,
    /// A choice made inside an open surface: this much of a press, and a light of its own size. It
    /// is a wide, soft light around the choice (`selectReach` at first, `selectSpread` more as it
    /// fades, both × the control's height) and it leaves as the surface starts back in.
    pub select: f32,
    pub select_reach: f32,
    pub select_spread: f32,
    /// A choice's light is gone once the surface is this far back in (0–1 of the way open; higher = it leaves sooner).
    pub select_leave: f32,
    /// The light's reach at first, and how much further it spreads as it fades (both × the control's height).
    pub reach: f32,
    pub spread: f32,
    /// It stays for at least this long (seconds), comes up at `riseSpeed`, fades at `fadeSpeed` and spreads at `spreadSpeed` (springs: higher = faster).
    pub hold: f32,
    pub rise_speed: f32,
    pub fade_speed: f32,
    pub spread_speed: f32,
    /// The press that opens a surface: its light grows with the surface until it covers it whole
    /// (its reach ends at `cover` × the surface's diagonal). It lets go once the surface is this
    /// far open (0–1) and fades at `coverFadeSpeed`: a flash, not a wash.
    pub cover: f32,
    pub cover_until: f32,
    pub cover_fade_speed: f32,
    /// How much of the light spills past an open surface's edge (0 = none).
    pub halo: f32,
}

pub const GLOW: Glow = Glow {
    amount: 3.55,
    stack: 3.,
    select: 0.45,
    select_reach: 1.6,
    select_spread: 1.2,
    select_leave: 0.5,
    reach: 1.65,
    spread: 3.,
    hold: 0.2,
    rise_speed: 60.,
    fade_speed: 5.5,
    spread_speed: 5.,
    cover: 0.9,
    cover_until: 0.1,
    cover_fade_speed: 10.,
    halo: 0.35,
};

/// The same light on a small control: a single icon, or a label of about five letters (up to
/// roughly twice as wide as it is tall, as in GOOEY). In between the two sets are blended. The
/// light stays close to the press there, comes up slower and holds until the surface is half open.
pub const GLOW_SMALL: Glow = Glow { reach: 0.7, spread: 0.7, rise_speed: 24., cover_until: 0.5, ..GLOW };

/// The light of a glass lit once by itself and briefly (`light(view, { brief: true })`): the Tabs
/// lens as it lands, a Slide to Confirm thumb that has ended in success. It peaks at once, holds
/// barely and fades fast; these replace GLOW's timing for that one light, whatever the glass's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowBrief {
    pub hold: f32,
    pub rise_speed: f32,
    pub fade_speed: f32,
    pub spread_speed: f32,
}
pub const GLOW_BRIEF: GlowBrief = GlowBrief { hold: 0.05, rise_speed: 90., fade_speed: 11., spread_speed: 10. };

/// The light on a morphing control (Popover): GLOW's, staying longer and adding up a little further.
pub const MORPH_GLOW: Glow = Glow { stack: 3.5, hold: 0.5, ..GLOW };
pub const MORPH_GLOW_SMALL: Glow = Glow { stack: MORPH_GLOW.stack, hold: MORPH_GLOW.hold, ..GLOW_SMALL };

impl Glow {
    /// engine.ts `flashTune`: the set for a glass `small` (0 = wide, 1 = small; blended between),
    /// with GLOW_BRIEF's timing when `brief`.
    pub fn tune(small: f32, brief: bool) -> Glow {
        let l = |a: f32, b: f32| a + (b - a) * small;
        let mut g = if small <= 0. {
            GLOW
        } else if small >= 1. {
            GLOW_SMALL
        } else {
            let (a, b) = (GLOW, GLOW_SMALL);
            Glow {
                amount: l(a.amount, b.amount),
                stack: l(a.stack, b.stack),
                select: l(a.select, b.select),
                select_reach: l(a.select_reach, b.select_reach),
                select_spread: l(a.select_spread, b.select_spread),
                select_leave: l(a.select_leave, b.select_leave),
                reach: l(a.reach, b.reach),
                spread: l(a.spread, b.spread),
                hold: l(a.hold, b.hold),
                rise_speed: l(a.rise_speed, b.rise_speed),
                fade_speed: l(a.fade_speed, b.fade_speed),
                spread_speed: l(a.spread_speed, b.spread_speed),
                cover: l(a.cover, b.cover),
                cover_until: l(a.cover_until, b.cover_until),
                cover_fade_speed: l(a.cover_fade_speed, b.cover_fade_speed),
                halo: l(a.halo, b.halo),
            }
        };
        if brief {
            g.hold = GLOW_BRIEF.hold;
            g.rise_speed = GLOW_BRIEF.rise_speed;
            g.fade_speed = GLOW_BRIEF.fade_speed;
            g.spread_speed = GLOW_BRIEF.spread_speed;
        }
        g
    }
}

/// engine.ts MIRROR. What the rim mirrors of the page around the glass. Each point of the rim looks
/// outwards and takes the colour of what it faces, where that differs from the surface the glass
/// sits on: an orange button above a control shows as an orange edge along its top. Only clear
/// glass mirrors: glass in its own colour (tinted, or a lens frosted over at rest) shows nothing.
/// These values are the look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    /// How much of a neighbour shows on the rim's line (1 at most: the line is the rim light's own,
    /// as thin as the one that leans towards the cursor), and in the band that begins inside it.
    pub line: f32,
    pub band: f32,
    /// How deep that band goes: this × the glass's shorter half (or its reach, on taller glass).
    /// The rim's edge looks `reach` far; the look shortens with depth and ends here, so a
    /// neighbour's picture fills the band where it is near and thins out where the rim turns
    /// away from it: a crescent on a round glass.
    pub depth: f32,
    /// How fast the picture fades from the rim inwards, an exponent (1 = evenly, higher = it keeps closer to the rim).
    pub fall: f32,
    /// How soft the picture is: the patch each point gathers, × the reach (0 = a sharp mirror).
    pub soft: f32,
    /// How much more than its plain difference from the surface a neighbour counts.
    pub gain: f32,
    /// How much a darker neighbour dims the rim (× the above; 0 = not at all).
    pub dim: f32,
    /// Glass that lies on a picture (a photo, a coloured block) mirrors what differs from that
    /// picture, not from the page: what is under it shows through and is no neighbour, so the tint
    /// covers the glass to its edge. The picture counts from this much difference from the page's
    /// surface (0–1; below it, it is a neighbour's colour reaching in), and in full from `underFull`.
    pub under: f32,
    pub under_full: f32,
    /// How far the rim's edge looks: this × the glass's height, between `reachMin` and `reachMax` px.
    pub reach: f32,
    pub reach_min: f32,
    pub reach_max: f32,
    /// What a point gathers along its look: shares from its near part, from further out and from its far end.
    pub near: f32,
    pub mid: f32,
    pub far: f32,
    /// The rim light's far side: its brightness (× the lit side's), and how much of the surroundings' colour it takes (0 = always white).
    pub bounce: f32,
    pub tint: f32,
}

pub const MIRROR: Mirror = Mirror {
    line: 1.,
    band: 0.7,
    depth: 0.58,
    fall: 1.,
    soft: 1.,
    gain: 1.8,
    dim: 0.65,
    under: 0.08,
    under_full: 0.24,
    reach: 0.55,
    reach_min: 24.,
    reach_max: 96.,
    near: 0.25,
    mid: 0.35,
    far: 0.4,
    bounce: 0.6,
    tint: 1.,
};

/// engine.ts LIGHT, the light every glass takes under a press and the only one a surface takes (the
/// rule is above GLOW): glass lit from within, beginning where the press landed. A press (any
/// pointer, or Space / Enter on the focused control) brings it up, and it stays at that point of
/// the glass for as long as the press is held, wherever the pointer goes; let go, it sinks back.
/// It follows nothing, and a pointer that only rests on the glass lights nothing. It is white laid over the
/// glass: strongest at that point, falling off evenly to nothing at its radius, and it never
/// leaves the glass. The light and its numbers are those of Glass HQ's liquid-glass 0.0.2 (MIT,
/// https://github.com/Glass-HQ/liquid-glass). Read on every frame: do not tune them casually.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub on: bool,
    /// How white the glass is under the pointer at full light (0–1): on a light page, and on a dark one.
    pub strength: f32,
    pub strength_dark: f32,
    /// How much of the full light a press brings.
    pub press: f32,
    /// The light's radius: `size ×` the glass's longer side, between `sizeMin` and `sizeMax` px.
    pub size: f32,
    pub size_min: f32,
    pub size_max: f32,
    /// A press comes up in about `rise` seconds, overshooting a little (`riseBounce`: 0 = none), and sinks back in `fade` seconds, without bounce.
    pub rise: f32,
    pub rise_bounce: f32,
    pub fade: f32,
}

pub const LIGHT: Light = Light {
    on: true,
    strength: 0.3,
    strength_dark: 0.16,
    press: 1.,
    size: 0.9,
    size_min: 36.,
    size_max: 180.,
    rise: 0.24,
    rise_bounce: 0.2,
    fade: 0.42,
};

/// engine.ts COHESION: the glass of two buttons that come near each other melts into one body, as
/// two drops of liquid do. Within reach the sides that face each other lean out, nearer still a
/// bridge forms between them, and it thins and lets go as they part. It is for buttons. The shape
/// is a smooth union of the glasses' distance fields, the fusion of Liquid Glass Studio (MIT,
/// https://github.com/iyinchao/liquid-glass-studio). `on: false` turns it off everywhere. Read on
/// every frame: do not tune them casually.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cohesion {
    pub on: bool,
    /// How soft the bridge is: `reach ×` the shorter glass's height, between `reachMin` and
    /// `reachMax` px. Two glasses begin to melt once the gap between them is under this (it eases in
    /// until the gap is half of it), and join into one once the gap is under half of it.
    pub reach: f32,
    pub reach_min: f32,
    pub reach_max: f32,
    /// How much of the light of a press on one glass runs on into a glass it has melted into, once
    /// the bridge between them has some body (0 = none: each keeps its own light; 1 = all of it, as
    /// one body). Short of that, the light crosses only where the two meet.
    pub light: f32,
    /// That light fades as it goes into the other glass, as a reflection would: it is down to a third this far from where the two meet (× that glass's half height).
    pub light_fade: f32,
}

pub const COHESION: Cohesion = Cohesion { on: true, reach: 1.2, reach_min: 2., reach_max: 6., light: 0.07, light_fade: 1. };

/// The bridge's softness between glass of this height (px) and glass as tall or taller (COHESION); 0 while it is off.
pub fn cohesion_softness(height: f32) -> f32 {
    if !COHESION.on {
        return 0.;
    }
    (COHESION.reach * height).max(COHESION.reach_min).min(COHESION.reach_min.max(COHESION.reach_max))
}

/// The lens is designed 120 units tall; every optic below is in those units.
pub const DESIGN_HEIGHT: f32 = 120.;

/// engine.ts PULL: glass that a held pointer pulls after itself: press it, drag away, and it follows
/// a little way through a rubber band, stretches along the pull and thins across it, then swings
/// back like gel when let go. It is for buttons. The motion and its numbers are those of Glass HQ's
/// liquid-glass 0.0.2 (MIT, https://github.com/Glass-HQ/liquid-glass). Read on every frame: do not
/// tune them casually.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PullTune {
    pub on: bool,
    /// Glass whose longer side is at most this (px) is small: it follows the pointer from the point
    /// it was pressed at. Larger glass moves only once the pointer is past its edge, by how far past.
    pub small_until: f32,
    /// The furthest the pull moves small glass, px: `smallReach + smallReachPerPx × its longer side`.
    pub small_reach: f32,
    pub small_reach_per_px: f32,
    /// The same for larger glass, `reachMax` at most.
    pub reach: f32,
    pub reach_per_px: f32,
    pub reach_max: f32,
    /// How fast the band stiffens: 0.55 is a scroll view's.
    pub resistance: f32,
    /// Following the pointer takes `follow + followPerPx × the longer side` seconds, without bounce (larger glass is heavier).
    pub follow: f32,
    pub follow_per_px: f32,
    /// Let go: back to rest in about `release` seconds, overshooting like gel (`releaseBounce`: 0 = none, towards 1 = more).
    pub release: f32,
    pub release_bounce: f32,
    /// The stretch along one axis: `stretch × the pull ÷ the glass's size that way`, plus
    /// `stretchPerSpeed ×` the pull's own speed and `stretchPerDrift ×` the speed the glass's place
    /// on the page moves at (px/s). Small glass stretches by `smallStretchMax` at most, larger by
    /// `stretchMax`. Across, the glass thins by the square root of the stretch.
    pub stretch: f32,
    pub stretch_per_speed: f32,
    pub stretch_per_drift: f32,
    pub small_stretch_max: f32,
    pub stretch_max: f32,
    /// The drift speed is smoothed in at this rate while held, and dies out at `driftOut` (per second).
    pub drift_in: f32,
    pub drift_out: f32,
}

pub const PULL: PullTune = PullTune {
    on: true,
    small_until: 72.,
    small_reach: 4.,
    small_reach_per_px: 0.15,
    reach: 3.,
    reach_per_px: 0.04,
    reach_max: 10.,
    resistance: 0.55,
    follow: 0.18,
    follow_per_px: 5e-4,
    release: 0.5,
    release_bounce: 0.42,
    stretch: 0.5,
    stretch_per_speed: 7e-5,
    stretch_per_drift: 5e-5,
    small_stretch_max: 0.2,
    stretch_max: 0.12,
    drift_in: 12.,
    drift_out: 10.,
};

/// engine.ts BUD: budding, a row of droplets let out of a body's end as one chain. The body pulls
/// back, and its end leaves the first droplet behind where that one belongs: it swells there and
/// pinches off. The others come out of the first one's far side as one small string, and grow as
/// they spread to their places. These values are the look: do not tune them casually.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BudTune {
    /// The body has pulled back for this long (seconds) before the first droplet shows. The others
    /// follow it together, `lead` later, each of them `stagger` after the one before.
    pub wait: f32,
    pub lead: f32,
    pub stagger: f32,
    /// Where the others start from: this share of the way from the first droplet's place to their own.
    pub from: f32,
    /// A droplet's size as it comes out (× its own). It is full size this far along its way (0–1), each one after the first that much later.
    pub seed: f32,
    pub grown: f32,
    pub grown_step: f32,
    /// The furthest a droplet swings past its place (× its way there).
    pub overshoot: f32,
    /// The bridge between a droplet and what it buds from: its softness at most, × the glass's height at rest.
    pub softness: f32,
}

pub const BUD: BudTune = BudTune { wait: 0.117, lead: 0.05, stagger: 0.02, from: 0.5, seed: 0.35, grown: 0.55, grown_step: 0.05, overshoot: 0.06, softness: 0.26 };
