//! The look of a frame (3D-3 C5) as every colour program reads it (`scene3d_look.hlsli`):
//! distance fog, colour grade, sky gradient and sky tint, with the values the CPU renderer
//! takes (`Options::fog_*`, `knorke_scene3d::look::Look`, `Lights::sky_tint`), and the legacy
//! directional shading (`Options::sun_dir`, `sun_strength`). The look pass (C6,
//! `scene3d_look.frag`) adds what the CPU does after shading: palette, dither and outlines.
//! Ambient occlusion (C10, [`AmbientOcclusion`]) shades the opaque picture before both; the
//! CPU has none.

use knorke_math::{LUMA_709, Srgba8, Vec3, Vec3Ext};
use knorke_scene3d::light::color_scaled;
use knorke_scene3d::look::Look;
use knorke_scene3d::palette::Palette;
use knorke_scene3d::scene::{FogBank, MAX_FOGS};

use crate::view::ViewUniform;

/// Fragment uniform of the colour programs, `float4` rows: fog colour (linear, w = 1 fog on);
/// fog start, end, the light left at the end (clamped to 0..1) and the near plane (the view
/// depth of a fragment is near / depth); grade factor per channel and saturation; zenith colour
/// (linear) and the sine of the gradient height (0 = no gradient); sky tint (rgb); luma weights
/// of the grade (`LUMA_709`); switches as bits (grade on, sky tint on); the legacy sun's
/// normalized direction and strength (0 = off; the programs use it unlit only).
pub type LookUniform = [[f32; 4]; 8];

/// Distance fog: the CPU's `fog_start`, `fog_end`, `fog_min` and `fog_color`; off while the end
/// is not beyond the start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// Full light up to here (view depth).
    pub start: f32,
    /// `min` from here on.
    pub end: f32,
    /// Light that remains at the end and beyond (0..1).
    pub min: f32,
    /// Colour the distance fades to; alpha is ignored.
    pub color: Srgba8,
}

impl Default for Fog {
    /// Off, black: the CPU's defaults.
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 0.0,
            min: 0.0,
            color: Srgba8::BLACK,
        }
    }
}

/// The uniform of a frame: `fog`, the grade and gradient of `look`, `sky_tint` (Some with
/// lighting, as the CPU tints only then), the view's `near` plane and the legacy sun (the CPU's
/// `sun_dir` and `sun_strength`, off unless the strength is above 0).
pub fn look_uniform(
    fog: &Fog,
    look: &Look,
    sky_tint: Option<[f32; 3]>,
    near: f32,
    sun: ([f32; 3], f32),
) -> LookUniform {
    let on = |b: bool| if b { 1.0 } else { 0.0 };
    let c = fog.color.to_linear();
    let fog_on = fog.end > fog.start;
    let (factor, sat) = look.grade.unwrap_or(([1.0; 3], 1.0));
    // the CPU keeps the zenith on its 0..255 scale; the GPU's colours are 0..1
    let (zenith, top) = look
        .sky
        .map_or(([0.0; 3], 0.0), |(z, t)| (z.map(|v| v / 255.0), t));
    let tint = sky_tint.unwrap_or([1.0; 3]);
    let bits = |v: u32| f32::from_bits(v);
    let (dir, strength) = sun;
    // the CPU's legacy_sun: the direction normalized once per frame
    let dir = Vec3::new(dir[0], dir[1], dir[2]).normalized();
    let strength = if strength > 0.0 { strength } else { 0.0 };
    [
        [c.r, c.g, c.b, on(fog_on)],
        [fog.start, fog.end, fog.min.clamp(0.0, 1.0), near],
        [factor[0], factor[1], factor[2], sat],
        [zenith[0], zenith[1], zenith[2], top],
        [tint[0], tint[1], tint[2], 0.0],
        [LUMA_709[0], LUMA_709[1], LUMA_709[2], 0.0],
        [
            bits(look.grade.is_some() as u32),
            bits(sky_tint.is_some() as u32),
            0.0,
            0.0,
        ],
        [dir.x, dir.y, dir.z, strength],
    ]
}

/// Outlines from depth jumps and normal creases, the CPU's `outline_*` options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outlines {
    /// Relative depth jump that counts as an edge (0.1 = 10 %).
    pub depth: f32,
    /// Normal crease: edge if the dot product of two neighbour normals is below this.
    pub normal: f32,
    /// Outline colour; alpha is ignored.
    pub color: Srgba8,
    /// Share of `color` in an outline pixel (0..1); the rest is the pixel's own colour.
    pub mix: f32,
}

impl Default for Outlines {
    /// The CPU's defaults.
    fn default() -> Self {
        Self {
            depth: 0.15,
            normal: 0.5,
            color: Srgba8::BLACK,
            mix: 1.0,
        }
    }
}

/// Shade where little of the light around reaches (ambient occlusion, 3D-3 C10): the crease
/// between floor and wall, the joints of a relief, the ground under a thing. Each pixel looks
/// around in the frame's own depth buffer for surfaces that rise above its face within
/// `radius`, and loses the share of the light a matte face would take from behind them: a
/// floor right at a high wall keeps half its light.
///
/// Only the GPU renderer knows it. The shade lies over the finished opaque picture; fog covers
/// it as it covers the surface, and transparent draws come after it. What the picture does not
/// show casts none: the far side of a thing, and what lies beyond the picture's edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientOcclusion {
    /// How far a surface looks for what stands in its light, in world units. What stands
    /// farther than half of it counts less and less; the shade of a wall on a floor is gone
    /// at about three quarters. Not above 0 = off.
    pub radius: f32,
    /// Share of the shade that is laid on (clamped to 1); not above 0 = off.
    pub strength: f32,
    /// With `Options3d::lighting`: it takes only the light from all around, so sun and lamps
    /// light a corner as fully as an open floor. `false` = it lies over all light.
    pub ambient_only: bool,
    /// How thick things are taken to be, in world units: a pole or a leg then shades only the
    /// part of the light it really stands in, without a dark halo on the wall behind it. Take
    /// about the thickness of a limb; thinner than that and walls count as boards, so corners
    /// get lighter. 0 = endless, whatever the picture shows reaches back without end.
    pub thickness: f32,
    /// Works out the shade at half the width and height, for large pictures: cheaper, and a
    /// little softer at edges.
    pub half_size: bool,
}

impl Default for AmbientOcclusion {
    /// Two units around, the full shade, over all light.
    fn default() -> Self {
        Self {
            radius: 2.0,
            strength: 1.0,
            ambient_only: false,
            thickness: 0.0,
            half_size: false,
        }
    }
}

/// Light that surfaces send on to others near them, as far as the picture shows both: a red wall
/// in the sun tints the floor before it, cloth that glows lights the hands. It comes from the
/// opaque picture, once and not on and on, and lies over the light around. A few frames smooth it,
/// so a change of light takes about ten to arrive. A surface without any light stays black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounce {
    /// Light from farther away than this does not count (world units); it fades out over the last
    /// third. Not above 0 = off.
    pub reach: f32,
    /// How much of that light arrives, 1 = as much as in a matte world; not above 0 = off.
    pub strength: f32,
}

impl Default for Bounce {
    /// Two units around, as in a matte world.
    fn default() -> Self {
        Self {
            reach: 2.0,
            strength: 1.0,
        }
    }
}

/// Fragment uniform of the programs that shade the opaque picture by its own depth
/// (`scene3d_ambient.hlsli`), `float4` rows: projection (cx, cy, focal, near, as
/// `ViewUniform`); radius, strength, target width and height in pixels; the fog's colour as
/// the picture shows it (linear, graded; w = 1 fog on); fog start, end and the light left at
/// the end, 1 = the occlusion map has half the size; how far contact shadows reach, how many
/// capsules, how thick things are in the occlusion (0 = endless), 1 = the second draw under fog;
/// the strength of the bounced light and three unused.
pub type OcclusionUniform = [[f32; 4]; 6];

/// The uniform of `occlusion` for a frame with the view uniform `view` (its projection and
/// target size), `None` while it is off. `fog` and `look` are the frame's: under fog the shade
/// takes the fog's share of the picture's colour at its depth.
pub fn occlusion_uniform(
    occlusion: &AmbientOcclusion,
    view: &[[f32; 4]; 6],
    fog: &Fog,
    look: &Look,
) -> Option<OcclusionUniform> {
    if !(occlusion.radius > 0.0 && occlusion.strength > 0.0) {
        return None;
    }
    let mut uniform = shade_uniform(view, fog, look);
    uniform[1][..2].copy_from_slice(&[occlusion.radius, occlusion.strength.clamp(0.0, 1.0)]);
    uniform[3][3] = if occlusion.half_size { 1.0 } else { 0.0 };
    uniform[4][2] = occlusion.thickness;
    Some(uniform)
}

/// The same for the passes that light the picture once more: contact shadows that reach `contact`
/// world units, the ambient occlusion that is on the light around alone, so many `capsules` and
/// bounced light; `None` while there is none of them.
#[cfg(feature = "gpu")]
pub(crate) fn relight_uniform(
    contact: Option<f32>,
    around: Option<&AmbientOcclusion>,
    capsules: usize,
    bounce: Option<&Bounce>,
    view: &[[f32; 4]; 6],
    fog: &Fog,
    look: &Look,
) -> Option<OcclusionUniform> {
    let around = around.and_then(|a| occlusion_uniform(a, view, fog, look));
    if contact.is_none() && around.is_none() && capsules == 0 && bounce.is_none() {
        return None;
    }
    let mut uniform = around.unwrap_or_else(|| shade_uniform(view, fog, look));
    uniform[4][..2].copy_from_slice(&[contact.unwrap_or(0.0), capsules as f32]);
    uniform[5][0] = bounce.map_or(0.0, |b| b.strength);
    Some(uniform)
}

/// What both have in common: the view and the fog.
fn shade_uniform(view: &[[f32; 4]; 6], fog: &Fog, look: &Look) -> OcclusionUniform {
    let fog_on = fog.end > fog.start;
    let c = fog.color.to_linear();
    // the opaque programs grade the fogged colour; the grade is linear, so the fog's share is
    // the graded fog colour times its weight
    let shade = look.grade([c.r, c.g, c.b]);
    [
        view[4],
        [0.0, 0.0, view[5][0], view[5][1]],
        [shade[0], shade[1], shade[2], if fog_on { 1.0 } else { 0.0 }],
        [fog.start, fog.end, fog.min.clamp(0.0, 1.0), 0.0],
        [0.0; 4],
        [0.0; 4],
    ]
}

/// Mist that shows the light in it: the beam of a flashlight, the sun between pillars. It lies
/// on the floor and thins out upwards, hides what is far and glows where sun and lamps reach it
/// past their shadows. Only the GPU renderer knows it, and only with `lighting`. It lies over the
/// opaque picture; transparent draws come after it and stay clear. Below the lowest thing that
/// casts a shadow the sun counts as shining everywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mist {
    /// Share of the light lost per world unit at the floor (0.02 = a haze); not above 0 = off.
    pub density: f32,
    /// Height of the floor (world y); below it the mist is as thick as there.
    pub floor: f32,
    /// This far above the floor about a third of the mist is left.
    pub height: f32,
    /// The mist ends this far from the eye; the sky is seen through that much of it.
    pub reach: f32,
    /// How much of the light goes on ahead, 0 (everywhere alike) to 0.9: the higher, the more it
    /// glows towards the sun and the less with it in the back.
    pub ahead: f32,
    /// Share of the light from everywhere the mist takes: the less, the less it greys the
    /// picture and the more the beams stand out. 1 = as real mist.
    pub around: f32,
    /// How much brighter the beams of the lamps are than in real mist. Their light falls off
    /// slower than a real lamp's, which is brightest where it starts.
    pub lamps: f32,
    /// How uneven it is, 0 (the same everywhere) to 1 (from none to twice as thick).
    pub patches: f32,
    /// How wide a patch is, in world units.
    pub patch: f32,
    /// How far the patches drift, in world units a second of `Frame3d::time`.
    pub drift: Vec3,
}

impl Default for Mist {
    /// A light haze as high as a room.
    fn default() -> Self {
        Self {
            density: 0.02,
            floor: 0.0,
            height: 4.0,
            reach: 60.0,
            ahead: 0.5,
            around: 0.5,
            lamps: 6.0,
            patches: 0.0,
            patch: 4.0,
            drift: Vec3::default(),
        }
    }
}

/// Fragment uniform of the mist programs (`scene3d_mist.hlsli`), `float4` rows: projection (cx,
/// cy, focal, near, as `ViewUniform`); density, floor, 1 / height, reach; target width and height
/// in pixels, the share that goes on ahead; the factors of the light around and the lamps; how
/// far the patches have drifted and how uneven they are; 1 / their size.
pub type MistUniform = [[f32; 4]; 6];

/// The uniform of `mist` for a frame with the view uniform `view` at `time` seconds, `None` while it
/// is off.
pub fn mist_uniform(mist: &Mist, view: &[[f32; 4]; 6], time: f64) -> Option<MistUniform> {
    let size = mist.patch.max(1e-3);
    // the pattern comes again after 256 patches; they are half as high as wide
    let gone = |speed: f32, per: f64| {
        let far = f64::from(speed) * time * per / f64::from(size);
        if far.is_finite() {
            far.rem_euclid(256.0) as f32
        } else {
            0.0
        }
    };
    let d = mist.drift;
    (mist.density > 0.0 && mist.height > 0.0 && mist.reach > 0.0).then(|| {
        [
            view[4],
            [mist.density, mist.floor, 1.0 / mist.height, mist.reach],
            [view[5][0], view[5][1], mist.ahead.clamp(0.0, 0.9), 0.0],
            [mist.around, mist.lamps, 0.0, 0.0],
            [
                gone(d.x, 1.0),
                gone(d.y, 2.0),
                gone(d.z, 1.0),
                mist.patches.clamp(0.0, 1.0),
            ],
            [1.0 / size, 0.0, 0.0, 0.0],
        ]
    })
}

/// Uniform of the mist program for the banks of a scene (`Fogs` of `scene3d_mist.frag`): how many,
/// then per bank its middle (1 = round), 1 / half its size and how soft its edge is, colour and
/// density, own light.
pub type FogUniform = [[f32; 4]; 1 + 4 * MAX_FOGS];

/// The uniform of `banks` and that of `mist` with them, seen as in [`mist_uniform`]; `None`
/// without any bank.
pub fn fog_uniform(
    banks: &[FogBank],
    mist: Option<&Mist>,
    view: &[[f32; 4]; 6],
    time: f64,
) -> Option<(MistUniform, FogUniform)> {
    let mut rows = [[0.0; 4]; 1 + 4 * MAX_FOGS];
    let eye = Vec3::new(view[0][0], view[0][1], view[0][2]);
    let (mut count, mut far) = (0, 0.0_f32);
    let all = banks.iter().filter(|b| b.density > 0.0).take(MAX_FOGS);
    for (bank, to) in all.zip(rows[1..].as_chunks_mut::<4>().0) {
        let half = [bank.half.x, bank.half.y, bank.half.z].map(|v| v.max(1e-3));
        let c = bank.color.to_linear();
        let [r, g, b] = color_scaled(bank.glow.0, bank.glow.1);
        let round = f32::from(u8::from(bank.round));
        *to = [
            [bank.at.x, bank.at.y, bank.at.z, round],
            [
                1.0 / half[0],
                1.0 / half[1],
                1.0 / half[2],
                bank.soft.clamp(1e-3, 1.0),
            ],
            [c.r, c.g, c.b, bank.density],
            [r, g, b, 0.0],
        ];
        count += 1;
        far = far.max((bank.at - eye).length() + bank.half.length());
    }
    rows[0][0] = f32::from_bits(count);
    let plain = Mist::default();
    let mut uniform = mist.and_then(|m| mist_uniform(m, view, time));
    let reach = uniform.map_or(0.0, |u| u[1][3]);
    let air = uniform.get_or_insert_with(|| {
        let mut air = mist_uniform(&plain, view, time).unwrap_or_default();
        air[1][0] = 0.0;
        air[3][0] = 1.0;
        air
    });
    air[1][3] = far.max(reach);
    air[2][3] = reach;
    uniform.filter(|_| count > 0).map(|u| (u, rows))
}

/// Exposure that follows the picture as an eye or a camera does: in the dark it opens up, in a
/// bright light it closes. Only the GPU renderer knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exposure {
    /// Brightness (linear, 0..1) the mean of the picture is brought to, within the factors.
    pub aim: f32,
    /// Smallest and largest factor on the light. At 1 the picture stays as it is; above it white
    /// stays white and what is near it changes less.
    pub factor: (f32, f32),
    /// Seconds in which the eye goes two thirds of the way to another brightness, by
    /// `Frame3d::time`. The first picture starts out used to its own.
    pub seconds: f32,
}

impl Default for Exposure {
    /// Up to twice as bright in the dark, never darker.
    fn default() -> Self {
        Self {
            aim: 0.1,
            factor: (1.0, 2.0),
            seconds: 0.8,
        }
    }
}

/// Blur of what lies far behind the thing the picture is about, and of what is close before the
/// eye. A transparent draw blurs with what it covers. Only the GPU renderer knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    /// View depth up to which all is sharp.
    pub distance: f32,
    /// How far a point at the horizon spreads, as a share of the picture's height; not above 0 =
    /// no blur.
    pub blur: f32,
    /// View depth from which on all is sharp, at most `distance`. What is nearer runs over the
    /// sharp things behind its edge; at half this depth it spreads by `blur`, and nearer no
    /// more. 0 = what is near stays sharp, unlike with a real lens.
    pub near: f32,
}

/// What a film camera adds to the finished picture. Only the GPU renderer knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Film {
    /// How dark the corners get: 0 = as they are, 1 = black.
    pub rim: f32,
    /// How strong its grain is, 24 pictures a second: 0 = none, 0.1 = plain to see. A grain is as
    /// large as a pixel of a picture 1080 high.
    pub grain: f32,
    /// How far red and blue stand apart from green in the corners, as a share of the picture's
    /// height, as through a cheap lens: 0 = not at all, 0.002 = a trace. None of it in the middle.
    pub fringe: f32,
}

/// What bright light does inside the lens: a soft glow around it, blurred images of it on the line
/// through the middle of the picture, a ring around the middle, and dirt on the glass where the
/// glow falls on it. Only what the picture shows counts, so it fades before a light leaves the
/// picture or something covers it. Only the GPU renderer knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flare {
    /// Brightness (linear; white is 1) from which on light flares; it does so fully a quarter
    /// above.
    pub threshold: f32,
    /// Strength of the glow around the light; 0 = none, as with the other three.
    pub glow: f32,
    /// Strength of its images.
    pub ghosts: f32,
    /// Strength of the ring.
    pub halo: f32,
    /// How much brighter the glow is on smears and dust.
    pub dirt: f32,
}

impl Default for Flare {
    /// Plain to see around lamps in the dark, a haze towards the sun.
    fn default() -> Self {
        Self {
            threshold: 0.8,
            glow: 0.5,
            ghosts: 0.25,
            halo: 0.15,
            dirt: 1.0,
        }
    }
}

/// Fragment uniform of the flare programs (`scene3d_flare.hlsli`), `float4` rows: threshold,
/// glow, ghosts, halo; dirt, width of the picture over its height.
pub type FlareUniform = [[f32; 4]; 2];

/// The uniform of `flare` for a picture of `size` pixels.
pub fn flare_uniform(flare: &Flare, size: (u32, u32)) -> FlareUniform {
    let f = flare;
    let some = |v: f32| v.max(0.0);
    [
        [
            f.threshold.max(1e-3),
            some(f.glow),
            some(f.ghosts),
            some(f.halo),
        ],
        [some(f.dirt), size.0 as f32 / size.1 as f32, 0.0, 0.0],
    ]
}

/// Fragment uniform of the lens programs (`scene3d_lens.hlsli`), `float4` rows: near plane, the
/// distances up to and from which all is sharp with the blur in pixels between them; width and
/// height, share of the way the exposure goes, grain; aim, factors, 1 = exposure on; how dark the
/// corners are, pixels a side of a grain, its picture, how far the colours part in the corners in
/// pixels; 1 = flare on, 1 = colour table on (the renderer sets both).
pub type LensUniform = [[f32; 4]; 5];

/// The uniform of a frame of `size` pixels, `since` seconds after the last one (`None` = there
/// was none), with what the film adds at a time in seconds.
pub fn lens_uniform(
    exposure: Option<&Exposure>,
    focus: Option<&Focus>,
    near: f32,
    size: (u32, u32),
    since: Option<f32>,
    film: Option<(Film, f64)>,
) -> LensUniform {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let share = |e: &Exposure| {
        since
            .filter(|_| e.seconds > 0.0)
            .map_or(1.0, |t| 1.0 - (-t / e.seconds).exp())
    };
    let (film, time) = film.unwrap_or_default();
    let picture = (time * 24.0).rem_euclid(4096.0) as f32;
    [
        focus.map_or([near, 0.0, 0.0, 0.0], |f| {
            let from = f.near.clamp(0.0, f.distance.max(0.0));
            [near, f.distance, f.blur.max(0.0) * h, from]
        }),
        [w, h, exposure.map_or(0.0, share), film.grain.max(0.0)],
        exposure.map_or([0.0; 4], |e| [e.aim, e.factor.0, e.factor.1, 1.0]),
        [
            film.rim.clamp(0.0, 1.0),
            (h / 1080.0).round().max(1.0),
            picture.floor(),
            film.fringe.max(0.0) * h,
        ],
        [0.0; 4],
    ]
}

/// Uniform of the motion since the last frame (`scene3d_motion.hlsli`), `float4` rows: what the last
/// view's right, up and forward are to a direction of this one, w = how far the eye has moved
/// along each; projection (cx, cy, focal, near) of this view; cx, cy and focal of the last one
/// and the share of the way the shutter is open for; the longest streak and the side of a tile of
/// `scene3d_way_tiles.frag` in pixels, unused; how the scene is drawn: shifted by so many of its
/// pixels right and down, at which share of the size, 1 = something moved by itself.
pub type MotionUniform = [[f32; 4]; 7];

/// Longest streak as a share of the picture's height.
const LONGEST_STREAK: f32 = 0.09;
/// Pixels a side that the first step to the tiles puts into one.
pub(crate) const WAY_BLOCK: u32 = 8;

/// Eye moves beyond this (world units) and turns beyond this (cosine) from one frame to the next
/// are cuts to another place, not motion.
const JUMP: (f32, f32) = (3.0, core::f32::consts::FRAC_1_SQRT_2);

/// The uniform of the motion from the view `last` to `view` for a shutter open for `share` of the
/// time between them. `None` if there is none to blur: another picture size, or a jump.
pub fn motion_uniform(last: &ViewUniform, view: &ViewUniform, share: f32) -> Option<MotionUniform> {
    let v = |r: [f32; 4]| Vec3::new(r[0], r[1], r[2]);
    let moved = v(view[0]) - v(last[0]);
    let turned = |i: usize| v(view[i]).dot(v(last[i])) < JUMP.1;
    let zoomed = view[4][2] / last[4][2];
    let jump = moved.length() > JUMP.0 || turned(2) || turned(3) || !(0.7..1.4).contains(&zoomed);
    if jump || view[5] != last[5] {
        return None;
    }
    let row = |i: usize| {
        let to = v(last[i]);
        let of = |i: usize| to.dot(v(view[i]));
        [of(1), of(2), of(3), to.dot(moved)]
    };
    let [cx, cy, focal, _] = last[4];
    let share = share.clamp(0.0, 1.0);
    let longest = LONGEST_STREAK * view[5][1];
    // whole blocks, and at least the longest streak: half of it reaches no farther than the next tile
    let block = WAY_BLOCK as f32;
    let tile = (longest / block).ceil() * block;
    Some([
        row(1),
        row(2),
        row(3),
        view[4],
        [cx, cy, focal, share],
        [longest, tile, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ])
}

/// Fragment uniform of the look pass, `float4` rows: switches as bits (quantize to the palette,
/// dither, lighting, outlines); dither strength, outline depth, outline normal and outline mix
/// (clamped to 0..1); outline colour (sRGB, 0..255) and the palette size (bits).
pub type PixelUniform = [[f32; 4]; 3];

/// The look pass uniform: `quantize` with a palette of `colors` entries (0 = none), the CPU's
/// `dither` and `dither_strength`, `lighting` (pure black stays undithered) and `outlines`.
pub fn pixel_uniform(
    colors: usize,
    dither: Option<f32>,
    lighting: bool,
    outlines: Option<&Outlines>,
) -> PixelUniform {
    let bits = |b: bool| f32::from_bits(b as u32);
    let o = outlines.copied().unwrap_or_default();
    [
        [
            bits(colors > 0),
            bits(dither.is_some()),
            bits(lighting),
            bits(outlines.is_some()),
        ],
        [
            dither.unwrap_or(0.0),
            o.depth,
            o.normal,
            o.mix.clamp(0.0, 1.0),
        ],
        [
            f32::from(o.color.r),
            f32::from(o.color.g),
            f32::from(o.color.b),
            f32::from_bits(colors as u32),
        ],
    ]
}

/// Writes the words the look pass reads `palette`'s nearest colour from into `out` (cleared
/// first; little-endian u32): 256 packed colours (r in the low byte), the index of each 6-bit
/// cell (four per word), one bit per cell where a palette colour lies (32 per word).
pub fn palette_table(palette: &Palette, out: &mut Vec<u8>) {
    out.clear();
    for k in 0..256 {
        let c = palette.colors().get(k).copied().unwrap_or([0; 3]);
        out.extend_from_slice(&[c[0], c[1], c[2], 0]);
    }
    let (cells, exact) = palette.tables();
    out.extend_from_slice(cells);
    for w in exact {
        out.extend_from_slice(&w.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_on_as_set() {
        let off = look_uniform(
            &Fog::default(),
            &Look::default(),
            None,
            0.05,
            ([0.0; 3], 0.0),
        );
        assert_eq!(off[0][3], 0.0, "no fog");
        assert_eq!(off[3][3], 0.0, "no gradient");
        assert_eq!((off[6][0].to_bits(), off[6][1].to_bits()), (0, 0));
        let mut look = Look::default();
        look.set_grade(Srgba8::WHITE, 0.5, 0.0);
        look.set_sky_gradient(Srgba8::WHITE, 30.0);
        let fog = Fog {
            start: 1.0,
            end: 5.0,
            min: 2.0,
            color: Srgba8::WHITE,
        };
        let u = look_uniform(&fog, &look, Some([0.5; 3]), 0.05, ([0.0, -2.0, 0.0], 0.4));
        assert_eq!(u[0], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u[1], [1.0, 5.0, 1.0, 0.05], "fog_min clamped");
        assert_eq!(u[2], [0.5, 0.5, 0.5, 0.0]);
        assert!((u[3][0] - 1.0).abs() < 1e-6 && (u[3][3] - 0.5).abs() < 1e-6);
        assert_eq!(u[4][..3], [0.5; 3]);
        assert_eq!((u[6][0].to_bits(), u[6][1].to_bits()), (1, 1));
        assert_eq!(u[7], [0.0, -1.0, 0.0, 0.4], "legacy sun normalized");
        assert_eq!(off[7][3], 0.0, "no legacy sun");
    }

    #[test]
    fn occlusion_is_off_without_radius_or_strength_and_carries_the_graded_fog() {
        let view = [
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            [80.0, 50.0, 90.0, 0.05],
            [160.0, 100.0, 0.0, 0.0],
        ];
        let (fog, look) = (Fog::default(), Look::default());
        let ao = |radius, strength| {
            occlusion_uniform(
                &AmbientOcclusion {
                    radius,
                    strength,
                    ..Default::default()
                },
                &view,
                &fog,
                &look,
            )
        };
        for (radius, strength) in [(0.0, 1.0), (1.0, 0.0), (-1.0, 1.0), (f32::NAN, 1.0)] {
            assert_eq!(ao(radius, strength), None, "{radius} {strength}");
        }
        let u = ao(0.5, 3.0).unwrap();
        assert_eq!(u[0], view[4], "the view's projection");
        assert_eq!(u[1], [0.5, 1.0, 160.0, 100.0], "strength clamped");
        assert_eq!(u[2][3], 0.0, "no fog");
        let fog = Fog {
            start: 2.0,
            end: 6.0,
            min: 0.25,
            color: Srgba8::WHITE,
        };
        let mut look = Look::default();
        look.set_grade(Srgba8::WHITE, 0.5, 1.0);
        let u = occlusion_uniform(&AmbientOcclusion::default(), &view, &fog, &look).unwrap();
        assert!(
            u[2][..3].iter().all(|c| (c - 0.5).abs() < 1e-6) && u[2][3] == 1.0,
            "white fog, graded to half: {:?}",
            u[2]
        );
        assert_eq!(u[3], [2.0, 6.0, 0.25, 0.0]);
    }

    #[test]
    fn the_camera_moves_or_jumps() {
        use crate::view::view_uniform;
        use knorke_scene3d::{camera::Camera, view::View};
        let at = |x: f32, yaw: f32, fov_y: f32, width: usize| {
            let camera = Camera {
                position: Vec3::new(x, 1.0, 2.0),
                yaw,
                fov_y,
                ..Camera::default()
            };
            view_uniform(&View::new(&camera, width, 100, 0.0), width as u32, 100)
        };
        let last = at(0.0, 0.0, 60.0, 160);
        let moved = motion_uniform(&last, &at(0.5, 0.0, 60.0, 160), 2.0).unwrap();
        assert_eq!(moved[0], [1.0, 0.0, 0.0, 0.5], "half a unit to the right");
        assert_eq!(moved[4][3], 1.0, "never open for longer than the frame");
        assert!(motion_uniform(&last, &at(0.0, 0.5, 62.0, 160), 0.5).is_some());
        for (what, view) in [
            ("another place", at(4.0, 0.0, 60.0, 160)),
            ("another way", at(0.0, 1.0, 60.0, 160)),
            ("another lens", at(0.0, 0.0, 30.0, 160)),
            ("another size", at(0.0, 0.0, 60.0, 200)),
        ] {
            assert!(motion_uniform(&last, &view, 0.5).is_none(), "{what}");
        }
    }

    #[test]
    fn palette_table_holds_what_nearest_reads() {
        let p = Palette::new(&[10, 20, 30, 200, 100, 0]).unwrap();
        let mut t = Vec::new();
        palette_table(&p, &mut t);
        let word = |i: usize| u32::from_le_bytes(t[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!(t.len(), (256 + 65536 + 8192) * 4);
        assert_eq!(word(1), 200 | 100 << 8);
        for c in [[10, 20, 30], [200, 100, 0], [12, 22, 31], [255, 255, 255]] {
            let k = ((c[0] as usize >> 2) * 64 + (c[1] as usize >> 2)) * 64 + (c[2] as usize >> 2);
            let exact = word(256 + 65536 + k / 32) >> (k % 32) & 1 != 0;
            let cell = (word(256 + k / 4) >> ((k % 4) * 8) & 0xff) as u8;
            // the shader's lookup: the first equal entry where the cell has one, else the cell's
            let first = p.colors().iter().position(|e| *e == c).filter(|_| exact);
            assert_eq!(first.map_or(cell, |i| i as u8), p.nearest(c), "{c:?}");
        }
    }

    /// A palette entry written as the linear value of its code comes back to the code through
    /// the 16-bit float target and the sRGB encode of the readback.
    #[test]
    fn codes_survive_the_half_float_target() {
        for code in 0..=255u8 {
            let l = knorke_math::srgb_to_linear(f32::from(code) / 255.0);
            let half = half_round(l);
            let back = (knorke_math::linear_to_srgb(half).clamp(0.0, 1.0) * 255.0).round();
            assert_eq!(back as u8, code, "code {code}: {l} -> {half}");
        }
    }

    /// `v` rounded to the nearest IEEE half (10 mantissa bits; every nonzero code is in the
    /// normal range of a half).
    fn half_round(v: f32) -> f32 {
        f32::from_bits((v.to_bits() + 0x1000) & !0x1fff)
    }
}
