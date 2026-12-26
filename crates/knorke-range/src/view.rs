//! The picture of the shooting range on the GPU 3D renderer: the yard as virtual geometry, lit
//! by a sun with shadows, a glossy floor that mirrors the walls and the sky (a probe), the
//! boards, bullet marks as stains on the surface, the guards as jointed bodies that stand,
//! walk, aim, shoot and fall (`knorke-animation`), sparks and muzzle flashes as particles, and
//! a cross with one dot per board below and one per hit the player takes above.
//!
//! Reads the game and never changes it. No `Snapshot`: all of it is rebuilt from the [`World`],
//! except which motion a guard is in and how far; after a jump in time that settles within a
//! fraction of a second.

use std::io::Cursor;

use knorke_animation::{Ball, Block, Flood, Interest, Mood, Xform};
use knorke_gpu::kpak::ShaderPacks;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREUSAGE_COLOR_TARGET, SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::{CommandBuffer, Gpu, Texture as GpuTexture, TextureDesc, TextureRef};
use knorke_math::{Quat, Srgba8, Vec2, Vec3, Vec3Ext, det};
use knorke_render3d::geometry::{Geometry, cook};
use knorke_render3d::{
    AmbientOcclusion, Environment, Exposure, Focus, Frame3d, GeometryBudget, GeometryDetail,
    GeometryInstance, Inspect, Mist, Options3d, Places, Probe, Renderer3d, Surface,
};
use knorke_scene3d::blend::BLEND_ADD;
use knorke_scene3d::particles::{PARTICLE_ADDITIVE, PARTICLE_EMISSIVE, hash01};
use knorke_scene3d::{
    Camera, Cone, DrawItem, DrawList, Mesh, MeshDraw, Particle, PointLight, Scene3d, Stain, Sun,
    Texture, Vertex, View as Projection, Wet,
};
use knorke_types::{Diagnostic, Handle, Parallel, Seed};

use crate::arena::{self, HALF, PANEL, PILLAR_HEIGHT, SIDES, WALL_HEIGHT, tangent};
use crate::play::Play;
use crate::stroll::Crate;
use crate::{
    BOARD_HEIGHT, BOARD_WIDTH, BOARDS, FALL_TICKS, GUARD_STARTS, Guard, PLAYER_HEALTH, Player,
    TICKS_PER_SECOND, World,
};

mod beach;
mod dread;
mod guard;
mod picture;
mod play;
#[cfg(feature = "sound")]
pub mod sound;

pub use crate::beach::SEA;
pub use dread::Haunts;
use knorke_figure::body;
use knorke_figure::model::Model;
pub use knorke_figure::steer::Led;
use knorke_figure::trace::Traces;

/// The shader packs the view needs.
pub use knorke_render3d::SHADER_PACKS;

/// Threads worth having for [`View::draw_into`]. More gain little, and with one for each core
/// the picture waits for the slowest as soon as another program works too.
pub const THREADS: usize = 4;

const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const SKY: u32 = 0x8f_b8_d8;
const NIGHT_SKY: u32 = 0x07_0a_14;
/// Squares per panel edge; the renderer picks coarser levels by distance.
const DETAIL: usize = 64;
const BOARD_DEPTH: f32 = 0.06;
const MARK_RADIUS: f32 = 0.045;
/// Seconds a spark lives.
const SPARK_LIFE: f32 = 0.4;
const SPARKS: i64 = 10;
/// Distance of the cross and the dots from the eye: nearer than a body gets to anything.
const HUD: f32 = 0.2;
/// So many bubbles show a full breath.
const AIR: usize = 10;
/// How much nearer than [`HUD`] they hang.
const CLOSE: f32 = 0.26;
/// Where the probe's pictures of the yard are taken: its middle, at eye height.
const PROBE_AT: Vec3 = Vec3::new(0.0, 1.6, 0.0);
/// Texels a side of a probe picture.
const PROBE_SIZE: u32 = 256;
/// Where the light of walls and floor is taken for what stands there, a metre off the walls, and
/// how many places with every picture.
const PLACES: Places = Places {
    lo: Vec3::new(1.0 - HALF, 0.6, 1.0 - HALF),
    hi: Vec3::new(HALF - 1.0, 5.0, HALF - 1.0),
    count: [11, 2, 11],
};
const PLACES_AT_ONCE: u32 = 1;

/// A texture from a function of the pixel.
fn texture(w: usize, h: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Texture {
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| pixel(i % w, i / w)).collect();
    Texture::from_rgba(w, h, &rgba).expect("texture size")
}

/// Bricks for the walls (left half) and sandstone for the pillars (right half).
fn masonry() -> Texture {
    texture(256, 128, |x, y| {
        let grain = ((x * 213 + y * 97 + x * y * 7) % 13) as u8;
        let [r, g, b] = if x < 128 {
            if y % 16 == 0 || (x + 16 * (y / 16 % 2)) % 32 == 0 {
                [125, 92, 67]
            } else {
                [192 + grain, 130 + grain, 88 + grain]
            }
        } else if y % 32 < 2 {
            [118, 82, 45]
        } else {
            [227 + grain, 210 + grain, 173 + grain]
        };
        [r, g, b, 255]
    })
}

/// One polished slab with a joint around it.
fn slab() -> Texture {
    texture(64, 64, |x, y| {
        let grain = ((x * 31 + y * 57 + x * y * 3) % 9) as u8;
        if x == 0 || y == 0 {
            [58, 60, 64, 255]
        } else {
            [112 + grain, 120 + grain, 126 + grain, 255]
        }
    })
}

/// A board: red rings on white around a point in the upper half, a dark edge.
fn rings() -> Texture {
    texture(64, 128, |x, y| {
        let (dx, dy) = (x as f32 - 31.5, y as f32 - 84.0);
        let ring = ((dx * dx + dy * dy).sqrt() / 7.0) as u32;
        if !(2..62).contains(&x) || !(2..126).contains(&y) {
            [40, 36, 34, 255]
        } else if ring < 4 && ring.is_multiple_of(2) {
            [200, 36, 30, 255]
        } else {
            [232, 228, 216, 255]
        }
    })
}

/// A soft round glow for the muzzle flash.
fn glow() -> Texture {
    texture(32, 32, |x, y| {
        let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
        let core = (1.0 - (dx * dx + dy * dy).sqrt() / 16.0).clamp(0.0, 1.0);
        [255, 255, 255, (core * core * 255.0) as u8]
    })
}

/// Appends the face `origin + du * u + dv * v` (`u`, `v` in `0..=1`) as two triangles, lit
/// from the side `du × dv` points to; the texture spans `uv` = `[u0, v0, u1, v1]`.
fn quad(out: &mut Vec<Vertex>, origin: Vec3, du: Vec3, dv: Vec3, uv: [f32; 4]) {
    let at = |p: Vec3, u: f32, v: f32| Vertex {
        x: p.x,
        y: p.y,
        z: p.z,
        u,
        v,
    };
    let [u0, v0, u1, v1] = uv;
    let (a, b) = (at(origin, u0, v0), at(origin + du, u1, v0));
    let (c, d) = (at(origin + du + dv, u1, v1), at(origin + dv, u0, v1));
    out.extend([a, c, b, a, d, c]);
}

/// A surface of `n` × `n` squares over `point(u, v)`, textured from the atlas tile `tile` of 2.
fn surface(tile: usize, n: usize, point: impl Fn(f32, f32) -> Vec3) -> Mesh {
    let at = |i: usize, j: usize| {
        let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
        let p = point(u, v);
        Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            // One texel in from the tile's edge, so the neighbour tile does not bleed in.
            u: (tile as f32 + (1.0 + 126.0 * u) / 128.0) / 2.0,
            v,
        }
    };
    let mut verts = Vec::with_capacity(n * n * 6);
    for j in 0..n {
        for i in 0..n {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            verts.extend([a, c, b, a, d, c]);
        }
    }
    Mesh::new(&verts)
}

/// The yard's models (one wall panel per side, one pillar) and where they stand.
fn yard() -> (Vec<Mesh>, Vec<GeometryInstance>) {
    let mut models = Vec::new();
    let mut instances = Vec::new();
    for (model, n) in SIDES.into_iter().enumerate() {
        let t = tangent(n);
        models.push(surface(0, DETAIL, |u, v| {
            t * (PANEL * u) + UP * (PANEL * v) + n * arena::relief(u, v)
        }));
        let panels = (2.0 * HALF / PANEL) as usize;
        for level in 0..(WALL_HEIGHT / PANEL) as usize {
            for i in 0..panels {
                instances.push(GeometryInstance {
                    model,
                    offset: t * (PANEL * i as f32 - HALF) + UP * (PANEL * level as f32) - n * HALF,
                });
            }
        }
    }
    models.push(surface(1, DETAIL, |u, v| {
        let angle = u * std::f32::consts::TAU;
        let r = arena::pillar_radius(angle, v);
        Vec3::new(r * angle.sin(), PILLAR_HEIGHT * v, r * angle.cos())
    }));
    instances.extend(arena::pillars().map(|at| GeometryInstance {
        model: SIDES.len(),
        offset: Vec3::new(at.x, 0.0, at.y),
    }));
    (models, instances)
}

/// The floor: one slab per two metres.
fn floor() -> Mesh {
    const SLAB: f32 = 2.0;
    let n = (2.0 * HALF / SLAB) as usize;
    let mut verts = Vec::with_capacity(n * n * 6);
    for j in 0..n {
        for i in 0..n {
            let origin = Vec3::new(SLAB * i as f32 - HALF, 0.0, SLAB * j as f32 - HALF);
            let (east, south) = (Vec3::new(SLAB, 0.0, 0.0), Vec3::new(0.0, 0.0, SLAB));
            quad(&mut verts, origin, south, east, [0.0, 0.0, 1.0, 1.0]);
        }
    }
    Mesh::new(&verts)
}

/// How far each board has fallen at `now` (in ticks), 0 standing to 1 lying, in steps so the
/// mesh is rebuilt only while one moves.
fn fall(world: &World, now: f32) -> [u8; BOARDS.len()] {
    std::array::from_fn(|i| match world.down[i] {
        0 => 0,
        hit => {
            let age = ((now - (hit - 1) as f32) / FALL_TICKS as f32).clamp(0.0, 1.0);
            (age * age * 255.0) as u8
        }
    })
}

/// The boards as boxes, each turned about its foot by its fall.
fn boards(world: &World, fall: &[u8; BOARDS.len()], out: &mut Vec<Vertex>) {
    out.clear();
    for (i, b) in BOARDS.iter().enumerate() {
        let n = Vec3::new(b.facing.x, 0.0, b.facing.y);
        let x = tangent(n);
        let angle = f32::from(fall[i]) / 255.0 * std::f32::consts::FRAC_PI_2;
        let (s, c) = angle.sin_cos();
        // The side it falls to; a standing board has none yet.
        let to = n * f32::from(world.fell[i]);
        // Up the board and through it, turned together; `x × y = z` keeps the faces outward.
        let y = UP * c + to * s;
        let z = (n * c - UP * (s * f32::from(world.fell[i]))).normalized();
        let (w, d) = (0.5 * BOARD_WIDTH, 0.5 * BOARD_DEPTH);
        // Lifted as it tips, so it comes to lie on the floor instead of half in it.
        let foot = Vec3::new(b.base.x, d * s, b.base.y);
        let p = |sx: f32, h: f32, sz: f32| foot + x * (sx * w) + y * h + z * (sz * d);
        let (wide, tall, deep) = (x * (2.0 * w), y * BOARD_HEIGHT, z * (2.0 * d));
        let face = [0.0, 0.0, 1.0, 1.0];
        let edge = [0.01; 4];
        quad(out, p(-1.0, 0.0, 1.0), wide, tall, face);
        quad(out, p(1.0, 0.0, -1.0), wide * -1.0, tall, face);
        quad(out, p(1.0, 0.0, 1.0), deep * -1.0, tall, edge);
        quad(out, p(-1.0, 0.0, -1.0), deep, tall, edge);
        quad(out, p(-1.0, BOARD_HEIGHT, -1.0), deep, wide, edge);
        quad(out, p(-1.0, 0.0, -1.0), wide, deep, edge);
    }
}

/// Two directions across a surface with the normal `n`, with `a × b = n`.
fn across(n: Vec3) -> (Vec3, Vec3) {
    let other = if n.y.abs() < 0.9 {
        UP
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let a = other.cross(n).normalized();
    (a, n.cross(a))
}

/// The bullet marks: a dark hole with a scorched rim, over whatever edges the relief has there.
fn marks(world: &World, out: &mut Vec<Stain>) {
    out.clear();
    for i in world.impacts.iter().filter(|i| i.mark) {
        let hole = Stain {
            at: i.pos,
            radius: 0.55 * MARK_RADIUS,
            color: Srgba8::rgb(30, 28, 26),
            soft: 0.25,
            ..Stain::default()
        };
        let rim = Stain {
            radius: 1.3 * MARK_RADIUS,
            color: Srgba8::rgb(125, 112, 100),
            soft: 0.5,
            ragged: 0.4,
            ..hole
        };
        out.extend([rim, hole]);
    }
}

/// Most pixels of a picture drawn at twice its size; beyond, that costs more than a frame has.
const SMOOTH_PIXELS: u32 = 2560 * 1440;
/// Clothes of guards further away than this do not swing.
const CLOTH_REACH: f32 = 12.0;
/// Clothes, hair and a fall heed what stands this near to the figure.
const NEAR: f32 = 2.5;
/// Beyond this a guard's face stays stiff; head and eyes still turn.
const FACE_REACH: f32 = 8.0;
/// Up to the first distance all single hairs show, from the second on none.
const HAIR_REACH: [f32; 2] = [2.5, 5.0];

/// Planks with a frame around them.
fn planks() -> Texture {
    texture(128, 128, |x, y| {
        let edge = [x, y, 127 - x, 127 - y].into_iter().min().unwrap_or(0);
        let gap = edge == 14 || (edge > 14 && x % 20 == 0);
        let light = if gap {
            60
        } else {
            190 + 10 * ((x * 7 + y / 9) % 5) as u32
        };
        let [r, g, b] = [150, 108, 66].map(|c| (c * light / 230) as u8);
        [r, g, b, 255]
    })
    .smoothed()
}

/// The space `c` takes.
pub fn crate_block(c: &Crate) -> Block {
    let (at, half) = (c.at, c.half);
    Block::new(
        Vec3::new(at.x - half.x, 0.0, at.y - half.y),
        Vec3::new(at.x + half.x, c.height, at.y + half.y),
    )
}

/// Walls and pillars of the yard as what a figure falls against: a pillar's foot and its shaft.
fn yard_blocks() -> impl Iterator<Item = Block> {
    let block = |low: Vec3, high: Vec3, round: bool| Block {
        round,
        ..Block::new(low, high)
    };
    let wall = move |n: Vec3| {
        let along = tangent(n) * HALF;
        let along = Vec3::new(along.x.abs(), 0.0, along.z.abs());
        let face = n * (arena::RELIEF_MAX - HALF);
        let (a, b) = (face - along, face - n * 2.0 + along);
        let low = Vec3::new(det::min(a.x, b.x), 0.0, det::min(a.z, b.z));
        let high = Vec3::new(det::max(a.x, b.x), WALL_HEIGHT, det::max(a.z, b.z));
        block(low, high, false)
    };
    let pillar = move |at: Vec2| {
        [(arena::PILLAR_REACH, 0.4), (0.46, PILLAR_HEIGHT)].map(|(r, high)| {
            let (low, high) = (Vec3::new(-r, 0.0, -r), Vec3::new(r, high, r));
            let at = Vec3::new(at.x, 0.0, at.y);
            block(at + low, at + high, true)
        })
    };
    (SIDES.into_iter().map(wall)).chain(arena::pillars().flat_map(pillar))
}

/// The sides and the top of `block`.
fn block_faces(block: &Block, out: &mut Vec<Vertex>) {
    let (low, size) = (block.low, block.high - block.low);
    let (x, y, z) = (
        Vec3::new(size.x, 0.0, 0.0),
        Vec3::new(0.0, size.y, 0.0),
        Vec3::new(0.0, 0.0, size.z),
    );
    let all = [0.0, 0.0, 1.0, 1.0];
    quad(out, low, y, x, all);
    quad(out, low + z, x, y, all);
    quad(out, low, z, y, all);
    quad(out, low + x, y, z, all);
    quad(out, low + y, z, x, all);
}

/// What the picture remembers of one guard between two frames.
struct Puppet {
    /// Where it stood in the last picture and the `now` it last moved at.
    pos: Vec2,
    moved: f32,
    /// How fast it went then, in units a second.
    speed: f32,
    /// The way it looks, as a turn about the up axis; 0 looks along +z.
    yaw: f32,
    /// Where the mouth of its gun was in the last picture.
    muzzle: Vec3,
    /// See [`View::head`].
    head: Option<Vec3>,
    /// What [`View::feel`] asked for.
    mood: Option<Mood>,
}

/// A body with its clothes, on the guards ([`View::change`]).
struct Dressed {
    figure: body::Figure,
    /// The light its clothes throw.
    glow: Option<Srgba8>,
    actors: [body::Actor; GUARD_STARTS.len()],
}

impl Dressed {
    fn new(model: Model, scene: &mut Scene3d) -> Result<Self, Diagnostic> {
        let glow = model.glow;
        let figure = body::Figure::new(model, scene)?;
        let actors = GUARD_STARTS.map(|pos| {
            let seed = u64::from(pos.x.to_bits()) << 32 | u64::from(pos.y.to_bits());
            figure.actor(Seed(seed), scene)
        });
        Ok(Self {
            figure,
            glow,
            actors,
        })
    }
}

impl Puppet {
    fn place(&self) -> Xform {
        Xform::new(
            Vec3::new(self.pos.x, 0.0, self.pos.y),
            Quat::from_axis_angle(UP, self.yaw),
        )
    }
}

/// What guard `own` may look at: the player, fresh bullet holes and the other guards. Awake it
/// has eyes for the player only.
fn interests(world: &World, own: usize, now: f32, out: &mut Vec<Interest>) {
    let g = &world.guards[own];
    let face = |pos: Vec2, height| Vec3::new(pos.x, height, pos.y);
    let player = Interest {
        id: 0,
        at: world.player.eye(),
        pull: if g.awake { 10.0 } else { 1.0 },
    };
    out.push(player);
    for (i, other) in world.guards.iter().enumerate().filter(|o| o.0 != own) {
        out.push(Interest {
            id: 1 + i as u32,
            at: face(other.pos, if other.health > 0 { 1.6 } else { 0.2 }),
            pull: if other.awake || other.health <= 0 {
                0.8
            } else {
                0.4
            },
        });
    }
    // A shot draws every eye for a moment.
    for impact in &world.impacts {
        let age = (now - impact.tick as f32) / TICKS_PER_SECOND as f32;
        if (0.0..3.0).contains(&age) {
            out.push(Interest {
                id: 1000 + impact.tick,
                at: impact.pos,
                pull: 3.0 - age,
            });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorldMode {
    Range,
    Hub,
    Play,
    Beach,
}

struct PortalView {
    frame: Handle<Mesh>,
    field: Handle<Mesh>,
    field_tex: i32,
    sign: Handle<Mesh>,
    sign_tex: i32,
    at: Vec3,
    yaw: f32,
    color: Srgba8,
}

/// The picture of a game.
pub struct View<'d> {
    renderer: Renderer3d<'d>,
    scene: Scene3d,
    list: DrawList,
    yard: Handle<Mesh>,
    floor: Handle<Mesh>,
    boards: Handle<Mesh>,
    crates: Handle<Mesh>,
    /// What stands in the yard: the crates, then walls and pillars.
    blocks: Vec<Block>,
    /// Of those what is near the figure of the moment.
    near: Vec<Block>,
    /// What flies and rolls about in the playground near the figure.
    balls: Vec<Ball>,
    /// Water and slime that hit the player's figure: where, which way, how much, whether it is
    /// slime; and in which tick.
    water: (Vec<(Vec3, Vec3, f32, bool)>, u32),
    /// The ball of [`View::poke`] and its texture.
    pearl: (Handle<Mesh>, i32),
    crates_drawn: bool,
    mode: WorldMode,
    /// Bodies, water and machines of a playground.
    stations: Option<play::Stations>,
    /// In place of the yard.
    beach: Option<beach::Beach>,
    portals: Vec<PortalView>,
    /// What the figure leaves there.
    traces: Traces,
    /// Texture ids: masonry, slab, rings, glow, planks.
    textures: [i32; 5],
    worn: Dressed,
    guards: [Puppet; GUARD_STARTS.len()],
    /// The `now` of the last picture.
    drawn: f32,
    flash: u32,
    /// What the clothes of the first figure throw around it.
    halo: u32,
    torch: u32,
    lamps: dread::Lamps,
    /// What the board and mark meshes were built from.
    built: Option<([u8; BOARDS.len()], u32)>,
    scratch: Vec<Vertex>,
    interests: Vec<Interest>,
    /// The probe's pictures of the yard are taken, and whether at night.
    probed: Option<bool>,
    /// The light of all [`PLACES`] too.
    placed: bool,
    /// Shade where walls, pillars, boards and guards meet the floor and each other; `None` =
    /// without.
    pub ambient_occlusion: Option<AmbientOcclusion>,
    /// Haze that shows the beams of the sun and the flashlight.
    pub mist: Option<Mist>,
    /// The eye gets used to the dark and to the light.
    pub exposure: Option<Exposure>,
    /// The smooth floor mirrors who walks over it.
    pub reflections: bool,
    /// Light from the walls near by and not from the middle of the yard.
    pub places: bool,
    /// What lies behind a face near by is blurred.
    pub focus: bool,
    /// Shows depth, normals, light or texture levels in place of the picture.
    pub inspect: Option<Inspect>,
    /// Moonlight in place of the sun.
    pub night: bool,
    /// From 0 to 1: how frightening the yard is. Failing lamps in drifting mist take the place of
    /// sun or moon, and the figures are afraid. For a passage of a game: bring it in and take it back
    /// over some seconds.
    pub dread: f32,
    /// Speed of the air that moves hair and clothes.
    pub wind: Vec3,
    /// Loose pieces of clothing the guards go without: bit 0 is the first one of the model.
    pub laid_off: u32,
    /// How many of their single hairs guards near the eye show, 0 to 1; they cost time.
    pub hairs: f32,
    /// Those hairs cast shadows of their own, on each other too, instead of only the cards they
    /// lie on; costs more time.
    pub hair_shadows: bool,
    /// What the guards wear under their clothes.
    pub bra: body::Bra,
    /// A ball that presses the clothes of guard 0 to its skin where the way from the first place
    /// in the direction of the second, one unit long, meets it.
    pub poke: Option<[Vec3; 2]>,
    /// The host moves guard 0 and the camera; the other guards and the marks for the player
    /// are left out.
    pub led: Option<Led>,
    /// A flashlight in the player's hand: a cone of light that casts shadows.
    pub flashlight: bool,
    /// Keeps the yard's detail as picked for the picture in which this became true.
    pub hold_detail: bool,
    held: Option<Projection>,
    gpu: Gpu<'d>,
    /// Smooth edges: draws each picture twice as wide and high and shrinks it, which costs
    /// about four times the time per pixel. Pictures larger than 2560 x 1440 go without.
    pub smooth_edges: bool,
    /// Half-size of the box before the eye with fine sun shadows, in metres; 0 = only coarse
    /// ones.
    pub near_shadows: f32,
    /// The large picture.
    large: Option<GpuTexture<'d>>,
}

impl<'d> View<'d> {
    /// Builds the yard with the built-in guards.
    pub fn new(gpu: Gpu<'d>, packs: ShaderPacks) -> Result<Self, Diagnostic> {
        Self::with_figure(gpu, packs, guard::model())
    }

    /// Builds the yard: cooks its models into virtual geometry and uploads the first level.
    /// The guards get the body and the motions of `figure`; fails with [`FIGURE`](knorke_figure::FIGURE) if its
    /// parts do not fit its joints.
    pub fn with_figure(
        gpu: Gpu<'d>,
        packs: ShaderPacks,
        figure: Model,
    ) -> Result<Self, Diagnostic> {
        let mut renderer = Renderer3d::new(gpu, packs)?;
        let mut scene = Scene3d::new();
        let textures =
            [masonry(), slab(), rings(), glow(), planks()].map(|t| scene.textures.add(t));
        let worn = Dressed::new(figure, &mut scene)?;
        let gloss = |roughness| {
            Some(Surface {
                roughness,
                metallic: 0.0,
                ..Surface::default()
            })
        };
        // polished stone: a little of a metal, or its reflections show at a flat angle only
        let polished = gloss(0.1).map(|s| Surface {
            metallic: 0.25,
            ..s
        });
        scene.textures.set_surface(textures[1], polished);
        scene.textures.set_surface(textures[2], gloss(0.45));

        let (models, instances) = yard();
        let mut assets = Vec::with_capacity(models.len());
        for m in &models {
            assets.push(Geometry::open(Cursor::new(cook(m)?))?);
        }
        let budget = GeometryBudget {
            bytes: 8 * 1024 * 1024,
            loads: 16,
            pixels: 1.0,
        };
        let yard = renderer.insert_geometry_scene(&mut scene, assets, &instances, budget)?;
        renderer.set_geometry_fade(yard, true)?;
        renderer.set_geometry_detail(
            yard,
            GeometryDetail {
                shadow_texels: Some(0.75),
                stable: true,
            },
        )?;
        let floor = scene.meshes.insert(floor());
        let boards = scene.meshes.insert(Mesh::default());
        let crates = scene.meshes.insert(Mesh::default());
        let pearl = scene
            .textures
            .add(texture(4, 4, |_, _| [236, 230, 214, 255]));
        scene.textures.set_surface(pearl, gloss(0.35));
        let pearl = (scene.meshes.insert(Mesh::default()), pearl);
        let guards = GUARD_STARTS.map(|pos| Puppet {
            pos,
            moved: f32::MIN,
            speed: 0.0,
            yaw: 0.0,
            muzzle: Vec3::default(),
            head: None,
            mood: None,
        });

        let flash = scene.lights.create(Self::flash_light(Vec3::default(), 0.0));
        let halo = scene.lights.create(Self::flash_light(Vec3::default(), 0.0));
        let torch = scene.lights.create(Self::flash_light(Vec3::default(), 0.0));
        let lamps = dread::Lamps::new(&mut scene);
        Ok(Self {
            renderer,
            scene,
            list: DrawList::new(),
            yard,
            floor,
            boards,
            crates,
            blocks: yard_blocks().collect(),
            near: Vec::new(),
            balls: Vec::new(),
            water: (Vec::new(), 0),
            pearl,
            crates_drawn: false,
            mode: WorldMode::Range,
            stations: None,
            beach: None,
            portals: Vec::new(),
            traces: Traces::default(),
            textures,
            worn,
            guards,
            drawn: 0.0,
            flash,
            halo,
            torch,
            lamps,
            built: None,
            scratch: Vec::new(),
            interests: Vec::new(),
            probed: None,
            placed: false,
            places: true,
            ambient_occlusion: Some(AmbientOcclusion::default()),
            mist: Some(Self::MIST),
            exposure: Some(Self::EXPOSURE),
            reflections: true,
            focus: true,
            inspect: None,
            night: false,
            dread: 0.0,
            wind: Vec3::default(),
            laid_off: 0,
            hairs: 1.0,
            hair_shadows: true,
            bra: body::Bra::default(),
            poke: None,
            led: None,
            flashlight: false,
            hold_detail: false,
            held: None,
            gpu,
            smooth_edges: true,
            near_shadows: 5.0,
            large: None,
        })
    }

    /// Puts another body with its clothes in place of the guards' one, which leaves the scene:
    /// some tenths of a second.
    pub fn change(&mut self, figure: Model) -> Result<(), Diagnostic> {
        let next = Dressed::new(figure, &mut self.scene)?;
        let old = core::mem::replace(&mut self.worn, next);
        old.figure.remove(old.actors, &mut self.scene);
        Ok(())
    }

    /// The renderer, for its counters and maps.
    pub fn renderer(&self) -> &Renderer3d<'d> {
        &self.renderer
    }

    /// Puts crates into the yard, in place of those before; clothes and hair lie on them.
    pub fn set_crates(&mut self, crates: &[Crate]) {
        self.blocks.clear();
        self.blocks.extend(crates.iter().map(crate_block));
        self.scratch.clear();
        for block in &self.blocks {
            block_faces(block, &mut self.scratch);
        }
        self.blocks.extend(yard_blocks());
        self.crates_drawn = !crates.is_empty();
        let mesh = self.scene.meshes.get_mut(self.crates).expect("crates");
        mesh.set_vertices(&self.scratch);
    }

    /// Makes the yard a playground; a sign is where it stands, which way it looks and what is
    /// on it.
    pub fn set_stations(&mut self, signs: Vec<(Vec3, f32, Texture)>) {
        self.mode = WorldMode::Play;
        self.stations = Some(play::Stations::new(&mut self.scene, signs));
        self.crates_drawn = false;
        self.scene.stains.clear();
    }

    /// Switches back to the playground reusing already-built stations (see [`View::set_stations`]).
    pub fn set_play(&mut self) {
        self.mode = WorldMode::Play;
        self.crates_drawn = false;
        self.scene.stains.clear();
        self.worn.actors[0].wet = Wet::default();
    }

    /// Switches to the open hub yard (no shooting boards, no playground props, no beach).
    pub fn set_hub(&mut self) {
        self.mode = WorldMode::Hub;
        self.crates_drawn = false;
        self.blocks.clear();
        self.blocks.extend(yard_blocks());
        self.scene.stains.clear();
        self.dread = 0.0;
        self.poke = None;
        self.water.0.clear();
        self.balls.clear();
        self.worn.actors[0].wet = Wet::default();
    }

    /// Switches to the first-person shooting range.
    pub fn set_range(&mut self) {
        self.mode = WorldMode::Range;
        self.crates_drawn = false;
        self.blocks.clear();
        self.blocks.extend(yard_blocks());
        self.led = None;
        self.built = None;
        self.dread = 0.0;
        self.poke = None;
        self.water.0.clear();
        self.balls.clear();
        self.worn.actors[0].wet = Wet::default();
    }

    /// Puts the figure on the beach (`crate::beach`) in place of the yard.
    pub fn set_beach(&mut self) {
        self.mode = WorldMode::Beach;
        if self.beach.is_none() {
            self.beach = Some(beach::Beach::new(&mut self.scene));
        }
        self.crates_drawn = false;
        self.blocks.clear();
        self.scene.stains.clear();
        self.dread = 0.0;
        self.poke = None;
        self.water.0.clear();
        self.balls.clear();
    }

    /// Replaces the walkthrough portals shown in the active world.
    pub fn set_portals(&mut self, portals: Vec<(Vec3, f32, Srgba8, Texture)>) {
        for old in self.portals.drain(..) {
            self.scene.meshes.remove(old.frame);
            self.scene.meshes.remove(old.field);
            self.scene.meshes.remove(old.sign);
        }
        for (at, yaw, color, sign_texture) in portals {
            let turn = Quat::from_axis_angle(UP, yaw);
            let mut frame_verts = play::Round::new();
            for side in [-1.18_f32, 1.18] {
                let post = at + turn.rotate(Vec3::new(side, 1.4, 0.0));
                play::cuboid(
                    &mut frame_verts,
                    post,
                    turn,
                    Vec3::new(0.14, 1.4, 0.18),
                    |w, h| [0.0, 0.0, w * 0.5, h * 0.5],
                );
            }
            let lintel = at + UP * 2.82;
            play::cuboid(
                &mut frame_verts,
                lintel,
                turn,
                Vec3::new(1.38, 0.14, 0.2),
                |w, h| [0.0, 0.0, w * 0.5, h * 0.5],
            );
            let mut frame = Mesh::default();
            frame.set_round(frame_verts);
            let frame = self.scene.meshes.insert(frame);

            let mut field_verts = play::Round::new();
            play::cuboid(
                &mut field_verts,
                at + UP * 1.35,
                turn,
                Vec3::new(1.02, 1.32, 0.02),
                |_, _| [0.0, 0.0, 1.0, 1.0],
            );
            let mut field = Mesh::default();
            field.set_round(field_verts);
            let field = self.scene.meshes.insert(field);
            let field_tex = self.scene.textures.add(texture(16, 16, move |x, y| {
                let u = (x as f32 + 0.5) / 16.0 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / 16.0 * 2.0 - 1.0;
                let glow = (1.15 - (u * u + v * v).sqrt() * 0.55).clamp(0.25, 1.0);
                [
                    (f32::from(color.r) * glow) as u8,
                    (f32::from(color.g) * glow) as u8,
                    (f32::from(color.b) * glow) as u8,
                    255,
                ]
            }));

            let mut sign_verts = play::Round::new();
            play::cuboid(
                &mut sign_verts,
                at + UP * 3.38,
                turn,
                Vec3::new(1.15, 0.42, 0.03),
                |_, _| [0.0, 1.0, 1.0, 0.0],
            );
            for (v, _) in &mut sign_verts[6..] {
                (v.u, v.v) = (0.01, 0.01);
            }
            let mut sign = Mesh::default();
            sign.set_round(sign_verts);
            let sign = self.scene.meshes.insert(sign);
            let sign_tex = self.scene.textures.add(sign_texture);
            self.scene.textures.set_surface(
                sign_tex,
                Some(Surface {
                    roughness: 0.8,
                    metallic: 0.0,
                    ..Surface::default()
                }),
            );
            self.portals.push(PortalView {
                frame,
                field,
                field_tex,
                sign,
                sign_tex,
                at,
                yaw,
                color,
            });
        }
    }

    /// Shows the playground (see [`View::set_stations`]) as it is in `play`, `alpha` of the
    /// way from the last tick to this one.
    pub fn show_play(&mut self, play: &Play, alpha: f32) {
        if let Some(stations) = &mut self.stations {
            stations.show(&mut self.scene, play, alpha);
            self.blocks.clear();
            let solids = play.solids(play.figure.pos, NEAR);
            self.blocks.extend(solids.map(|(low, high, turn)| Block {
                turn,
                ..Block::new(low, high)
            }));
            self.blocks.extend(yard_blocks());
            if self.water.1 != play.ticks() {
                self.water.1 = play.ticks();
                for slime in [false, true] {
                    let hits = play.splashes(slime);
                    let hits = hits.filter(|s| s.4 && s.2.length() > 0.0);
                    let hits = hits.map(|(at, _, push, much, _)| {
                        let way = push.normalized();
                        (at, way, much, slime)
                    });
                    self.water.0.extend(hits);
                }
            }
            self.balls.clear();
            let late = (1.0 - alpha) / TICKS_PER_SECOND as f32;
            let balls = play.balls(play.figure.pos, NEAR);
            self.balls.extend(balls.map(|(at, speed, radius)| {
                let at = at - speed * late;
                Ball {
                    at: [at - speed * (1.0 / TICKS_PER_SECOND as f32), at],
                    radius,
                }
            }));
        }
    }

    /// `water` cubic metres, or so much `slime`, hit guard `i` at `at` in its rest pose.
    pub fn soak(&mut self, i: usize, at: Vec3, water: f32, slime: bool) {
        self.worn.actors[i].soaked.hit(at, water, slime);
    }

    /// Guard `i` moves its lips to a German `text`; returns the seconds it takes.
    pub fn say(&mut self, i: usize, text: &str) -> f32 {
        self.worn.actors[i].face.say(text)
    }

    /// Where guard `i` had its head in the last picture; needs [`Model::limbs`].
    pub fn head(&self, i: usize) -> Option<Vec3> {
        self.guards[i].head
    }

    /// The body of the guard drawn last, as [`knorke_animation::skin`] takes it.
    pub fn palette(&self) -> &[Xform] {
        self.worn.figure.palette()
    }

    /// The triangles of each loose piece of clothing of guard `i` in the last picture, three
    /// corners each.
    pub fn worn(&self, i: usize) -> impl Iterator<Item = impl Iterator<Item = Vec3>> {
        self.worn.figure.worn(&self.worn.actors[i])
    }

    /// Guard `i` shows `mood`; `None` leaves it to what happens in the game.
    pub fn feel(&mut self, i: usize, mood: Option<Mood>) {
        self.guards[i].mood = mood;
    }

    fn flash_light(pos: Vec3, strength: f32) -> PointLight {
        PointLight {
            pos,
            color: Srgba8::from_rgb_u32(0xff_d0_90),
            strength,
            radius: 9.0,
            flicker: 0.0,
            seed: 0,
            shadows: false,
            cone: None,
        }
    }

    /// The sun, or the moon, and the plain ambient light particles take.
    fn sky_light(night: bool) -> (Sun, (Srgba8, f32)) {
        let (color, strength, ambient) = if night {
            (0x9a_b4_ff, 0.14, 0.04)
        } else {
            (0xff_ec_c9, 1.15, 0.35)
        };
        let sun = Sun {
            // From behind the start, to the right: the boards' fronts are lit and their
            // shadows fall where the player sees them.
            dir: Vec3::new(-0.6, -0.7, -0.35),
            color: Srgba8::from_rgb_u32(color),
            strength,
            shadows: true,
        };
        (sun, (Srgba8::WHITE, ambient))
    }

    /// The usual [`View::exposure`]: the night a little brighter until the flashlight comes on, the
    /// day as it is.
    pub const EXPOSURE: Exposure = Exposure {
        aim: 0.022,
        factor: (1.0, 2.0),
        seconds: 0.8,
    };

    /// The usual [`View::mist`].
    pub const MIST: Mist = Mist {
        density: 0.03,
        floor: 0.0,
        height: 6.0,
        reach: 80.0,
        ahead: 0.6,
        around: 0.4,
        lamps: 14.0,
        patches: 0.0,
        patch: 4.0,
        drift: Vec3::new(0.0, 0.0, 0.0),
    };

    /// The flashlight, held low on the right, so its shadows show beside what casts them. Its cone meets the middle
    /// of the picture `1 / turned` metres away.
    fn torch_light(view: &Projection, on: bool, turned: f32) -> PointLight {
        Self::torch_at(
            view.eye + view.right * 0.22 - view.up * 0.2,
            view.forward + (view.up * 0.2 - view.right * 0.22) * turned,
            on,
        )
    }

    fn torch_at(pos: Vec3, dir: Vec3, on: bool) -> PointLight {
        PointLight {
            pos,
            color: Srgba8::from_rgb_u32(0xff_f2_d8),
            strength: if on { 1.3 } else { 0.0 },
            radius: 45.0,
            flicker: 0.0,
            seed: 0,
            shadows: true,
            cone: Some(Cone {
                dir,
                inner: 9.0,
                outer: 24.0,
            }),
        }
    }

    /// Records the picture of `world` into `cmd`, drawing into `target`: seen by `eye` (the
    /// game's player, or one blended between two ticks) at `now`, the game's time in ticks
    /// (the last tick run plus the part of the next one the host is into). Clothes hang the same on
    /// any number of threads in `pool`.
    pub fn draw_into(
        &mut self,
        pool: &impl Parallel,
        cmd: &mut CommandBuffer<'d>,
        target: TextureRef<'_>,
        world: &World,
        eye: &Player,
        now: f32,
    ) -> Result<(), Diagnostic> {
        let small = target.width() * target.height() <= SMOOTH_PIXELS;
        if !self.smooth_edges || !small || self.inspect.is_some() {
            return self.draw(pool, cmd, target, false, world, eye, now);
        }
        let usage = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0;
        let desc = TextureDesc::new(
            2 * target.width(),
            2 * target.height(),
            target.format(),
            SDL_GPUTextureUsageFlags(usage),
        );
        let large = match self.large.take().filter(|t| t.desc() == desc) {
            Some(large) => large,
            None => GpuTexture::new(self.gpu, desc)?,
        };
        let drawn = self
            .draw(pool, cmd, large.texture_ref(), true, world, eye, now)
            .and_then(|()| cmd.blit(large.texture_ref(), target));
        self.large = Some(large);
        drawn
    }
}
