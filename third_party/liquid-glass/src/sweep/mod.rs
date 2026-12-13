// glass-sweep — a page turns behind a wave of colour.
//
// For the one moment a page is asked for something and becomes another (a slide that opens the
// next step, a button that signs in): the page leans in towards where the wave will come from
// while the work runs and is struck further in when it is done, a wave of colour crosses the
// screen, bending and blurring the page as it passes, and the new page is there behind it. It is
// a moment, not a habit: one place in an app, not every link.
//
// What crosses the screen is Jakub Antalik's Distortion Waves, written up above `Turn` below.
//
//   sweep_page(SweepOptions { at: sweep_from(area, SweepFrom::Center), work, change, .. })   // false: nothing plays, turn the page yourself
//   sweep_page(SweepOptions { colors: Some([deep, vivid, light, pale]), .. })
//   sweep_page(SweepOptions { tune: Some(Sweep { gather: 620., ..SWEEP }), .. })               // a turn with numbers of its own
//
// `work` is what the page waits on (a route that loads, a request) and `change` what turns it (a
// navigation, a state update). `from` is where the band comes from and `colors` four colours of
// your own, from the back of the band's wake to its front (deep, vivid, light, pale); both default
// to `SWEEP`'s. `tune` is `SWEEP`'s numbers, for that call alone.
//
// Ported from glimm (glimm.dev, MIT, Noman Ijaz): the "Upgrade to Pro" demo on its front page, the
// one captioned "Click button": the timing (GlimmScope): while the work runs the page leans in,
// when the work is done the lean snaps in fully, then the page is let go as the wave runs; and the
// reveal: a picture of the old page is held in front of the new one and cut to what is still ahead
// of the band, on a polygon that follows the band's front. A press, a scroll or a key ends it at
// once, and the press goes on to what was under it. The lean is `lean_page` of the kit
// (gather.rs). Its numbers (`SWEEP`) have been tuned by hand in /sweep-lab since.
// COPY THIS FILE VERBATIM. MIT — https://github.com/bilalgursen/liquid-glass
//
// Native port (Freya/Skia). How the two pictures are made:
// - `SweepLayer` is placed once at the root of the app. It lays an element over the whole window,
//   on the top overlay level, that takes no press. When it paints, everything under it has been
//   painted into the window's surface already: a snapshot of that surface (`image_snapshot`, a
//   copy on the GPU) is the page as it is, glass and all, before the lean or the wave is drawn.
//   That stands in for the view transition's pictures and for `drawDom` alike.
// - At the turn: one snapshot of the old page (the wave's `content` screen and the transition's
//   old picture), then `change` is called, and on the next frame a snapshot of the new page (the
//   `revealed` screen). From then on the window is the new page, live; over it the overlay draws
//   the old picture cut to what is ahead of the front (`ahead`, an even-odd path), the lean (cut
//   the same way), and the wave's shader, which owns only what it bends, blurs or colours.
// - What a ring comes out from under (`keep`) is a layer over the band on the web; here the
//   overlay leaves a hole where it is, so the element itself shows, live, for as long as the
//   transition is up. (On the web a new page without it shows a fading picture of it, `keptFade`;
//   natively it is the new page's own pixels there.)
// What is not here, and why:
// - The band (glimm's own shader, `bandOf`, `veilOf`, the band half of `sweepPage`) is band.rs. A
//   native window always draws the wave, so it plays only for a turn tuned as `look: Band`.
// - `pullPage` reads the slide's own progress (`PullPage::along`, which GlassSlideToConfirm sets
//   every frame) where the web reads its `aria-valuenow`, and is told of a press and a lift by the
//   slide (`press`, `lift`) where the web listens to its events. `warmSweep` makes the shaders.
// - `inert` on what was pressed: natively `sweep_playing()` tells a control a sweep is on.
// - `sink` (what was pressed scaled with the page): an element of the app cannot be scaled from
//   here, so the scale and its origin are published (`sweep_sink`) for the kept control to apply
//   (GlassSlideToConfirm does). It is 0 by default.
// - `unname`, the view transition CSS, `FREEZE` and the late page: `change` is a plain call and
//   the next frame is the new page.
// - Reduced motion and a hidden page: Freya reports neither.

mod band;
pub mod gather;
pub mod wave_model;
pub mod wave_renderer;

use std::{
    cell::{
        Cell,
        RefCell,
    },
    f64::consts::PI,
    future::Future,
    pin::Pin,
    rc::Rc,
    time::{
        Duration,
        Instant,
    },
};

use freya::prelude::*;
use freya_core::{
    element::{
        ClipContext,
        ElementExt,
        EventMeasurementContext,
    },
    elements::rect::RectElement,
    io::timer::timer,
    tree::DiffModifies,
};
pub use gather::{
    GATHER,
    Gather,
    GatherOptions,
    PageLean,
    gather_page,
    lean_page,
};
use skia_safe::{
    self as sk,
    Canvas,
    Image,
    Matrix,
    RuntimeEffect,
    Surface,
    image_filters,
    runtime_effect::ChildPtr,
};
use wave_model::{
    COVER_ZONE,
    Front,
    LUMPS,
    Palette,
    Rgb,
    Spot,
    WaveStyle,
    WaveType,
    default_style,
    duration,
    make_particles,
    new_front,
    particle_at,
    rim_lumps,
    wave_front,
};
use wave_renderer::{
    DotBuffer,
    FrameOptions,
    ScreenSlot,
    WaveRenderer,
};

/// Where the band comes from: a side of the screen, or `Center`, a ring that opens from the point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SweepFrom {
    Top,
    Bottom,
    Left,
    Right,
    Center,
}

/// What crosses the screen once the page has been struck: the wave. `Band` is the band that plays where there is no WebGL2, not a look to choose: it is kept for a turn drawn as glimm's own (a theme switch).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SweepLook {
    Wave,
    Band,
}

/// `palette` of `SWEEP`: a + b × cos(2π(c × t + d)), a triplet each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SweepPalette {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub c: [f64; 3],
    pub d: [f64; 3],
}

/// The turn. Times in ms: `gather` is how long the page takes to lean in while the work runs (and
/// the least the work is given), `snap` how long the rest of the way takes once it is done (the
/// whole way: less from where the lean already is), `release` how long the page takes to let go,
/// `run` how long the band travels, `ramp` how long it takes to come up to strength. `hold` is how
/// far in the page leans while it waits and `strike` how far in the blow takes it once the work is
/// done (1 is as far as a slide pulls the page at most; up to 2 is further in), `sink` how far what
/// was pressed goes in with the page once its sweep has begun, `beat` how long the blow waits once
/// the work is done (ms; 0: it lands at once), and `peek` how far along its travel the band waits.
/// `ripple` and `ripple_run`: the crest that leaves the slide (the band's). The band: `tight`,
/// `curve`, `alpha`, `brightness`, `dim`, `swell`, `palette`, `edge`, `tones`, `soft`, `dusk`,
/// `wake`, `line`, `dots`, `linger` (see glass-sweep.ts: the band is not ported, they are kept for
/// `palette`, which the wave reads, and for a port of the band). `from` is where the band comes
/// from, `colors` four colours of your own in place of the palette (`None` keeps the palette).
/// While the slide is pulled (`pull_page`): `drag` is how far in the page has leaned by the end of
/// the track (0 to 1; 0: it waits for the slide to end), `drag_curve` how the lean follows the thumb
/// (1: with it, higher: late, lower: early) and `drag_haze` how soft the ring around the point is by
/// then (0 to 1). `warm` is how long after `pull_page` is called the shaders are made ahead (ms; 0: never).
/// `look` is what crosses the screen once the page has been struck: `Wave`. `wave` is the wave's
/// own numbers, over the defaults of its type (a ring for `Center`, a front for a side; see
/// wave_model.rs), and `let_go` how long the page takes to let go of its lean as the wave leaves (ms).
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub look: SweepLook,
    /// Any of the wave's own numbers, over the defaults of its type (not its type, palette or corner radius). Lengths are in points.
    pub wave: fn(&mut WaveStyle),
    pub let_go: f64,
    pub from: SweepFrom,
    pub colors: Option<[Color; 4]>,
    pub edge: f64,
    pub tones: f64,
    pub soft: f64,
    pub dusk: f64,
    pub wake: f64,
    pub line: f64,
    pub dots: f64,
    pub linger: f64,
    pub drag: f64,
    pub drag_curve: f64,
    pub drag_haze: f64,
    pub warm: f64,
    pub gather: f64,
    pub hold: f64,
    pub strike: f64,
    pub sink: f64,
    pub beat: f64,
    pub snap: f64,
    pub ripple: f64,
    pub ripple_run: f64,
    pub release: f64,
    pub run: f64,
    pub ramp: f64,
    pub peek: f64,
    pub tight: f64,
    pub curve: f64,
    pub alpha: f64,
    pub brightness: f64,
    pub dim: f64,
    pub swell: f64,
    pub palette: SweepPalette,
}

fn own_wave(_: &mut WaveStyle) {}

pub const SWEEP: Sweep = Sweep {
    look: SweepLook::Wave,
    wave: own_wave,
    let_go: 240.,
    from: SweepFrom::Top,
    colors: None,
    edge: 0.,
    tones: 1.,
    soft: 0.,
    dusk: 0.,
    wake: 600.,
    line: 30.,
    dots: 0.5,
    linger: 0.5,
    drag: 0.2,
    drag_curve: 3.,
    drag_haze: 1.,
    warm: 3000.,
    gather: 1500.,
    hold: 1.35,
    strike: 1.8,
    sink: 0.,
    beat: 0.,
    snap: 700.,
    ripple: 1.,
    ripple_run: 900.,
    release: 1200.,
    run: 1700.,
    ramp: 140.,
    peek: 0.08,
    tight: 15.,
    curve: 0.4,
    alpha: 1.1,
    brightness: 1.8,
    dim: 1.8,
    swell: 0.3,
    palette: SweepPalette {
        a: [0.3868, 0.4775, 0.9051],
        b: [0.3987, 0.2431, 0.0931],
        c: [0.5, 0.5, 0.5],
        d: [0.4333, 0.0268, 0.7671],
    },
};

/// What a sweep from a control is given (`sweep_from`), in logical px of the window.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct SweepAt {
    /// What the page leans in towards.
    pub at: (f64, f64),
    /// The element that was pressed (its area): it is left as it is while the page leans in around it.
    pub keep: Option<Area>,
    /// Its corner radius (held to half its shorter side: `f64::INFINITY` is a pill).
    pub keep_radius: f64,
    /// What a ring comes out from under: the band is drawn around it, not over it, and it stays in
    /// front until the ring has left it behind. `None`: nothing is kept clear of the ring.
    pub under: Option<Area>,
    /// How far the lean reaches (default: the shorter side of the window).
    pub span: Option<f64>,
    /// A line of the window the lean does not reach above (px from its top).
    pub above: Option<f64>,
    /// Where the band comes from. Default: `SWEEP.from`.
    pub from: Option<SweepFrom>,
}

/// What the page waits on: a time, or a future that says whether the work succeeded.
pub enum Work {
    For(Duration),
    Until(Pin<Box<dyn Future<Output = bool>>>),
}

impl Work {
    pub fn until(work: impl Future<Output = bool> + 'static) -> Self {
        Self::Until(Box::pin(work))
    }
}

pub struct SweepOptions {
    /// Where and from what: `sweep_from(area, from)`.
    pub at: SweepAt,
    /// Four colours of your own, from the back of the band's wake to its front (deep, vivid, light,
    /// pale). Default: `SWEEP.colors` (the kit's palette).
    pub colors: Option<[Color; 4]>,
    /// Numbers of `SWEEP` for this turn alone. `at.from` and `colors` win over it.
    pub tune: Option<Sweep>,
    /// What the page waits on. It leans in for as long as this takes (`SWEEP.gather` ms at the
    /// least, so that the lean is seen however soon the work is done), and the wave leaves when it
    /// succeeds. A failed work lets the page go and turns nothing.
    pub work: Work,
    /// Turns the page: called once the old page's picture is taken, under it.
    pub change: Option<Box<dyn FnOnce()>>,
}

thread_local! {
    static WINDOW: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
    static PLAYING: Cell<bool> = const { Cell::new(false) };
    static TURN: RefCell<Option<Turn>> = const { RefCell::new(None) };
    static TURNS: Cell<u64> = const { Cell::new(0) };
    /// The lean a slide has the page in before its sweep (`pulled`).
    static PULLED: RefCell<Option<Rc<RefCell<Pulled>>>> = const { RefCell::new(None) };
    /// What was pressed goes in with the page (`sinking`): its scale and where it shrinks to.
    static SINK: Cell<Option<SweepSink>> = const { Cell::new(None) };
}

/// Every shader of the sweep, for the engine's warm-up: drawn once at the start, so the first
/// sweep, lean or toast does not wait for the GPU to compile them.
pub(crate) fn warm_gpu(draw: &mut dyn FnMut(&RuntimeEffect)) {
    gather::warm_gpu(draw);
    wave_renderer::warm_gpu(draw);
    band::warm_gpu(draw);
}

/// The window's size in logical px, once a `SweepLayer` has been laid out.
pub(crate) fn window_size() -> Option<(f64, f64)> {
    WINDOW.with(|w| w.get())
}

/// Whether a sweep is on the screen: what was pressed takes no second press until it is over.
pub fn sweep_playing() -> bool {
    PLAYING.with(|p| p.get())
}

/// The pressed element moved or changed size (a button whose label changed): the lean and the
/// ring's hole follow it.
pub fn follow_keep(area: Area) {
    gather::follow_keep(area);
    TURN.with(|t| {
        if let Some(turn) = t.borrow_mut().as_mut()
            && turn.keep.is_some()
        {
            turn.keep = Some(area);
        }
    });
}

pub(crate) fn clamp01(v: f64) -> f64 {
    v.clamp(0., 1.)
}

fn ease(t: f64) -> f64 {
    t * t * (3. - 2. * t)
}

/// A blow: fastest as it starts, slowing as it lands.
fn land(t: f64) -> f64 {
    1. - (1. - t).powi(3)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}

/// A runtime effect's uniforms, written by name into its block, and its children bound by name.
pub(crate) struct Uniforms<'a> {
    effect: &'a RuntimeEffect,
    data: Vec<u8>,
}

impl<'a> Uniforms<'a> {
    pub(crate) fn new(effect: &'a RuntimeEffect) -> Self {
        Self { effect, data: vec![0; effect.uniform_size()] }
    }

    fn put(&mut self, name: &str, words: &[[u8; 4]]) {
        let u = self.effect.find_uniform(name).unwrap_or_else(|| panic!("no uniform {name}"));
        assert!(words.len() * 4 <= u.size_in_bytes(), "{name} is smaller");
        for (i, w) in words.iter().enumerate() {
            let at = u.offset() + i * 4;
            self.data[at..at + 4].copy_from_slice(w);
        }
    }

    pub(crate) fn f(&mut self, name: &str, v: &[f32]) {
        self.put(name, &v.iter().map(|x| x.to_ne_bytes()).collect::<Vec<_>>());
    }

    pub(crate) fn i(&mut self, name: &str, v: i32) {
        self.put(name, &[v.to_ne_bytes()]);
    }

    pub(crate) fn shader(&self, children: &[(&str, sk::Shader)]) -> Option<sk::Shader> {
        let kids = self
            .effect
            .children()
            .iter()
            .map(|c| children.iter().find(|(n, _)| *n == c.name()).map(|(_, s)| ChildPtr::Shader(s.clone())))
            .collect::<Option<Vec<_>>>()?;
        self.effect.make_shader(sk::Data::new_copy(&self.data), &kids, None)
    }
}

/// A Gaussian copy of `image` (sigma in its pixels), `down` times smaller (as the web blurs a
/// downsampled copy, so the kernel stays short), made on the GPU the window draws with. Read it
/// through a matrix scaled by `down`.
pub(crate) fn blurred(canvas: &Canvas, image: &Image, sigma: f32, down: f32) -> Option<Image> {
    let (w, h) = ((image.width() as f32 / down).round().max(1.), (image.height() as f32 / down).round().max(1.));
    let info = image.image_info().with_dimensions((w as i32, h as i32));
    let mut surface = canvas.new_surface(&info, None)?;
    let c = surface.canvas();
    c.clear(sk::Color::TRANSPARENT);
    c.scale((w / image.width() as f32, h / image.height() as f32));
    let mut paint = sk::Paint::default();
    paint.set_image_filter(image_filters::blur((sigma, sigma), sk::TileMode::Clamp, None, None));
    c.draw_image_with_sampling_options(image, (0, 0), sk::FilterMode::Linear, Some(&paint));
    Some(surface.image_snapshot())
}

/// The picture without what was pressed (`keep`, device px of the picture, and its corner
/// radius). The web leaves it out of every picture (`skip`), so the page behind it shows there;
/// natively it is in the surface, so its place is filled with the picture's column of pixels just
/// beside it (left, or right at the window's edge), stretched across: the page behind a control on
/// a flat background, as the web's picture has it.
pub(crate) fn without(canvas: &Canvas, image: &Image, keep: sk::Rect, radius: f32) -> Image {
    let keep = keep.with_outset((1., 1.));
    let x = if keep.left() >= 2. { keep.left() - 2. } else { keep.right() + 1. };
    let src = sk::Rect::from_xywh(x.floor(), keep.top(), 1., keep.height());
    if keep.is_empty() || src.right() > image.width() as f32 {
        return image.clone();
    }
    let Some(mut surface) = canvas.new_surface(&image.image_info(), None) else { return image.clone() };
    let c = surface.canvas();
    c.draw_image(image, (0, 0), None);
    c.clip_rrect(sk::RRect::new_rect_xy(keep, radius + 1., radius + 1.), sk::ClipOp::Intersect, true);
    c.draw_image_rect(image, Some((&src, sk::canvas::SrcRectConstraint::Strict)), keep, &sk::Paint::default());
    surface.image_snapshot()
}

/// The matrix that reads a copy `down` times smaller through `to` (made for the full picture).
pub(crate) fn scaled(to: &Matrix, image: &Image, full: &Image) -> Matrix {
    Matrix::concat(
        to,
        &Matrix::scale((full.width() as f32 / image.width() as f32, full.height() as f32 / image.height() as f32)),
    )
}

/* ── The wave ─────────────────────────────────────────────────────────────────

   What crosses the screen once the page has been struck (`SWEEP.look`, `Wave`): Jakub Antalik's
   Distortion Waves (libraries.dev/waves, MIT). Its timeline and its shader are his files, taken
   whole (wave_model.rs, wave_renderer.rs): a front that bends and blurs the page as it passes,
   colour on the front and left on the edges of the screen, and particles thrown out ahead. What
   is written here is what a whole page needs that a card of his package does not:
     · his package shows its second view from a picture until the front has left, then swaps. A
       page is turned instead: a picture of the old page is held over the new one, cut along a
       line a little behind the front, every frame. So the new page is the page itself, live,
       right behind the wave, and the old one a picture ahead of it; the wave owns only what it
       bends, blurs or colours in between (`release` of the renderer is ours, for that);
     · the two pictures the lens reads are the old page before the change and the new one after it;
     · his wave draws the screen in towards its source before it leaves (`pull`, `inhale`). Here
       the page has already leaned in and been struck (`lean_page`), so the wave leaves at once
       and the lean lets go as it does (`SWEEP.let_go`);
     · a band `from` a side: his wave goes up from the bottom or across from the left. From the
       top or the right it is the same wave in a mirror: the pictures are read mirrored and the
       wave is drawn turned over. */

/// The screen the wave was tuned on: a point is as many px as this screen is larger.
const PHONE: f64 = 393. * 852.;

/// The wave leaves at once: the page has leaned in and been struck already.
fn at_once(s: &mut WaveStyle) {
    s.anticipation = 0.;
    s.pull = 0.;
    s.inhale = 0.;
    s.gather_glow = 0.;
    s.gather_dots = 0.;
}

fn rgb255(c: Color) -> Rgb {
    [c.r() as f64, c.g() as f64, c.b() as f64]
}

fn blend(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The wave's colours. Four of your own are read as the band read them (deep, vivid, light, pale):
/// the wave runs through them, the pale one rides ahead of the front and the deep one trails it.
/// Without them, the kit's palette, read at seven places.
fn palette_of(colors: Option<[Color; 4]>, pal: SweepPalette) -> Palette {
    if let Some(colors) = colors {
        let [deep, vivid, light, pale] = colors.map(rgb255);
        return Palette {
            colors: vec![vivid, light, deep, pale, vivid, blend(light, pale, 0.5), blend(vivid, deep, 0.5)],
            ahead: pale,
            behind: deep,
        };
    }
    let at = |t: f64| -> Rgb {
        [0, 1, 2].map(|i| clamp01(pal.a[i] + pal.b[i] * (2. * PI * (pal.c[i] * t + pal.d[i])).cos()) * 255.)
    };
    Palette {
        colors: (0..7).map(|i| at(i as f64 / 7.)).collect(),
        ahead: blend(at(0.2), [255., 255., 255.], 0.45),
        behind: blend(at(0.7), [0., 0., 0.], 0.3),
    }
}

/// waiting: the work runs · snap: it is done, the lean goes all the way in · turn: the pages are swapped · run: the wave crosses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Waiting,
    Snap,
    Turn,
    Run,
}

/// The pictures the next paint is to take (natively they are taken as the overlay paints).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Want {
    Nothing,
    /// The old page, before `change` (`take(0, 'content')`, and the transition's old picture).
    Old,
    OldTaken,
    /// The new page, under the old picture (`take(1, 'revealed')`).
    New,
    NewTaken,
    /// The page that is there, as the only screen (`take(1, 'content')` when the transition ends early).
    Content,
}

enum Step {
    Go,
    Finish,
}

/// The page turns behind the wave: the lean and the blow are the band's own, to the number; what crosses the screen after them is the wave.
struct Turn {
    id: u64,
    s: Sweep,
    keep: Option<Area>,
    keep_radius: f64,
    /// What the ring came out from under, as it was when the turn began.
    over: Option<Area>,
    lean: Option<PageLean>,
    lean_from: f64,
    haze_from: f64,
    sink: Option<Sinking>,
    flip_x: bool,
    flip_y: bool,
    k: f64,
    vw: f64,
    vh: f64,
    w: f64,
    h: f64,
    style: WaveStyle,
    total: f64,
    particles: Vec<wave_model::Particle>,
    dots: DotBuffer,
    front: Front,
    spot: Spot,
    src: wave_model::Rect,
    /// How far behind the front the canvas keeps the new page's picture: past where the old page is cut, however the front is bent.
    release: f64,
    phase: Phase,
    began: Instant,
    ready_at: Instant,
    snap_from: f64,
    run_at: Instant,
    break_from: f64,
    now: (f64, f64),
    /// Both pages are in the wave: the old one ahead of the front, the new one behind it. Not so: the wave bends the page that is there.
    two: bool,
    /// The old page's picture is up (the view transition, on the web).
    transition: bool,
    change: Option<Box<dyn FnOnce()>>,
    renderer: WaveRenderer,
    old: Option<Image>,
    want: Want,
    lumps: [f32; LUMPS * 3],
    frame: FrameOptions,
    /// No picture could be taken: the page is let go.
    failed: bool,
}

impl Turn {
    /// The wave's points (mirrored for a wave from the top or the right) to the window's pixels.
    fn to_device(&self, sf: f32) -> Matrix {
        let s = self.k as f32 * sf;
        let (w, h) = (self.w as f32 * sf, self.h as f32 * sf);
        Matrix::new_all(
            if self.flip_x { -s } else { s },
            0.,
            if self.flip_x { w } else { 0. },
            0.,
            if self.flip_y { -s } else { s },
            if self.flip_y { h } else { 0. },
            0.,
            0.,
            1.,
        )
    }

    /// What is still ahead of the wave, as a path of the window (device px): the screen, with a
    /// hole a little behind the front. `None`: nothing is cut.
    fn ahead(&self, sf: f32) -> Option<sk::Path> {
        let front = &self.front;
        let l = front.radius - COVER_ZONE;
        if l <= 0. {
            return None;
        }
        let (w, h, k) = (self.w, self.h, self.k);
        let mut points: Vec<(f64, f64)> = vec![];
        for (x, y) in [(-0.02, -0.02), (1.02, -0.02), (1.02, 1.02), (-0.02, 1.02), (-0.02, -0.02)] {
            points.push((x * w, y * h));
        }
        let cs = front.tilt.cos();
        let sn = front.tilt.sin();
        for i in 0..=56 {
            let turn = (i as f64 / 56.) * PI * 2.;
            // The front's own shape: a circle, or one drawn out along the edge it left (its spine) and squashed.
            let qx = ((if turn.cos() >= 0. { front.spine } else { -front.spine }) + l * turn.cos()) / front.squash;
            let qy = l * turn.sin();
            let x = (front.ox + cs * qx - sn * qy) * k;
            let y = (front.oy + sn * qx + cs * qy) * k;
            points.push((if self.flip_x { w - x } else { x }, if self.flip_y { h - y } else { y }));
        }
        let points: Vec<sk::Point> = points.iter().map(|p| sk::Point::new(p.0 as f32 * sf, p.1 as f32 * sf)).collect();
        Some(sk::Path::polygon(&points, true, sk::PathFillType::EvenOdd, None))
    }

    fn turn(&mut self) {
        self.phase = Phase::Turn;
        // The page under the lean is about to be another page: its picture stays as it is.
        if let Some(lean) = &self.lean {
            lean.still();
        }
        self.want = Want::Old;
        self.transition = true;
    }

    fn run(&mut self) {
        self.run_at = Instant::now();
        self.break_from = self.now.0;
        self.phase = Phase::Run;
    }

    /// The old page goes, and the lean with it. From here on the wave bends the new page alone.
    fn leave(&mut self) {
        let early = self.transition && !self.front.has_cleared;
        self.transition = false;
        if let Some(lean) = self.lean.take() {
            lean.end();
        }
        if early && self.two {
            self.two = false;
            self.want = Want::Content;
        }
    }

    /// One frame of the engine (`engine.drive`). `change` is handed out to be called outside the borrow.
    fn step(&mut self, change: &mut Option<Box<dyn FnOnce()>>) -> Step {
        let time = Instant::now();
        let s = self.s;
        let (mut gather, mut haze) = self.now;
        match self.phase {
            Phase::Waiting | Phase::Snap => {
                // (Over the beat as well: the page must not stand still while the blow waits.)
                let pull = clamp01(ms(time - self.began) / (s.gather + s.beat));
                // The page goes on leaning in from where it was on to `hold`, faster as it goes.
                gather = self.lean_from + (s.hold - self.lean_from).max(0.) * ease(pull) * pull;
                haze = self.haze_from;
                if self.phase == Phase::Snap {
                    // The blow: the rest of the way in to `strike`, in a share of `snap` (less from where the lean already is).
                    let top = s.strike.max(self.snap_from);
                    let length = if top > 0. { s.snap * (1. - self.snap_from / top) } else { 0. };
                    let blow = if length > 0. { clamp01(ms(time - self.ready_at) / length) } else { 1. };
                    gather = self.snap_from + (top - self.snap_from) * land(blow);
                    haze = self.haze_from + (1. - self.haze_from) * ease(blow);
                    if blow >= 1. {
                        self.now = (gather, haze);
                        if let Some(lean) = &self.lean {
                            lean.lean(gather, Some(haze));
                        }
                        self.sunk(gather);
                        self.turn();
                        return Step::Go;
                    }
                }
            }
            Phase::Turn => {
                if self.failed {
                    return Step::Finish;
                }
                match self.want {
                    // The old page's picture is up: the page is turned under it, and the new
                    // page's picture is taken on the next paint, once it is laid out.
                    Want::OldTaken => {
                        *change = self.change.take();
                        self.want = Want::New;
                    }
                    Want::NewTaken => {
                        self.want = Want::Nothing;
                        self.run();
                    }
                    _ => {}
                }
            }
            Phase::Run => {
                let since = ms(time - self.run_at);
                let p = clamp01(since / (self.total * 1000.));
                // The wave leaves and the page is let go: what the blow drew in springs back as the front opens.
                let go = (1. - since / s.let_go.max(1.)).max(0.).powi(2);
                gather = self.break_from * go;
                haze = self.break_from.min(1.) * go;
                if p >= 1. {
                    return Step::Finish;
                }
                wave_front(p, self.src, self.vw, self.vh, &self.style, None, &mut self.front);
                // Nothing of the old page is left on the screen: the transition ends, and the lean with it.
                if self.transition && self.front.has_cleared {
                    self.leave();
                }
                let mut count = 0;
                for particle in &self.particles {
                    particle_at(particle, &self.front, self.src, &self.style, &mut self.spot);
                    if self.spot.a <= 0.002 {
                        continue;
                    }
                    self.dots.data[count] = [
                        self.spot.x as f32,
                        self.spot.y as f32,
                        ((particle.size * 10.).floor() + self.spot.a.min(0.999)) as f32,
                    ];
                    count += 1;
                }
                self.dots.count = count;
                self.lumps = rim_lumps(p * self.total, self.vw, self.vh, 0., self.style.rim_pulse);
                self.frame = FrameOptions {
                    floor: Some(0.),
                    gain: Some(1.),
                    round: true,
                    same: !self.two,
                    release: if self.two { self.release } else { 0. },
                };
            }
        }
        self.now = (gather, haze);
        if let Some(lean) = &self.lean {
            lean.lean(gather, Some(haze));
        }
        self.sunk(gather);
        Step::Go
    }

    /// `sunk.to(gather)`: what was pressed is scaled towards the point by as much as the page at the
    /// point is (read `GATHER.pull` of its distance further out for a lean of 1). Only what the sweep
    /// adds to the lean counts: where a slide's pull left the page (`from`) it is as it was.
    fn sunk(&self, gather: f64) {
        sink_to(self.sink, gather);
    }

    /// Paints the turn: first the pictures wanted, then the old page cut ahead of the front, the
    /// lean, and the wave.
    fn paint(&mut self, canvas: &Canvas, surface: Option<&mut Surface>, sf: f32) {
        if matches!(self.want, Want::Old | Want::New | Want::Content) {
            match surface.map(|s| s.image_snapshot()) {
                Some(image) => {
                    // (What was pressed is in no picture: the web's `skip`.)
                    let image = match self.keep {
                        Some(kept) => {
                            let r = (self.keep_radius as f32).min(kept.width() / 2.).min(kept.height() / 2.) * sf;
                            let rect = sk::Rect::from_xywh(
                                kept.min_x() * sf,
                                kept.min_y() * sf,
                                kept.width() * sf,
                                kept.height() * sf,
                            );
                            without(canvas, &image, rect, r)
                        }
                        None => image,
                    };
                    let to_pt = self.to_device(sf).invert().unwrap_or_default();
                    let (vw, vh, blur) = (self.vw, self.vh, self.style.blur);
                    match self.want {
                        Want::Old => {
                            self.old = Some(image.clone());
                            self.renderer.set_screen(canvas, image, to_pt, vw, vh, blur, ScreenSlot::Content);
                            self.want = Want::OldTaken;
                        }
                        Want::New => {
                            self.renderer.set_screen(canvas, image, to_pt, vw, vh, blur, ScreenSlot::Revealed);
                            self.two = self.renderer.has(ScreenSlot::Revealed);
                            self.want = Want::NewTaken;
                        }
                        _ => {
                            self.renderer.set_screen(canvas, image, to_pt, vw, vh, blur, ScreenSlot::Content);
                            self.want = Want::Nothing;
                        }
                    }
                }
                None => self.failed = true,
            }
        }

        let saved = canvas.save();
        // What the ring comes out from under is a layer of its own, over the wave: here, a hole.
        if self.transition
            && self.over.is_some()
            && let Some(kept) = self.keep
        {
            let r = (self.keep_radius as f32).min(kept.width() / 2.).min(kept.height() / 2.) * sf;
            let rect = sk::Rect::from_xywh(
                kept.min_x() * sf,
                kept.min_y() * sf,
                kept.width() * sf,
                kept.height() * sf,
            );
            canvas.clip_rrect(sk::RRect::new_rect_xy(rect, r, r), sk::ClipOp::Difference, true);
        }
        let cut = if self.transition { self.ahead(sf) } else { None };
        if self.transition
            && let Some(old) = &self.old
        {
            let s = canvas.save();
            if let Some(cut) = &cut {
                canvas.clip_path(cut, sk::ClipOp::Intersect, true);
            }
            canvas.draw_image(old, (0, 0), None);
            canvas.restore_to_count(s);
        }
        // The lean is a picture of the old page too, and is cut where the old page is.
        gather::draw(canvas, sf, cut.as_ref());
        if self.phase == Phase::Run {
            self.renderer.set_size(self.vw, self.vh);
            self.renderer.set_blur(canvas, self.style.blur);
            self.renderer.render(
                canvas,
                &self.to_device(sf),
                Some(&self.front),
                &self.style,
                &self.lumps,
                Some(&self.dots),
                self.frame,
            );
        }
        canvas.restore_to_count(saved);
    }
}

/// The page's lean towards a point, around what was pressed. That one is left as it is, live.
fn lean_around(at: (f64, f64), span: Option<f64>, keep: Option<Area>, keep_radius: f64, above: Option<f64>) -> Option<PageLean> {
    let (iw, ih) = window_size()?;
    lean_page(at, GatherOptions { span: Some(span.unwrap_or(iw.min(ih))), keep, keep_radius, above, haze: None })
}

/// Turns the page behind a wave (or glimm's band, `look: Band`). `false` when nothing plays (no
/// `SweepLayer`, or a sweep already on the screen): `change` is not called then.
pub fn sweep_page(options: SweepOptions) -> bool {
    let SweepOptions { at, colors, tune, work, change } = options;
    // The numbers of this turn: `SWEEP`'s, or what this call brings of its own.
    let s = tune.unwrap_or(SWEEP);
    let from = at.from.unwrap_or(s.from);
    let given = colors.or(s.colors);
    // A slide may have the page leaning already: that lean is this sweep's from here on.
    let taken = PULLED.with(|p| p.borrow_mut().take());
    let Some((w, h)) = window_size().filter(|_| !sweep_playing()) else {
        if let Some(taken) = taken {
            taken.borrow().lean.end();
        }
        return false;
    };
    PLAYING.with(|p| p.set(true));
    let point = at.at;
    let keep = at.keep;

    // (A lean that a scroll ended on the way has left the page: the sweep starts one of its own, flat.)
    let held = taken.filter(|t| t.borrow().lean.is_connected()).map(|t| {
        let t = t.borrow();
        (t.lean.clone(), t.gather, t.haze)
    });
    let (lean_from, haze_from) = held.as_ref().map_or((0., 0.), |h| (h.1, h.2));
    let lean = match held {
        Some((lean, ..)) => Some(lean),
        None => lean_around(point, at.span, keep, at.keep_radius, at.above),
    };
    let sink = (s.sink > 0.).then_some(()).and(keep).map(|keep| Sinking { keep, point, sink: s.sink, from: lean_from });
    let id = TURNS.with(|t| {
        t.set(t.get() + 1);
        t.get()
    });
    if s.look == SweepLook::Band {
        let b = band::start(id, s, at, from, given, lean, lean_from, haze_from, sink, change, w, h);
        band::BAND.with(|t| *t.borrow_mut() = Some(b));
        drive_turn(id, s, work);
        return true;
    }

    // The wave of this turn. His goes up from the bottom or across from the left: from the top or
    // the right it is that one in a mirror.
    let ring = from == SweepFrom::Center;
    let ty = if ring {
        WaveType::Center
    } else if from == SweepFrom::Left || from == SweepFrom::Right {
        WaveType::Horizontal
    } else {
        WaveType::Vertical
    };
    let flip_x = from == SweepFrom::Right;
    let flip_y = from == SweepFrom::Top;
    let k = ((w * h) / PHONE).sqrt().clamp(0.6, 2.2);
    let vw = w / k;
    let vh = h / k;
    let mut style = default_style(ty);
    at_once(&mut style);
    (s.wave)(&mut style);
    style.palette = palette_of(given, s.palette);
    style.corner_radius = 0.;
    // The hairline and the particles grow with the square root of the scale: a screen twice the size wants a firmer line, not one twice as thick.
    style.hairline_width /= k.sqrt();
    style.particle_size /= k.sqrt();
    let total = duration(&style);
    let particles = make_particles(&style);
    let dots = DotBuffer { data: vec![[0.; 3]; particles.len()], count: 0 };

    // Where it leaves from, in the wave's own (mirrored) screen: a ring from under what was pressed,
    // a front from the edge of the screen, in line with the point the page leaned towards.
    let over = if ring { at.under } else { None };
    let px = if flip_x { w - point.0 } else { point.0 };
    let py = if flip_y { h - point.1 } else { point.1 };
    let css = if ring {
        match over.filter(|o| o.width() > 0.) {
            Some(o) => wave_model::Rect {
                x: o.min_x() as f64,
                y: o.min_y() as f64,
                w: o.width() as f64,
                h: o.height() as f64,
            },
            None => wave_model::Rect { x: px - 29. * k, y: py - 29. * k, w: 58. * k, h: 58. * k },
        }
    } else if ty == WaveType::Horizontal {
        let long = (h * 0.5).min(240. * k);
        wave_model::Rect { x: -20. * k, y: py - long / 2., w: 40. * k, h: long }
    } else {
        let long = (w - 48. * k).min(345. * k);
        wave_model::Rect { x: px - long / 2., y: h - 20. * k, w: long, h: 40. * k }
    };
    let src = wave_model::Rect { x: css.x / k, y: css.y / k, w: css.w / k, h: css.h / k };
    let release = COVER_ZONE + style.swell + 12.;

    let now = Instant::now();
    let turn = Turn {
        id,
        s,
        keep,
        keep_radius: at.keep_radius,
        over,
        lean,
        lean_from,
        haze_from,
        sink,
        flip_x,
        flip_y,
        k,
        vw,
        vh,
        w,
        h,
        style,
        total,
        particles,
        dots,
        front: new_front(),
        spot: Spot::default(),
        src,
        release,
        phase: Phase::Waiting,
        began: now,
        ready_at: now,
        snap_from: 0.,
        run_at: now,
        break_from: 1.,
        now: (lean_from, haze_from),
        two: false,
        transition: false,
        change,
        renderer: WaveRenderer::new(true),
        old: None,
        want: Want::Nothing,
        lumps: [0.; LUMPS * 3],
        frame: FrameOptions::default(),
        failed: false,
    };
    TURN.with(|t| *t.borrow_mut() = Some(turn));
    drive_turn(id, s, work);
    true
}

/// The work, and the frames of a turn: the blow comes once the work is done (and the page has had
/// the time it takes to lean in); a failed work lets the page go and turns nothing.
fn drive_turn(id: u64, s: Sweep, work: Work) {
    // (The page is given the time it takes to lean in, however soon the work is done.)
    let (gather_ms, beat_ms) = (s.gather, s.beat);
    spawn_in_window(async move {
        let began = Instant::now();
        let ok = match work {
            Work::For(d) => {
                timer(d).await;
                true
            }
            Work::Until(work) => work.await,
        };
        if ok {
            let rest = gather_ms - ms(began.elapsed());
            if rest > 0. {
                timer(Duration::from_secs_f64(rest / 1000.)).await;
            }
            // The work is done: the blow waits a beat (`SWEEP.beat`), for the success to show on what was pressed.
            if beat_ms > 0. {
                timer(Duration::from_secs_f64(beat_ms / 1000.)).await;
            }
        }
        let snap = |phase: &mut Phase, ready_at: &mut Instant, snap_from: &mut f64, now: f64| {
            *ready_at = Instant::now();
            *snap_from = now;
            *phase = Phase::Snap;
        };
        let wave = TURN.with(|t| {
            let mut t = t.borrow_mut();
            let Some(turn) = t.as_mut().filter(|t| t.id == id) else { return false };
            if ok {
                let now = turn.now.0;
                snap(&mut turn.phase, &mut turn.ready_at, &mut turn.snap_from, now);
            }
            true
        });
        let band = band::BAND.with(|t| {
            let mut t = t.borrow_mut();
            let Some(b) = t.as_mut().filter(|b| b.id == id) else { return false };
            if ok {
                let now = b.now.0;
                snap(&mut b.phase, &mut b.ready_at, &mut b.snap_from, now);
            }
            true
        });
        // The work failed: the page is let go and nothing turns.
        if (wave || band) && !ok {
            finish();
        }
    });

    let ticker = RenderingTicker::get();
    let window = Platform::get().current_window();
    spawn_in_window(async move {
        window.send(UserEvent::RequestRedraw);
        loop {
            ticker.tick().await;
            if !drive(id) {
                break;
            }
            window.send(UserEvent::RequestRedraw);
        }
    });
}

fn drive(id: u64) -> bool {
    if !sweep_playing() {
        return false;
    }
    let mut change = None;
    let step = TURN.with(|t| match t.borrow_mut().as_mut() {
        Some(turn) if turn.id == id => Some(turn.step(&mut change)),
        _ => None,
    });
    let step = step.or_else(|| {
        band::BAND.with(|t| match t.borrow_mut().as_mut() {
            Some(b) if b.id == id => Some(match b.step(&mut change) {
                band::Step::Go => Step::Go,
                band::Step::Finish => Step::Finish,
            }),
            _ => None,
        })
    });
    if let Some(change) = change {
        change();
    }
    match step {
        Some(Step::Go) => true,
        Some(Step::Finish) => {
            finish();
            false
        }
        None => false,
    }
}

fn finish() {
    let turn = TURN.with(|t| t.borrow_mut().take());
    if let Some(lean) = turn.and_then(|t| t.lean) {
        lean.end();
    }
    let band = band::BAND.with(|t| t.borrow_mut().take());
    if let Some(lean) = band.as_ref().and_then(|b| b.lean()) {
        lean.end();
    }
    // `sunk.end()`: what was pressed is as it was.
    SINK.with(|s| s.set(None));
    PLAYING.with(|p| p.set(false));
    Platform::get().current_window().send(UserEvent::RequestRedraw);
}

/// A press, a wheel or a key ends the transition at once: the page under it is wanted.
fn interrupt() {
    TURN.with(|t| {
        if let Some(turn) = t.borrow_mut().as_mut()
            && turn.transition
            && turn.phase == Phase::Run
        {
            turn.leave();
        }
    });
    band::BAND.with(|t| {
        if let Some(b) = t.borrow_mut().as_mut()
            && b.transition
            && b.phase == Phase::Run
        {
            b.leave();
        }
    });
}

/// What a sweep from a control is given: the point the page leans in towards, what is left as it
/// is, and how far the lean reaches. The page leans in towards where the band comes from, so that
/// the bend and the light are one thing: for a band from a side, the place on that side of the
/// screen in line with the control; for a ring, the control's middle. A ring comes out from under
/// the control itself. `control` is its area in logical px (`on_sized`'s `area`).
pub fn sweep_from(control: Area, from: SweepFrom) -> SweepAt {
    from_control(control, None, from)
}

/// [`sweep_from`] for a slide (the web's `[role="slider"]`): a ring leaves from the far end of its
/// track, where the slide ended, and comes out from under its thumb (`thumb`, its area now): the
/// track has drawn in around the thumb by then, and a band kept clear of where the track was would
/// show its shape.
pub fn sweep_from_slider(slider: Area, thumb: Area, from: SweepFrom) -> SweepAt {
    from_control(slider, Some(thumb), from)
}

fn from_control(control: Area, thumb: Option<Area>, from: SweepFrom) -> SweepAt {
    let (iw, ih) = window_size().unwrap_or((0., 0.));
    let ended = from == SweepFrom::Center && thumb.is_some();
    let middle = (
        if ended {
            control.max_x() as f64 - control.height() as f64 / 2.
        } else {
            control.min_x() as f64 + control.width() as f64 / 2.
        },
        control.min_y() as f64 + control.height() as f64 / 2.,
    );
    // (Nothing is marked `data-sweep-above` natively: the line is the top of the window.)
    let above = 0.;
    /* The line the lean stays under: the bottom of what is marked above the control. */
    let over = if above < middle.1 { above } else { 0. };
    let at = match from {
        SweepFrom::Top => (middle.0, over),
        SweepFrom::Bottom => (middle.0, ih),
        SweepFrom::Left => (0., middle.1),
        SweepFrom::Right => (iw, middle.1),
        SweepFrom::Center => middle,
    };
    // (A ring's lean ends short of that line. A side's is as wide as the screen is short, and is cut at the line.)
    let reach = if from == SweepFrom::Center && above < middle.1 {
        (middle.1 - above) / GATHER.reach
    } else {
        f64::INFINITY
    };
    SweepAt {
        at,
        keep: Some(control),
        keep_radius: f64::INFINITY,
        under: Some(if ended { thumb.unwrap_or(control) } else { control }),
        span: Some(iw.min(ih).min(reach)),
        above: Some(over),
        from: Some(from),
    }
}

/// `sunk.to(gather)`, for either look.
fn sink_to(sink: Option<Sinking>, gather: f64) {
    if let Some(k) = sink {
        let scale = 1. / (1. + k.sink * GATHER.pull * (gather - k.from).max(0.));
        SINK.with(|s| s.set(Some(SweepSink { scale: (scale * 1e4).round() / 1e4, origin: k.point, keep: k.keep })));
    }
}

/// `sinking`'s numbers for one turn.
#[derive(Clone, Copy, Debug)]
struct Sinking {
    keep: Area,
    point: (f64, f64),
    sink: f64,
    from: f64,
}

/// What was pressed goes in with the page (`SWEEP.sink`): scaled by `scale` towards `origin`
/// (logical px of the window). `keep` is the area the sweep was given for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepSink {
    pub scale: f64,
    pub origin: (f64, f64),
    pub keep: Area,
}

/// While a sweep with `sink` plays: how the control it keeps is to be scaled. The web writes the
/// control's CSS `scale`; natively the control applies it (GlassSlideToConfirm does, when it is `keep`).
pub fn sweep_sink() -> Option<SweepSink> {
    SINK.with(|s| s.get())
}

/* ── The slide's pull (`pullPage`) ─────────────────────────────────────────── */

/// The lean a slide has the page in before its sweep: how far in, and how soft. `sweep_page` takes it from there.
struct Pulled {
    lean: PageLean,
    gather: f64,
    haze: f64,
}

struct Pull {
    from: SweepFrom,
    /// A finger or a key is down on the slide.
    down: bool,
    watching: bool,
    mine: Option<Rc<RefCell<Pulled>>>,
    /// How far along the slide is (0 to 1): its `aria-valuenow` / 100.
    along: f64,
    slider: Option<Area>,
    thumb: Option<Area>,
    warmed: bool,
    stopped: bool,
}

/// The page leans in as a slide is pulled, before its sweep (`pullPage`): `SWEEP.drag` of the way by
/// the end of the track, back with the thumb when it is let go early. The `sweep_page` that the
/// slide's confirm calls takes the lean from where the slide left it. Make it once
/// (`use_hook(|| pull_page(from))`) and hand it to the slide (`GlassSlideToConfirm::pull`); the
/// slide says where it is, how far along, and when it is pressed and let go. Nothing leans where
/// no sweep would play. The shaders are made ahead, once the page has been there for `SWEEP.warm` ms.
#[derive(Clone)]
pub struct PullPage(Rc<RefCell<Pull>>);

impl PartialEq for PullPage {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for PullPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PullPage").field(&self.0.borrow().from).finish()
    }
}

pub fn pull_page(from: SweepFrom) -> PullPage {
    let pull = PullPage(Rc::new(RefCell::new(Pull {
        from,
        down: false,
        watching: false,
        mine: None,
        along: 0.,
        slider: None,
        thumb: None,
        warmed: false,
        stopped: false,
    })));
    if SWEEP.warm > 0. {
        let weak = Rc::downgrade(&pull.0);
        spawn_in_window(async move {
            timer(Duration::from_secs_f64(SWEEP.warm / 1000.)).await;
            if let Some(p) = weak.upgrade() {
                let mut p = p.borrow_mut();
                if !p.warmed && !p.stopped {
                    p.warmed = true;
                    drop(p);
                    warm_sweep();
                }
            }
        });
    }
    pull
}

/// What a sweep makes the first time it plays, made ahead (`warmSweep`): natively the lean's and the
/// wave's shaders. (The web also takes a first picture of the page, to read its fonts and icons.)
pub fn warm_sweep() {
    if sweep_playing() || PULLED.with(|p| p.borrow().is_some()) {
        return;
    }
    gather::warm_lean();
    wave_renderer::warm();
    band::warm();
}

impl PullPage {
    /// Where the slide is, and its thumb (logical px of the window).
    pub fn place(&self, slider: Area, thumb: Area) {
        let mut p = self.0.borrow_mut();
        p.slider = Some(slider);
        p.thumb = Some(thumb);
    }

    /// How far along the slide is, 0 to 1 (`aria-valuenow` / 100).
    pub fn along(&self, along: f64) {
        self.0.borrow_mut().along = along;
    }

    /// What a sweep from this slide is given (`sweepFrom(slider, from)`).
    pub fn sweep_from(&self) -> Option<SweepAt> {
        let p = self.0.borrow();
        Some(sweep_from_slider(p.slider?, p.thumb?, p.from))
    }

    /// A finger or a key went down on the slide (`press`).
    pub fn press(&self) {
        let start = {
            let mut p = self.0.borrow_mut();
            p.down = true;
            // (`cool`: what is made ahead is not made in the middle of a pull.)
            p.warmed = true;
            if p.watching || p.stopped || window_size().is_none() || sweep_playing() {
                return;
            }
            p.watching = true;
            true
        };
        if start {
            let this = self.clone();
            let ticker = RenderingTicker::get();
            let window = Platform::get().current_window();
            spawn_in_window(async move {
                window.send(UserEvent::RequestRedraw);
                loop {
                    ticker.tick().await;
                    if !this.step() {
                        break;
                    }
                    window.send(UserEvent::RequestRedraw);
                }
            });
        }
    }

    /// It was let go (`lift`).
    pub fn lift(&self) {
        self.0.borrow_mut().down = false;
    }

    /// Stops it: the page is the page again (what `pullPage` returns).
    pub fn stop(&self) {
        let mut p = self.0.borrow_mut();
        p.stopped = true;
        p.warmed = true;
        drop(p);
        self.drop_mine();
    }

    fn drop_mine(&self) {
        let mine = self.0.borrow_mut().mine.take();
        if let Some(mine) = mine {
            let is_pulled = PULLED.with(|p| p.borrow().as_ref().is_some_and(|p| Rc::ptr_eq(p, &mine)));
            if is_pulled {
                PULLED.with(|p| *p.borrow_mut() = None);
                mine.borrow().lean.end();
            }
        }
    }

    fn step(&self) -> bool {
        let mine = self.0.borrow().mine.clone();
        let taken = mine.as_ref().is_some_and(|m| !PULLED.with(|p| p.borrow().as_ref().is_some_and(|p| Rc::ptr_eq(p, m))));
        // The sweep has taken the lean: it is no longer this one's to move.
        if taken {
            self.0.borrow_mut().mine = None;
        } else {
            let (along, stopped) = {
                let p = self.0.borrow();
                (clamp01(p.along), p.stopped)
            };
            if stopped {
                self.0.borrow_mut().watching = false;
                return false;
            }
            // The picture of the page is taken as the thumb first moves, not on the press.
            if mine.is_none() && along > 0. && SWEEP.drag > 0. {
                let at = self.sweep_from();
                let lean = at.and_then(|at| lean_around(at.at, at.span, at.keep, at.keep_radius, at.above));
                match lean {
                    Some(lean) => {
                        let pulled = Rc::new(RefCell::new(Pulled { lean, gather: 0., haze: 0. }));
                        PULLED.with(|p| *p.borrow_mut() = Some(pulled.clone()));
                        self.0.borrow_mut().mine = Some(pulled);
                    }
                    None => self.0.borrow_mut().down = false,
                }
            }
            // Let go and back at the start, or ended on the way by a scroll: the page is the page again.
            let (mine, down) = {
                let p = self.0.borrow();
                (p.mine.clone(), p.down)
            };
            if let Some(m) = &mine
                && ((along <= 0. && !down) || !m.borrow().lean.is_connected())
            {
                self.drop_mine();
                self.0.borrow_mut().down = false;
            }
            if let Some(m) = self.0.borrow().mine.clone() {
                let k = along.powf(SWEEP.drag_curve.max(0.05));
                let mut m = m.borrow_mut();
                m.gather = SWEEP.drag * k;
                m.haze = SWEEP.drag_haze * k;
                m.lean.lean(m.gather, Some(m.haze));
                return true;
            }
            if self.0.borrow().down {
                return true;
            }
        }
        self.0.borrow_mut().watching = false;
        false
    }
}

/* ── The layer ─────────────────────────────────────────────────────────────── */

/// Placed once at the root of the app, around all of it: draws the lean and the wave over the
/// window, and hears what ends a sweep early (a press, a wheel, a key).
#[derive(Clone, PartialEq, Default)]
pub struct SweepLayer {
    elements: Vec<Element>,
    key: DiffKey,
}

impl SweepLayer {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ChildrenExt for SweepLayer {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.elements
    }
}

impl KeyExt for SweepLayer {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for SweepLayer {
    fn render(&self) -> impl IntoElement {
        rect()
            .expanded()
            .on_sized(|e: Event<SizedEventData>| {
                let size = (e.area.width() as f64, e.area.height() as f64);
                let was = WINDOW.with(|w| w.replace(Some(size)));
                if was.is_some_and(|was| was != size) {
                    gather::resized();
                }
            })
            .on_global_pointer_down(|_: Event<PointerEventData>| interrupt())
            .on_global_key_down(|_: Event<KeyboardEventData>| interrupt())
            .on_wheel(|_: Event<WheelEventData>| {
                interrupt();
                gather::scrolled();
            })
            .children(self.elements.clone())
            .child(overlay())
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Over the whole window and over everything; it takes no press.
fn overlay() -> Element {
    let Element::Element { key, element, elements } = rect()
        .position(Position::new_global().top(0.).left(0.))
        .width(Size::window_percent(100.))
        .height(Size::window_percent(100.))
        .layer(Layer::OverlayLevel(16))
        .interactive(Interactive::No)
        .into()
    else {
        unreachable!("rect() is an element")
    };
    let rect = Rect::try_downcast(element.as_ref()).expect("rect() is a RectElement");
    Element::Element { key, element: Rc::new(Overlay { rect }), elements }
}

#[derive(Clone, PartialEq)]
struct Overlay {
    rect: RectElement,
}

impl ElementExt for Overlay {
    fn changed(&self, other: &Rc<dyn ElementExt>) -> bool {
        (other.as_ref() as &dyn std::any::Any).downcast_ref::<Self>().is_none_or(|o| o != self)
    }

    fn diff(&self, other: &Rc<dyn ElementExt>) -> DiffModifies {
        let Some(o) = (other.as_ref() as &dyn std::any::Any).downcast_ref::<Self>() else {
            return DiffModifies::all();
        };
        let old: Rc<dyn ElementExt> = Rc::new(o.rect.clone());
        self.rect.diff(&old)
    }

    fn layout(&'_ self) -> std::borrow::Cow<'_, LayoutData> {
        self.rect.layout()
    }

    fn effect(&'_ self) -> Option<std::borrow::Cow<'_, EffectData>> {
        self.rect.effect()
    }

    fn style(&'_ self) -> std::borrow::Cow<'_, StyleState> {
        self.rect.style()
    }

    fn text_style(&'_ self) -> std::borrow::Cow<'_, TextStyleData> {
        self.rect.text_style()
    }

    fn accessibility(&'_ self) -> std::borrow::Cow<'_, AccessibilityData> {
        self.rect.accessibility()
    }

    fn layer(&self) -> Layer {
        self.rect.layer()
    }

    fn events_handlers(&'_ self) -> Option<std::borrow::Cow<'_, EventHandlers>> {
        self.rect.events_handlers()
    }

    fn is_point_inside(&self, context: EventMeasurementContext) -> bool {
        self.rect.is_point_inside(context)
    }

    fn clip(&self, context: ClipContext) {
        self.rect.clip(context)
    }

    fn render(&self, ctx: RenderContext) {
        let canvas = ctx.canvas;
        let sf = ctx.scale_factor as f32;
        // SAFETY: Freya paints into the window's surface through its canvas; the handle is
        // reference counted and only lives for this paint.
        let mut surface = unsafe { canvas.surface() };
        gather::take(canvas, surface.as_mut(), sf);
        let waved = TURN.with(|t| match t.borrow_mut().as_mut() {
            Some(turn) => {
                turn.paint(canvas, surface.as_mut(), sf);
                true
            }
            None => false,
        });
        let banded = waved
            || band::BAND.with(|t| match t.borrow_mut().as_mut() {
                Some(b) => {
                    b.paint(canvas, surface.as_mut(), sf);
                    true
                }
                None => false,
            });
        if !banded {
            gather::draw(canvas, sf, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_match_the_ts() {
        assert_eq!(land(0.), 0.);
        assert_eq!(land(1.), 1.);
        assert!((land(0.5) - 0.875).abs() < 1e-12);
        assert!((ease(0.25) - 0.15625).abs() < 1e-12);
    }

    #[test]
    fn the_lean_and_the_blow() {
        let s = SWEEP;
        // Waiting, halfway through `gather`: ease(0.5) × 0.5 of `hold`.
        let pull = 0.5;
        let gather = 0. + (s.hold - 0.).max(0.) * ease(pull) * pull;
        assert!((gather - 1.35 * 0.25).abs() < 1e-12);
        // The blow from there: `snap` shortened by how far in the page already is.
        let top = s.strike.max(gather);
        let length = s.snap * (1. - gather / top);
        assert!((length - 700. * (1. - 0.3375 / 1.8)).abs() < 1e-9);
    }

    #[test]
    fn palette_of_four_colours() {
        let c = |h: &str| Color::from_hex(h).unwrap();
        let p = palette_of(Some([c("#0b3fb8"), c("#0a6cff"), c("#5aa9ff"), c("#d6e9ff")]), SWEEP.palette);
        assert_eq!(p.colors.len(), 7);
        assert_eq!(p.colors[0], [10., 108., 255.]);
        assert_eq!(p.ahead, [214., 233., 255.]);
        assert_eq!(p.behind, [11., 63., 184.]);
        assert_eq!(p.colors[5], [(90. + 214.) / 2., (169. + 233.) / 2., 255.]);
        // The kit's palette, read at seven places.
        let k = palette_of(None, SWEEP.palette);
        let r0 = clamp01(0.3868 + 0.3987 * (2. * PI * 0.4333).cos()) * 255.;
        assert!((k.colors[0][0] - r0).abs() < 1e-9);
    }

    #[test]
    fn sweep_from_a_ring() {
        WINDOW.with(|w| w.set(Some((1200., 800.))));
        let a = sweep_from(Area::new((500., 380.).into(), (200., 40.).into()), SweepFrom::Center);
        assert_eq!(a.at, (600., 400.));
        assert!((a.span.unwrap() - 400. / 1.15).abs() < 1e-9);
        let t = sweep_from(Area::new((500., 380.).into(), (200., 40.).into()), SweepFrom::Top);
        assert_eq!(t.at, (600., 0.));
        assert_eq!(t.span, Some(800.));
    }

    #[test]
    fn uniform_blocks_are_written_by_name() {
        let effect = RuntimeEffect::make_for_shader(
            "uniform float a; uniform float3 b[2]; uniform int c; half4 main(float2 p) { return half4(a, b[1].x, float(c), 1); }",
            None,
        )
        .unwrap();
        let mut u = Uniforms::new(&effect);
        u.f("b", &[1., 2., 3., 4., 5., 6.]);
        u.i("c", 7);
        let b = effect.find_uniform("b").unwrap().offset();
        assert_eq!(&u.data[b + 12..b + 16], &4f32.to_ne_bytes());
        assert!(u.shader(&[]).is_some());
    }
}
