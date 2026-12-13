//! controls/glass/runtime.ts: the controls' own renderer, natively.
//!
//! The web draws each control's scene into a Canvas2D layer (`bg`: the track, the box), uploads it
//! with its mipmaps, and runs `FRAGMENT` over the control's canvas, which then sits on the page.
//! The glass bends that layer only, never the page (where nothing is drawn it sees `uSurface`).
//! So natively it is one custom element per control, the size of the web's canvas: the layer is
//! painted with Skia into an offscreen surface (only when it changes), its mip chain is made the
//! way `generateMipmap` makes it, and `FRAGMENT`, ported to SkSL statement for statement, is
//! drawn over the element's area. No backdrop filter: the web reads no backdrop either.
//!
//! What SkSL cannot say, and what stands in for it:
//! - `textureLod(uBack, st, lod)`: the mip levels are six child shaders (`uBack0`..`uBack5`), and
//!   `backLod` mixes the two levels around `lod` as LINEAR_MIPMAP_LINEAR filtering does.
//! - `fwidth(dist)`: `dist` is a distance field in design units, so its change over one device
//!   pixel is the field's direction (`sdfDir`) over the stretch and `uUnit`, exactly.
//! - `pow(x, 2.0)` where x can be negative (two places): written `x * x`. GLSL leaves a negative
//!   base undefined; the GPUs the web runs on fold `pow(x, 2.0)` into `x * x`, Skia's CPU backend
//!   would give NaN.
//! - `normalize` of a zero vector (the box's exact diagonal, where the distance has no slope):
//!   zero, not NaN. The web's pixels miss that diagonal by a rounding error; these hit it.
//! - The `Lens` uniform block is plain uniforms; `vUv` comes from the pixel's place; the
//!   foreground layer (`uFront`), which none of the three controls paints, is a clear shader.

use std::{
    any::Any,
    borrow::Cow,
    cell::{
        Cell,
        RefCell,
    },
    rc::Rc,
};

use freya::prelude::*;
use freya_core::{
    element::{
        ClipContext,
        ElementExt,
        EventMeasurementContext,
    },
    elements::rect::RectElement,
    tree::DiffModifies,
};
use skia_safe::{
    self as sk,
    Paint,
    RuntimeEffect,
    runtime_effect::ChildPtr,
};

use super::{
    draw::{
        Backdrop,
        draw_backdrop,
    },
    physics::LensState,
    tokens::{
        GlassTheme,
        glass_tokens,
        hex_to_rgb,
    },
};
use crate::engine::{
    Spring as Motion,
    step,
};

/// Device px per design unit of the hero slider on a typical laptop.
const SHADER_DPR_REF: f32 = 2.27;

/// How many mip levels the shader reads (0..=5). `lod` never passes ~4.1 for these controls.
const LEVELS: usize = 6;

// Hero slider constants (params.ts), as they stand in the shader: centre flatness 1.4 (its
// inverse, 0.7142857142857143), normal strength 42, edge distortion 1.6, fresnel power 6, rim
// width 1.1. The engine darkens linear colour; on sRGB values the same factor is k^(1 / 2.2),
// the 0.45454545454545453 below. q… is the rounded box's distance, written out where it is used:
// ( length( max( q, 0 ) ) + min( max( q.x, q.y ), 0 ) ) - radius.
//
// Do not tidy this source: it is the web's FRAGMENT, kept statement for statement.
const FRAGMENT: &str = r#"
uniform vec2 uSize;
uniform float uUnit;
uniform vec2 uCenter;
uniform vec2 uStretch;
uniform vec2 uHalf;
uniform float uRadius;
uniform float uBevel;
uniform float uRefract;
uniform vec2 uShift;
uniform float uMag;
uniform float uDisp;
uniform float uBlurC;
uniform float uBlurE;
uniform float uBlurShift;
uniform vec3 uSurface;
uniform float uTopRefl;
uniform vec3 uFrostCenter;
uniform vec3 uFrostEdge;
uniform float uFrost;
uniform float uInner;
uniform vec2 uLightDir;
uniform float uLightMix;
uniform float uDevicePx;
uniform float uRim;
uniform float uCaustic;
uniform vec4 uLight;
uniform float uLensOn;
uniform float uFgHide;
uniform float uShSoft;
uniform float uShOff;
uniform float uShOp;
// The backdrop's last mip level (GL clamps a larger lod to it).
uniform float uMaxLod;
uniform shader uBack0;
uniform shader uBack1;
uniform shader uBack2;
uniform shader uBack3;
uniform shader uBack4;
uniform shader uBack5;
uniform shader uFront;

// texture( uBack, st ): v = 1 is the top row, as the layer was uploaded.
vec4 backAt( vec2 st ) {
  return uBack0.eval( vec2( st.x, ( 1.0 - st.y ) ) * uSize );
}

// textureLod( uBack, st, lod ) with LINEAR_MIPMAP_LINEAR: the two levels around lod, mixed.
vec4 backLod( vec2 st, float lod ) {
  vec2 at = vec2( st.x, ( 1.0 - st.y ) ) * uSize;
  float l = min( lod, uMaxLod );
  float f = fract( l );
  vec4 a;
  vec4 b;
  if ( l < 1.0 ) { a = uBack0.eval( at ); b = uBack1.eval( at ); }
  else if ( l < 2.0 ) { a = uBack1.eval( at ); b = uBack2.eval( at ); }
  else if ( l < 3.0 ) { a = uBack2.eval( at ); b = uBack3.eval( at ); }
  else if ( l < 4.0 ) { a = uBack3.eval( at ); b = uBack4.eval( at ); }
  else if ( l < 5.0 ) { a = uBack4.eval( at ); b = uBack5.eval( at ); }
  else { a = uBack5.eval( at ); b = a; }
  return mix( a, b, f );
}

vec4 frontAt( vec2 st ) {
  return uFront.eval( vec2( st.x, ( 1.0 - st.y ) ) * uSize );
}

half4 main( float2 xy ) {
  vec2 vUv = vec2( ( xy.x / uSize.x ), ( 1.0 - ( xy.y / uSize.y ) ) );
  vec2 px;
  vec2 p;
  vec2 st;
  vec2 stBack;
  vec4 baseTexel;
  vec4 base;
  vec2 local;
  vec2 q;
  float dist;
  vec2 qH;
  float h;
  vec2 qHx;
  vec2 qHy;
  vec3 normal;
  float depth;
  float edge;
  vec2 qDx;
  vec2 qDy;
  vec2 sdfDir;
  vec2 refr;
  vec2 origin;
  vec2 magnified;
  vec2 atG;
  vec2 uvG;
  float disp;
  vec2 atR;
  vec2 uvR;
  vec2 stR;
  float lod;
  vec4 texelR;
  vec2 uvGreen;
  vec2 stG;
  vec4 texelG;
  vec2 atB;
  vec2 uvB;
  vec2 stB;
  vec4 texelB;
  vec3 glass;
  float nx;
  float up;
  float left;
  float right;
  float down;
  float lightCos;
  float facing;
  vec3 rimCol;
  float away;
  float lean;
  float rimW;
  float aa;
  float mask;
  vec2 stFg;
  vec2 stFront;
  vec4 fgTexel;
  vec4 fg;
  vec2 qNear;
  vec2 qFar;
  float keep;
  vec4 col;

  px = ( vec2( vUv.x, ( 1.0 - vUv.y ) ) * uSize );
  p = ( px / vec2( uUnit ) );
  st = vec2( vUv.x, vUv.y );
  stBack = st;
  baseTexel = backAt( stBack );
  base = baseTexel;

  // The lens: this pixel from its centre, and how far outside its edge (negative inside)
  local = ( ( p - uCenter ) / uStretch );
  q = ( ( abs( local ) - uHalf ) + vec2( uRadius ) );
  dist = ( ( length( max( q, 0.0 ) ) + min( max( q.x, q.y ), 0.0 ) ) - uRadius );

  // Surface normal from the bevel height field (0 at the rim, 1 across the flat middle)
  qH = ( ( abs( local ) - uHalf ) + vec2( uRadius ) );
  h = sqrt( ( 1.0 - pow( ( 1.0 - pow( clamp( ( ( - ( ( length( max( qH, 0.0 ) ) + min( max( qH.x, qH.y ), 0.0 ) ) - uRadius ) ) / uBevel ), 0.0, 1.0 ), 0.7142857142857143 ) ), 2.0 ) ) );
  qHx = ( ( abs( ( local + vec2( 1.25, 0.0 ) ) ) - uHalf ) + vec2( uRadius ) );
  qHy = ( ( abs( ( local + vec2( 0.0, 1.25 ) ) ) - uHalf ) + vec2( uRadius ) );
  normal = normalize( vec3( ( - ( ( vec2( ( sqrt( ( 1.0 - pow( ( 1.0 - pow( clamp( ( ( - ( ( length( max( qHx, 0.0 ) ) + min( max( qHx.x, qHx.y ), 0.0 ) ) - uRadius ) ) / uBevel ), 0.0, 1.0 ), 0.7142857142857143 ) ), 2.0 ) ) ) - h ), ( sqrt( ( 1.0 - pow( ( 1.0 - pow( clamp( ( ( - ( ( length( max( qHy, 0.0 ) ) + min( max( qHy.x, qHy.y ), 0.0 ) ) - uRadius ) ) / uBevel ), 0.0, 1.0 ), 0.7142857142857143 ) ), 2.0 ) ) ) - h ) ) / vec2( 1.25 ) ) * vec2( 42.0 ) ) ), 1.0 ) );
  depth = clamp( ( 1.0 - h ), 0.0, 1.0 );
  edge = smoothstep( ( uBevel * 0.35 ), 0.0, ( - dist ) );
  qDx = ( ( abs( ( local + vec2( 1.25, 0.0 ) ) ) - uHalf ) + vec2( uRadius ) );
  qDy = ( ( abs( ( local + vec2( 0.0, 1.25 ) ) ) - uHalf ) + vec2( uRadius ) );
  sdfDir = vec2( ( ( ( length( max( qDx, 0.0 ) ) + min( max( qDx.x, qDx.y ), 0.0 ) ) - uRadius ) - dist ), ( ( ( length( max( qDy, 0.0 ) ) + min( max( qDy.x, qDy.y ), 0.0 ) ) - uRadius ) - dist ) );
  // (Not in the web: on the box's exact diagonal the field has no slope, and normalize( 0 ) is NaN.)
  sdfDir = ( ( sdfDir == vec2( 0.0 ) ) ? vec2( 0.0 ) : normalize( sdfDir ) );

  // Refraction with chromatic dispersion; the layers are read where nothing was drawn as the
  // surface the control sits on
  refr = ( - ( ( sdfDir * vec2( uRefract ) ) * vec2( pow( edge, 1.6 ) ) ) );
  origin = ( uCenter + uShift );
  magnified = ( local * vec2( ( 1.0 / ( ( uMag * h ) + 1.0 ) ) ) );
  atG = ( ( ( origin + magnified ) + refr ) * vec2( uUnit ) );
  uvG = clamp( vec2( ( atG.x / uSize.x ), ( 1.0 - ( atG.y / uSize.y ) ) ), vec2( 0.0005, 0.0005 ), vec2( 0.9995, 0.9995 ) );
  disp = ( uDisp * 0.35 );
  atR = ( ( ( origin + magnified ) + ( refr * vec2( ( disp + 1.0 ) ) ) ) * vec2( uUnit ) );
  uvR = clamp( vec2( ( atR.x / uSize.x ), ( 1.0 - ( atR.y / uSize.y ) ) ), vec2( 0.0005, 0.0005 ), vec2( 0.9995, 0.9995 ) );
  stR = uvR;
  lod = max( ( mix( uBlurC, uBlurE, pow( edge, 1.3 ) ) + uBlurShift ), 0.0 );
  texelR = backLod( stR, lod );
  uvGreen = uvG;
  stG = uvGreen;
  texelG = backLod( stG, lod );
  atB = ( ( ( origin + magnified ) + ( refr * vec2( ( 1.0 - disp ) ) ) ) * vec2( uUnit ) );
  uvB = clamp( vec2( ( atB.x / uSize.x ), ( 1.0 - ( atB.y / uSize.y ) ) ), vec2( 0.0005, 0.0005 ), vec2( 0.9995, 0.9995 ) );
  stB = uvB;
  texelB = backLod( stB, lod );
  glass = vec3( ( texelR.xyz + ( vec3( ( 1.0 - texelR.w ) ) * uSurface ) ).x, ( texelG.xyz + ( vec3( ( 1.0 - texelG.w ) ) * uSurface ) ).y, ( texelB.xyz + ( vec3( ( 1.0 - texelB.w ) ) * uSurface ) ).z );

  // Top reflection
  nx = ( local.x / uHalf.x );
  glass = ( glass * pow( clamp( ( vec3( 1.0 ) - ( vec3( 1.0, 1.0, 0.72 ) * vec3( ( ( ( ( smoothstep( 0.75, -0.05, ( local.y / uHalf.y ) ) * ( ( nx * -0.12 ) + 1.0 ) ) * uTopRefl ) * 0.6 ) + 0.02 ) ) ) ), vec3( 0.0 ), vec3( 1.0 ) ), vec3( 0.45454545454545453 ) ) );

  // Frosted resting state
  glass = mix( glass, mix( uFrostCenter, uFrostEdge, pow( depth, 1.6 ) ), uFrost );

  // Inner shading
  up = clamp( ( - sdfDir.y ), 0.0, 1.0 );
  left = clamp( ( - sdfDir.x ), 0.0, 1.0 );
  right = clamp( sdfDir.x, 0.0, 1.0 );
  down = clamp( sdfDir.y, 0.0, 1.0 );
  glass = ( glass * vec3( pow( clamp( ( 1.0 - ( ( ( smoothstep( ( uBevel * -0.19 ), ( uBevel * -0.024 ), dist ) * ( ( ( up + ( left * 0.6 ) ) + ( right * 0.3 ) ) + ( down * 0.15 ) ) ) * uInner ) * 2.2 ) ), 0.0, 1.0 ), 0.45454545454545453 ) ) );
  glass = ( glass * vec3( pow( clamp( ( 1.0 - ( ( ( smoothstep( ( uBevel * -0.73 ), ( uBevel * -0.13 ), dist ) * left ) * uInner ) * 2.0 ) ), 0.0, 1.0 ), 0.45454545454545453 ) ) );
  glass = ( glass * vec3( pow( clamp( ( 1.0 - ( ( ( exp( ( - ( ( ( dist + ( uBevel * 0.45 ) ) / ( uBevel * 0.26 ) ) * ( ( dist + ( uBevel * 0.45 ) ) / ( uBevel * 0.26 ) ) ) ) ) * ( ( ( ( right * 0.9 ) + ( up * 0.5 ) ) + ( left * 0.4 ) ) + ( down * 0.3 ) ) ) * uInner ) * 1.5 ) ), 0.0, 1.0 ), 0.45454545454545453 ) ) );

  // Rim light + fresnel. With a pointer on the page the rim faces the cursor instead: a bright
  // lit side and a faint cool bounce on the far side, so the highlight drifts a little as the
  // cursor moves. Only lean the fixed studio lighting toward the cursor (0.4): a full swing
  // reads as fake.
  lightCos = dot( sdfDir, uLightDir );
  facing = clamp( lightCos, 0.0, 1.0 );
  rimCol = mix( vec3( 1.0, 1.0, 1.0 ), mix( vec3( 0.82, 0.9, 1.08 ), vec3( 1.2, 0.95, 0.78 ), smoothstep( 0.1, -0.5, nx ) ), ( down * 0.6 ) );
  away = clamp( ( - lightCos ), 0.0, 1.0 );
  lean = ( uLightMix * 0.4 );
  rimCol = mix( rimCol, vec3( 0.12, 0.6, 1.2 ), ( mix( left, away, lean ) * 0.85 ) );
  rimW = max( ( uDevicePx * 1.1 ), 1.0 );
  glass = ( glass + ( rimCol * vec3( ( ( ( smoothstep( ( rimW * 1.6 ), 0.0, abs( ( dist + ( rimW * 1.8 ) ) ) ) * mix( ( ( ( ( pow( right, 2.0 ) * exp( ( - ( ( local.y / 30.0 ) * ( local.y / 30.0 ) ) ) ) ) * 0.9 ) + ( pow( down, 2.0 ) * 0.2 ) ) + ( pow( left, 2.0 ) * 0.55 ) ), ( ( pow( facing, 2.0 ) * 0.9 ) + ( pow( away, 2.0 ) * 0.55 ) ), lean ) ) * uRim ) + ( ( pow( clamp( ( 1.0 - normal.z ), 0.0, 1.0 ), 6.0 ) * mix( right, facing, lean ) ) * 0.02 ) ) ) ) );

  // Caustic
  glass = ( glass + ( vec3( 1.0, 0.92, 0.86 ) * vec3( ( ( smoothstep( 0.72, 0.98, depth ) * down ) * uCaustic ) ) ) );

  // Pointer light (LIGHT in engine.ts): white laid over the glass, strongest under the
  // pointer and falling off evenly to nothing at its radius.
  glass = mix( glass, vec3( 1.0, 1.0, 1.0 ), ( uLight.w * max( ( 1.0 - ( length( ( ( p - uCenter ) - uLight.xy ) ) / max( uLight.z, 0.001 ) ) ), 0.0 ) ) );

  // The edge of the lens, one pixel soft
  aa = max( ( ( ( abs( sdfDir.x ) / uStretch.x ) + ( abs( sdfDir.y ) / uStretch.y ) ) / uUnit ), 0.0001 );
  mask = ( smoothstep( aa, ( - aa ), dist ) * uLensOn );

  // Foreground layer on top (optionally hidden inside the clear lens)
  stFg = vec2( vUv.x, vUv.y );
  stFront = stFg;
  fgTexel = frontAt( stFront );
  fg = ( fgTexel * vec4( ( 1.0 - ( ( mask * ( 1.0 - uFrost ) ) * uFgHide ) ) ) );

  // Glass drop shadow (tight + ambient), kept close to the glass and faded at the canvas border
  qNear = ( ( abs( ( local - vec2( 0.0, uShOff ) ) ) - uHalf ) + vec2( uRadius ) );
  qFar = ( ( abs( ( local - vec2( 0.0, ( uShOff * 1.6 ) ) ) ) - uHalf ) + vec2( uRadius ) );
  keep = pow( clamp( ( 1.0 - ( ( clamp( ( ( ( ( ( 1.0 - smoothstep( -6.0, uShSoft, ( ( length( max( qNear, 0.0 ) ) + min( max( qNear.x, qNear.y ), 0.0 ) ) - uRadius ) ) ) * uShOp ) + ( ( 1.0 - smoothstep( -10.0, ( uShSoft * 1.5 ), ( ( length( max( qFar, 0.0 ) ) + min( max( qFar.x, qFar.y ), 0.0 ) ) - uRadius ) ) ) * uShOp ) ) * ( ( smoothstep( -0.1, 0.9, ( local.y / uHalf.y ) ) * 0.92 ) + 0.08 ) ) * smoothstep( -4.0, 14.0, dist ) ), 0.0, 0.85 ) * smoothstep( 0.0, 14.0, min( min( px.x, px.y ), min( ( uSize.x - px.x ), ( uSize.y - px.y ) ) ) ) ) * uLensOn ) ), 0.0, 1.0 ), 0.45454545454545453 );

  // Outside the lens the backdrop under its shadow, inside it the glass, and the foreground over both
  col = ( fg + ( mix( vec4( ( base.xyz * vec3( keep ) ), ( base.w + ( ( 1.0 - base.w ) * ( 1.0 - keep ) ) ) ), vec4( clamp( glass, vec3( 0.0 ), vec3( 1.0 ) ), 1.0 ), mask ) * vec4( ( 1.0 - fg.w ) ) ) );
  return max( vec4( col.xyz, col.w ), 0.0 );
}
"#;

thread_local! {
    static EFFECT: RuntimeEffect =
        RuntimeEffect::make_for_shader(FRAGMENT, None).expect("controls glass shader compiles");
    /// The pointer has moved over a window: the cursor light is on (`pointer.active`).
    static POINTER_SEEN: Cell<bool> = const { Cell::new(false) };
}

/// LIGHT in engine.ts: the light of a press.
pub mod light {
    /// How white the glass is under the pointer at full light (0–1): on a light page, and on a dark one.
    pub const STRENGTH: f32 = 0.3;
    pub const STRENGTH_DARK: f32 = 0.16;
    /// How much of the full light a press brings.
    pub const PRESS: f32 = 1.;
    /// The light's radius: `SIZE ×` the glass's longer side, between `SIZE_MIN` and `SIZE_MAX` px.
    pub const SIZE: f32 = 0.9;
    pub const SIZE_MIN: f32 = 36.;
    pub const SIZE_MAX: f32 = 180.;
    /// A press comes up in about `RISE` seconds, overshooting a little (`RISE_BOUNCE`), and sinks
    /// back in `FADE` seconds, without bounce.
    pub const RISE: f32 = 0.24;
    pub const RISE_BOUNCE: f32 = 0.2;
    pub const FADE: f32 = 0.42;
}

/// A view's lights (runtime.ts `View.light`, `aim`, and the shared `pointer`), kept per control.
/// Positions are in the control's host box, CSS px.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lights {
    /// Pointer light: how bright (x, v), where from the lens centre, and why.
    pub glow: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub press: bool,
    pub key: bool,
    /// The held pointer (`beam`), while it is held.
    pub beam: Option<(f32, f32)>,
    /// Cursor light: where it last pointed, in half degrees (9999 = nowhere yet), and its fade.
    pub aim: i32,
    pub dir: [f32; 2],
    pub mix: f32,
    pub active: bool,
}

impl Default for Lights {
    fn default() -> Self {
        let seen = POINTER_SEEN.with(Cell::get);
        Self {
            glow: (0., 0.),
            x: 0.,
            y: 0.,
            press: false,
            key: false,
            beam: None,
            aim: 9999,
            dir: [0., -1.],
            mix: if seen { 1. } else { 0. },
            active: seen,
        }
    }
}

/// Where a view's lens is drawn, in the host box (CSS px): centre and half size as drawn
/// (`lensHx`, `lensHy`: 0 while hidden).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct LensAt {
    pub cx: f32,
    pub cy: f32,
    pub hx: f32,
    pub hy: f32,
}

impl LensAt {
    /// `lens` in design units on a canvas whose top left sits at `origin` in the host box.
    pub fn of(lens: &LensState, unit: f32, origin: (f32, f32)) -> Self {
        let shown = !lens.hidden;
        Self {
            cx: origin.0 + lens.x * unit,
            cy: origin.1 + lens.y * unit,
            hx: if shown { lens.hx * lens.stretch_x * unit } else { 0. },
            hy: if shown { lens.hy * lens.stretch_y * unit } else { 0. },
        }
    }
}

impl Lights {
    /// `pointerLight`'s measure and spring, once a frame. `over`: the held pointer is over the
    /// host, and the host is enabled. Returns whether the light still moves.
    pub fn step(&mut self, dt: f32, at: LensAt, over: bool) -> bool {
        // (Only a held pointer that has not lit this glass yet can light it.)
        if at.hx > 0. && !self.press {
            if let Some((bx, by)) = self.beam {
                if over && (bx - at.cx).abs() <= at.hx && (by - at.cy).abs() <= at.hy {
                    self.press = true;
                    self.x = bx - at.cx;
                    self.y = by - at.cy;
                }
            }
        }
        let held = self.press || self.key;
        let target = if held { light::PRESS } else { 0. };
        let spring = if held {
            Motion { omega: std::f32::consts::TAU / light::RISE.max(0.01), zeta: (1. - light::RISE_BOUNCE).clamp(0.05, 1.) }
        } else {
            Motion { omega: std::f32::consts::TAU / light::FADE.max(0.01), zeta: 1. }
        };
        let (mut x, mut v) = self.glow;
        let moving = !step(&mut x, &mut v, target, spring, dt);
        self.glow = (x, v);

        // The cursor light's fade (`pointer.mix`).
        let mix_target = if self.active { 1. } else { 0. };
        self.mix += (mix_target - self.mix) * (dt * 6.).min(1.);
        if (self.mix - mix_target).abs() < 0.002 {
            self.mix = mix_target;
        }
        moving || self.mix != mix_target
    }

    /// The pointer let go (`lift`).
    pub fn lift(&mut self) {
        self.beam = None;
        self.press = false;
    }

    /// Space or Enter held on the focused control lights it at its centre (`key`).
    pub fn key(&mut self, down: bool) {
        if down && !self.key && !self.press {
            self.x = 0.;
            self.y = 0.;
        }
        self.key = down;
    }

    /// The pointer moved to `(x, y)` in the host box: aims the cursor light in half-degree steps
    /// (`aimLight`). Returns whether anything a frame shows changed.
    pub fn point(&mut self, x: f32, y: f32, at: LensAt) -> bool {
        POINTER_SEEN.with(|s| s.set(true));
        let woke = !self.active;
        self.active = true;
        let (dx, dy) = (x - at.cx, y - at.cy);
        let aim = if dx.hypot(dy) > 0.5 { (dy.atan2(dx) * (360. / std::f32::consts::PI)).round() as i32 } else { self.aim };
        let turned = aim != self.aim;
        if turned {
            self.aim = aim;
            let a = aim as f32 * std::f32::consts::PI / 360.;
            self.dir = [a.cos(), a.sin()];
        }
        woke || (turned && self.mix > 0.)
    }

    /// `uLight`: centre from the lens centre and radius (design units), and how white.
    pub fn uniform(&self, at: LensAt, unit: f32, theme: GlassTheme) -> [f32; 4] {
        let shine = self.glow.0.clamp(0., 1.);
        let strength = if theme == GlassTheme::Dark { light::STRENGTH_DARK } else { light::STRENGTH };
        let span = (light::SIZE * 2. * at.hx.max(at.hy)).clamp(light::SIZE_MIN, light::SIZE_MAX);
        if shine > 0. { [self.x / unit, self.y / unit, span / unit, shine * strength.clamp(0., 1.)] } else { [0., 0., 1., 0.] }
    }
}

/// One frame of a view: the canvas (CSS px), its unit, its `bg` layer and its lens, and the
/// light uniforms.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    /// CSS px per design unit.
    pub unit: f32,
    pub bg: Backdrop,
    pub lens: LensState,
    pub theme: GlassTheme,
    /// What the glass sits on (`--glass-surface`); `None`: the theme's surface.
    pub surface: Option<Color>,
    pub light: [f32; 4],
    pub light_dir: [f32; 2],
    pub light_mix: f32,
}

/// The `bg` layer and its mip chain, kept between frames: made again only when the layer changes.
/// The finished picture is kept too, as the web's canvas keeps its last one: a frame that has not
/// changed is drawn again without running the shader.
#[derive(Default)]
pub struct Layers {
    key: Option<(Backdrop, i32, i32, u32)>,
    surfaces: Vec<sk::Surface>,
    levels: Vec<sk::Image>,
    shown: Option<(Frame, u32, sk::Image)>,
    out: Option<sk::Surface>,
}

impl Layers {
    fn update(&mut self, canvas: &sk::Canvas, bg: &Backdrop, w: i32, h: i32, s: f32) -> bool {
        let key = (*bg, w, h, s.to_bits());
        if self.key == Some(key) && !self.levels.is_empty() {
            return true;
        }
        // Drop the old pictures first, so drawing into their surfaces copies nothing.
        self.levels.clear();
        let mut sizes = vec![(w, h)];
        while sizes.len() < LEVELS && *sizes.last().unwrap() != (1, 1) {
            let (pw, ph) = *sizes.last().unwrap();
            sizes.push(((pw / 2).max(1), (ph / 2).max(1)));
        }
        if self.surfaces.iter().map(|s| (s.width(), s.height())).ne(sizes.iter().copied()) {
            self.surfaces.clear();
            for &(w, h) in &sizes {
                let Some(surface) = canvas.new_surface(&sk::ImageInfo::new_n32_premul((w, h), None), None) else {
                    return false;
                };
                self.surfaces.push(surface);
            }
        }
        // Level 0: the layer, cleared and scaled to CSS px (`render`'s setTransform(dpr)).
        let c = self.surfaces[0].canvas();
        c.clear(sk::Color::TRANSPARENT);
        c.save();
        c.scale((s, s));
        draw_backdrop(c, bg);
        c.restore();
        self.levels.push(self.surfaces[0].image_snapshot());
        // generateMipmap: each level the one above it, halved (linear sampling at half scale is
        // the 2 × 2 box filter).
        for i in 1..sizes.len() {
            let prev = self.levels[i - 1].clone();
            let (w, h) = sizes[i];
            let c = self.surfaces[i].canvas();
            c.clear(sk::Color::TRANSPARENT);
            let dst = sk::Rect::from_wh(w as f32, h as f32);
            let mut paint = Paint::default();
            paint.set_blend_mode(sk::BlendMode::Src);
            c.draw_image_rect_with_sampling_options(&prev, None, dst, sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None), &paint);
            self.levels.push(self.surfaces[i].image_snapshot());
        }
        self.key = Some(key);
        true
    }
}

/// A control's canvas: a rect (its place and size, as the web's absolute `<canvas>`) that draws
/// the control's glass. Pointer events pass through it (`pointer-events-none`).
#[derive(Clone)]
pub struct GlassCanvas {
    frame: Frame,
    rect: RectElement,
    layers: Rc<RefCell<Layers>>,
}

impl PartialEq for GlassCanvas {
    fn eq(&self, other: &Self) -> bool {
        self.frame == other.frame && self.rect == other.rect
    }
}

impl GlassCanvas {
    /// `rect` places and sizes the canvas; `layers` keeps its layer between frames (one per
    /// control: `use_hook(Default::default)`).
    pub fn wrap(frame: Frame, layers: Rc<RefCell<Layers>>, rect: Rect) -> Element {
        let Element::Element { key, element, elements } = rect.into() else {
            unreachable!("rect() is an element")
        };
        let rect = Rect::try_downcast(element.as_ref()).expect("rect() is a RectElement");
        Element::Element { key, element: Rc::new(GlassCanvas { frame, rect, layers }), elements }
    }
}

impl ElementExt for GlassCanvas {
    fn changed(&self, other: &Rc<dyn ElementExt>) -> bool {
        (other.as_ref() as &dyn Any).downcast_ref::<Self>().is_none_or(|o| o != self)
    }

    fn diff(&self, other: &Rc<dyn ElementExt>) -> DiffModifies {
        let Some(o) = (other.as_ref() as &dyn Any).downcast_ref::<Self>() else {
            return DiffModifies::all();
        };
        let old: Rc<dyn ElementExt> = Rc::new(o.rect.clone());
        let mut diff = self.rect.diff(&old);
        if o.frame != self.frame {
            diff.insert(DiffModifies::STYLE);
        }
        diff
    }

    fn layout(&'_ self) -> Cow<'_, LayoutData> {
        self.rect.layout()
    }

    fn effect(&'_ self) -> Option<Cow<'_, EffectData>> {
        self.rect.effect()
    }

    fn style(&'_ self) -> Cow<'_, StyleState> {
        self.rect.style()
    }

    fn text_style(&'_ self) -> Cow<'_, TextStyleData> {
        self.rect.text_style()
    }

    fn accessibility(&'_ self) -> Cow<'_, AccessibilityData> {
        self.rect.accessibility()
    }

    fn layer(&self) -> Layer {
        self.rect.layer()
    }

    fn is_transparent(&self) -> bool {
        true
    }

    fn is_point_inside(&self, _: EventMeasurementContext) -> bool {
        false
    }

    fn clip(&self, context: ClipContext) {
        self.rect.clip(context)
    }

    fn render(&self, ctx: RenderContext) {
        let f = &self.frame;
        let s = ctx.scale_factor as f32;
        let area = ctx.layout_node.area;
        // `resizeLayers`: the canvas in device px.
        let dev_w = (f.width * s).round().max(2.);
        let dev_h = (f.height * s).round().max(2.);
        let mut layers = self.layers.borrow_mut();
        if !layers.update(ctx.canvas, &f.bg, dev_w as i32, dev_h as i32, s) {
            return;
        }

        // The canvas sits on whole device pixels, as a canvas element does.
        let (x0, y0) = (area.min_x().round(), area.min_y().round());
        if let Some((shown, scale, image)) = &layers.shown {
            if shown == f && *scale == s.to_bits() {
                ctx.canvas.draw_image(image, (x0, y0), None);
                return;
            }
        }

        let tokens = glass_tokens(f.theme);
        let l = &f.lens;
        let surface = f.surface.map_or(hex_to_rgb(tokens.surface), |c| [c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255.]);
        let real_levels = (dev_w.max(dev_h).log2().floor() + 1.).min(LEVELS as f32);
        let uniforms: [(&str, &[f32]); 32] = [
            ("uSize", &[dev_w, dev_h]),
            ("uUnit", &[f.unit * s]),
            ("uDevicePx", &[1. / (f.unit * s)]),
            ("uBlurShift", &[(f.unit * s / SHADER_DPR_REF).max(1e-3).log2()]),
            ("uCenter", &[l.x, l.y]),
            ("uHalf", &[l.hx.max(0.5), l.hy.max(0.5)]),
            ("uRadius", &[l.radius.min(l.hx.min(l.hy) - 0.5).max(0.)]),
            ("uBevel", &[l.bevel.max(1.)]),
            ("uRefract", &[l.refract]),
            ("uMag", &[l.mag]),
            ("uDisp", &[l.disp]),
            ("uBlurC", &[l.blur_center]),
            ("uBlurE", &[l.blur_edge]),
            ("uFrost", &[l.frost]),
            ("uRim", &[l.rim]),
            ("uCaustic", &[l.caustic]),
            ("uInner", &[l.inner]),
            ("uTopRefl", &[l.top_refl]),
            ("uShOp", &[l.shadow_opacity]),
            ("uShSoft", &[l.shadow_softness]),
            ("uShOff", &[l.shadow_offset]),
            ("uStretch", &[l.stretch_x, l.stretch_y]),
            ("uShift", &[l.shift_x, 0.]),
            ("uFrostCenter", &hex_to_rgb(l.frost_center.unwrap_or(tokens.frost_center))),
            ("uFrostEdge", &hex_to_rgb(l.frost_edge.unwrap_or(tokens.frost_edge))),
            ("uSurface", &surface),
            ("uLensOn", &[if l.hidden { 0. } else { 1. }]),
            ("uFgHide", &[0.]),
            ("uLightDir", &f.light_dir),
            ("uLightMix", &[f.light_mix]),
            ("uLight", &f.light),
            ("uMaxLod", &[real_levels - 1.]),
        ];

        let picture = EFFECT.with(|effect| {
            let mut data = vec![0u8; effect.uniform_size()];
            for (name, v) in uniforms {
                let u = effect.find_uniform(name).unwrap_or_else(|| panic!("no uniform {name}"));
                for (i, x) in v.iter().enumerate() {
                    data[u.offset() + i * 4..u.offset() + i * 4 + 4].copy_from_slice(&x.to_ne_bytes());
                }
            }
            let sampling = sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None);
            let clear = sk::shaders::color(sk::Color::TRANSPARENT);
            let children = effect
                .children()
                .iter()
                .map(|c| {
                    let name = c.name();
                    let shader = match name.strip_prefix("uBack").and_then(|i| i.parse::<usize>().ok()) {
                        Some(i) => {
                            let img = &layers.levels[i.min(layers.levels.len() - 1)];
                            let m = sk::Matrix::scale((dev_w / img.width() as f32, dev_h / img.height() as f32));
                            img.to_shader((sk::TileMode::Clamp, sk::TileMode::Clamp), sampling, &m).unwrap_or_else(|| clear.clone())
                        }
                        None => clear.clone(),
                    };
                    ChildPtr::Shader(shader)
                })
                .collect::<Vec<_>>();
            let shader = effect.make_shader(sk::Data::new_copy(&data), &children, None)?;
            let mut paint = Paint::default();
            paint.set_shader(shader);
            paint.set_blend_mode(sk::BlendMode::Src);
            Some(paint)
        });
        let Some(paint) = picture else { return };
        let (w, h) = (dev_w as i32, dev_h as i32);
        layers.shown = None;
        if layers.out.as_ref().is_none_or(|o| (o.width(), o.height()) != (w, h)) {
            layers.out = ctx.canvas.new_surface(&sk::ImageInfo::new_n32_premul((w, h), None), None);
        }
        let Some(out) = layers.out.as_mut() else { return };
        out.canvas().draw_rect(sk::Rect::from_wh(dev_w, dev_h), &paint);
        let image = out.image_snapshot();
        ctx.canvas.draw_image(&image, (x0, y0), None);
        layers.shown = Some((*f, s.to_bits(), image));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_compiles_with_every_uniform() {
        let effect = match RuntimeEffect::make_for_shader(FRAGMENT, None) {
            Ok(e) => e,
            Err(e) => panic!("{e}"),
        };
        assert_eq!(effect.children().len(), LEVELS + 1);
        assert_eq!(effect.uniforms().len(), 32);
    }

    #[test]
    fn aim_turns_in_half_degrees() {
        let mut l = Lights { active: true, mix: 1., ..Lights::default() };
        let at = LensAt { cx: 0., cy: 0., hx: 10., hy: 10. };
        assert!(l.point(10., 0., at));
        assert_eq!(l.aim, 0);
        // Straight down is 90 degrees: 180 half degrees.
        l.point(0., 10., at);
        assert_eq!(l.aim, 180);
        assert!((l.dir[0]).abs() < 1e-6 && (l.dir[1] - 1.).abs() < 1e-6);
        // Too close to tell: keeps where it was.
        assert!(!l.point(0.2, 0.1, at));
        assert_eq!(l.aim, 180);
    }

    #[test]
    fn a_held_pointer_lights_the_glass_where_it_lands() {
        let mut l = Lights::default();
        let at = LensAt { cx: 50., cy: 20., hx: 30., hy: 15. };
        l.beam = Some((60., 25.));
        l.step(1. / 60., at, true);
        assert!(l.press && l.x == 10. && l.y == 5.);
        let u = l.uniform(at, 0.5, GlassTheme::Dark);
        // span = clamp(0.9 * 2 * 30, 36, 180) = 54 px; in design units at 0.5 px each.
        assert_eq!((u[0], u[1], u[2]), (20., 10., 108.));
        assert!(u[3] > 0. && u[3] <= 0.16);
        l.lift();
        let mut frames = 0;
        while l.step(1. / 60., at, false) {
            frames += 1;
            assert!(frames < 200);
        }
        assert_eq!(l.uniform(at, 0.5, GlassTheme::Dark), [0., 0., 1., 0.]);
        // Outside the lens a held pointer lights nothing.
        l.beam = Some((95., 20.));
        l.step(1. / 60., at, true);
        assert!(!l.press);
    }
}
