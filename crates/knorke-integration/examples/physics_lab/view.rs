//! Converts solver geometry (Z up) to the software renderer (Y up). All guides are display only.

use core::ops::Range;

use knorke_math::{At, IVec3, Quat, Srgba8, Vec3, Vec3Ext, det};
use knorke_physics::{Axis3, BodyHandle, BodyKind, D3, Shape3};
use knorke_render::{Camera, Renderer, Texture, Vertex};

use crate::cup_wall;
use crate::elastic::{
    BALL_RADIUS, BALL_SHAFT_LENGTH, BALL_SHAFT_RADIUS, CANAL_DEEP_END, CANAL_ENTRANCE, Elastic,
    ROUNDED_LENGTH, ROUNDED_TIP, TAPER_LENGTH, TAPER_RADIUS, TAPER_SHAFT, Tool, canal_center,
    rounded_section_depth, rounded_section_width, soft_outer_radius,
};
use crate::liquid_ramps::{self, CELL, CUBE, OUTLET, SIZE};
use crate::scene::{BLAST, CCD_START, Demo, Lab, QUERY_RADIUS, QUERY_START, UP};
use crate::spray_lab;

pub(super) const W: usize = 360;
pub(super) const H: usize = 240;

const FLOOR: usize = 0;
const STEEL: usize = 1;
const GOLD: usize = 2;
const BLUE: usize = 3;
const ORANGE: usize = 4;
const TURQUOISE: usize = 5;
const VIOLET: usize = 6;
const RED: usize = 7;
const RUBBER: usize = 8;
const RUBBER_RIM: usize = 9;
const SOFT_OUTER: usize = 10;
const SOFT_LIP: usize = 11;
const SOFT_INNER: usize = 12;
const ROUNDED_TOOL: usize = 13;
const GLANS: usize = 14;
const OUTER_FOLD: usize = 15;
const CUT_FACE: usize = 16;
const VESTIBULE: usize = 17;
const CLITORAL_GLANS: usize = 18;
const PELVIC_TISSUE: usize = 19;
const UTERUS: usize = 20;
const BLADDER: usize = 21;
const RECTUM: usize = 22;
const PELVIC_BONE: usize = 23;

const CRUDE: usize = 24;
const PITCH: usize = 25;
const SPRAY_HIGHLIGHT: usize = 26;

const COLORS: [[u8; 4]; 27] = [
    [62, 79, 94, 255],
    [112, 137, 155, 255],
    [255, 205, 87, 255],
    [108, 167, 244, 255],
    [246, 139, 82, 255],
    [72, 218, 198, 255],
    [182, 134, 241, 255],
    [245, 89, 103, 255],
    [207, 89, 47, 255],
    [244, 133, 71, 255],
    [170, 95, 107, 255],
    [218, 132, 145, 255],
    [111, 49, 68, 255],
    [192, 133, 126, 255],
    [177, 108, 121, 255],
    [206, 132, 139, 255],
    [202, 119, 131, 255],
    [185, 98, 116, 255],
    [238, 158, 163, 255],
    [109, 71, 77, 255],
    [184, 97, 122, 255],
    [190, 152, 100, 255],
    [141, 91, 112, 255],
    [185, 162, 143, 255],
    [112, 67, 45, 255],
    [53, 38, 48, 255],
    [153, 222, 255, 255],
];

pub(super) struct View {
    render: Renderer,
    textures: [i32; COLORS.len()],
    vertices: Vec<Vertex>,
    overlap: Vec<BodyHandle<D3>>,
    sagittal: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Perspective {
    Oblique,
    Section,
    External,
    ExternalContact,
}

impl View {
    pub(super) fn draw_spray_scene(&mut self, scene: &spray_lab::Scene) -> &[u8] {
        self.sagittal = false;
        let position = Vec3::new(-3.7, 4.5, 0.0);
        let aim = Vec3::new(2.2, 0.50, 0.0) - position;
        self.render.begin(&Camera {
            position,
            yaw: det::atan2(aim.x, -aim.z),
            pitch: det::atan2(aim.y, (aim.x * aim.x + aim.z * aim.z).sqrt()),
            fov_y: 35.0,
            ..Camera::default()
        });
        let [w, h, _] = spray_lab::SIZE;
        let half_x = w as f32 * spray_lab::CELL * 0.5;
        let half_y = h as f32 * spray_lab::CELL * 0.5;
        for (index, lane) in scene.lanes.iter().enumerate() {
            let shift = Vec3::new(0.0, (1.0 - index as f32) * 1.23, 0.0);
            let viscous = scene.mode.viscous(index);
            let color = if viscous { GOLD } else { BLUE };
            self.ramp_box(
                shift + Vec3::new(half_x, 0.0, -0.06),
                Vec3::new(half_x, half_y, 0.06),
                Quat::IDENTITY,
                FLOOR,
            );
            for side in [-1.0, 1.0] {
                self.ramp_box(
                    shift + Vec3::new(half_x, side * half_y, 0.01),
                    Vec3::new(half_x, 0.025, 0.045),
                    Quat::IDENTITY,
                    STEEL,
                );
            }
            if scene.mode == spray_lab::Mode::Pressure {
                let wall = (w as f32 - 1.5) * spray_lab::CELL;
                self.ramp_box(
                    shift + Vec3::new(wall, 0.0, 0.63),
                    Vec3::new(0.09, half_y, 0.63),
                    Quat::IDENTITY,
                    STEEL,
                );
            }
            if scene.mode.has_outlet() {
                let radius = if index == 0 { 0.058 } else { 0.11 };
                self.ramp_box(
                    shift + spray_lab::NOZZLE - Vec3::new(0.1, 0.0, 0.0),
                    Vec3::new(0.12, radius, radius),
                    Quat::IDENTITY,
                    ORANGE,
                );
                self.ramp_box(
                    shift + spray_lab::NOZZLE - Vec3::new(0.16, 0.0, 0.38),
                    Vec3::new(0.028, 0.028, 0.38),
                    Quat::IDENTITY,
                    STEEL,
                );
            }
            for y in 0..h {
                for x in 0..w {
                    let cell = At::new(IVec3::new(x as i32, y as i32, 1));
                    let Some(fill) = lane.liquid.fill(cell) else {
                        continue;
                    };
                    if fill <= 0.0015 {
                        continue;
                    }
                    let (origin, edge) = (
                        lane.liquid.frame().corner(cell).value,
                        lane.liquid.frame().cell_size.x,
                    );
                    let z = det::max(0.0015, fill * edge * 0.75);
                    mesh(
                        &mut self.vertices,
                        Shape3::cuboid(Vec3::new(edge * 0.499, edge * 0.499, z * 0.5)),
                        shift + origin + Vec3::new(edge * 0.5, edge * 0.5, z * 0.5),
                        Quat::IDENTITY,
                    );
                }
            }
            self.flush(color);
            for drop in lane.liquid.parcels() {
                let min_radius = if scene.mode == spray_lab::Mode::Impact {
                    0.022
                } else {
                    0.011
                };
                let radius = (0.008 + 1.1 * drop.volume.sqrt()).clamp(min_radius, 0.039);
                // A large airborne parcel can stand for a small spray without
                // changing its conserved volume or the number of impact events.
                let divisions = if drop.velocity.length_squared() > 4.0 && radius > 0.025 {
                    2
                } else {
                    1
                };
                for sample in knorke_integration::physics::detail::cluster(
                    knorke_types::Seed(19),
                    shift + drop.position,
                    radius,
                    divisions,
                ) {
                    mesh(
                        &mut self.vertices,
                        Shape3::sphere(sample.radius),
                        sample.position,
                        Quat::IDENTITY,
                    );
                }
            }
            self.flush(if viscous { GOLD } else { SPRAY_HIGHLIGHT });
            if let Some(ball) = lane.ball() {
                self.ball(shift + ball, spray_lab::BALL_RADIUS, ORANGE);
            }
        }
        self.render.end();
        self.render.rgba()
    }

    pub(super) fn draw_cup_scene(&mut self, scene: &cup_wall::Scene, wall: bool) -> &[u8] {
        self.sagittal = false;
        let (position, center) = if wall {
            (Vec3::new(-3.3, 3.0, 5.2), Vec3::new(0.0, 0.52, 0.0))
        } else {
            (Vec3::new(-1.5, 2.2, 3.4), Vec3::new(-0.15, 0.66, 0.0))
        };
        let aim = center - position;
        self.render.begin(&Camera {
            position,
            yaw: det::atan2(aim.x, -aim.z),
            pitch: det::atan2(aim.y, (aim.x * aim.x + aim.z * aim.z).sqrt()),
            fov_y: if wall { 32.0 } else { 34.0 },
            ..Camera::default()
        });
        self.ramp_box(
            Vec3::new(0.65, 0.0, -0.07),
            Vec3::new(4.5, 3.5, 0.07),
            Quat::IDENTITY,
            FLOOR,
        );
        for y in 0..cup_wall::SIZE[1] {
            for x in 0..cup_wall::SIZE[0] {
                let cell = At::new(IVec3::new(x as i32, y as i32, 1));
                let fill = scene.pool.fill(cell).unwrap();
                if fill <= 0.0015 {
                    continue;
                }
                let (corner, edge) = (
                    scene.pool.frame().corner(cell).value,
                    scene.pool.frame().cell_size.x,
                );
                let surface = det::max(0.001, fill * edge);
                mesh(
                    &mut self.vertices,
                    Shape3::cuboid(Vec3::new(edge * 0.497, edge * 0.497, surface * 0.5)),
                    corner + Vec3::new(edge * 0.5, edge * 0.5, surface * 0.5 + 0.002),
                    Quat::IDENTITY,
                );
            }
        }
        self.flush(BLUE);
        for (index, (body, water)) in scene.cups().enumerate() {
            mesh(
                &mut self.vertices,
                *body.shape(),
                body.position(),
                body.rotation(),
            );
            self.flush([STEEL, GOLD, TURQUOISE][index % 3]);
            if let Shape3::Cup(cup) = *body.shape()
                && let Some((normal, offset)) = water.surface_plane(body, cup_wall::GRAVITY)
            {
                let half = cup.inner_half() - 0.002;
                let surface =
                    |x, y| Vec3::new(x, y, (offset - normal.x * x - normal.y * y) / normal.z);
                let outline = [
                    surface(-half, -half),
                    surface(half, -half),
                    surface(half, half),
                    surface(-half, half),
                ];
                let clipped = clip_surface(&outline, cup.floor_z() + 0.002, true);
                let clipped = clip_surface(&clipped, cup.rim_z() - 0.001, false);
                let world = |p| body.position() + body.rotation().rotate(p);
                for i in 1..clipped.len().saturating_sub(1) {
                    triangle(
                        &mut self.vertices,
                        [world(clipped[0]), world(clipped[i]), world(clipped[i + 1])],
                    );
                }
                self.flush(BLUE);
            }
        }
        if let Some(position) = scene.ball() {
            self.ball(position, cup_wall::BALL_RADIUS, ORANGE);
        }
        for drop in scene.parcels() {
            let radius = (0.023 + 0.5 * drop.volume.sqrt()).clamp(0.025, 0.048);
            mesh(
                &mut self.vertices,
                Shape3::sphere(radius),
                drop.position,
                Quat::IDENTITY,
            );
        }
        self.flush(BLUE);
        self.render.end();
        self.render.rgba()
    }

    pub(super) fn draw_liquid_ramps(&mut self, scene: &liquid_ramps::Scene, group: usize) -> &[u8] {
        self.sagittal = false;
        let position = Vec3::new(6.7, 4.1, 0.0);
        let aim = Vec3::new(1.7, 0.50, 0.0) - position;
        self.render.begin(&Camera {
            position,
            yaw: det::atan2(aim.x, -aim.z),
            pitch: det::atan2(aim.y, (aim.x * aim.x + aim.z * aim.z).sqrt()),
            fov_y: 42.0,
            ..Camera::default()
        });
        let rotation = liquid_ramps::Scene::rotation();
        let colors = if group == 0 {
            [BLUE, CRUDE, GOLD]
        } else {
            [BLUE, PITCH, TURQUOISE]
        };
        let [nx, ny, _] = SIZE;
        let half_x = nx as f32 * CELL * 0.5;
        let half_y = ny as f32 * CELL * 0.5;
        for (i, (lane, color)) in scene.lanes.iter().zip(colors).enumerate() {
            let shift = Vec3::new(0.0, (i as f32 - 1.0) * 1.16, 0.15);
            let world = |p| rotation.rotate(p) + shift;
            self.ramp_box(
                world(Vec3::new(half_x, 0.0, -0.07)),
                Vec3::new(half_x, half_y, 0.07),
                rotation,
                STEEL,
            );
            for side in [-1.0, 1.0] {
                self.ramp_box(
                    world(Vec3::new(half_x, side * half_y, 0.005)),
                    Vec3::new(half_x, 0.022, 0.025),
                    rotation,
                    FLOOR,
                );
            }
            for y in 0..ny {
                for x in 0..nx {
                    let cell = At::new(IVec3::new(x as i32, y as i32, 1));
                    let fill = lane.liquid.fill(cell).unwrap();
                    if fill <= 0.0007 {
                        continue;
                    }
                    let (origin, edge) = (
                        lane.liquid.frame().corner(cell).value,
                        lane.liquid.frame().cell_size.x,
                    );
                    let height = det::min(fill * edge, 0.022);
                    mesh(
                        &mut self.vertices,
                        Shape3::cuboid(Vec3::new(edge * 0.498, edge * 0.498, height * 0.5)),
                        world(origin + Vec3::new(edge * 0.5, edge * 0.5, height * 0.5 + 0.002)),
                        rotation,
                    );
                }
            }
            self.flush(color);
            self.ramp_box(
                world(lane.cube_position()),
                Vec3::new(CUBE, CUBE, CUBE),
                rotation,
                ORANGE,
            );
            for drop in lane.liquid.parcels() {
                mesh(
                    &mut self.vertices,
                    Shape3::sphere(0.047),
                    world(drop.position),
                    Quat::IDENTITY,
                );
            }
            self.flush(color);

            let outlet = world(OUTLET);
            for side in [-1.0, 1.0] {
                self.ramp_box(
                    outlet + Vec3::new(0.0, side * 0.31, 0.29),
                    Vec3::new(0.31, 0.028, 0.29),
                    Quat::IDENTITY,
                    FLOOR,
                );
                self.ramp_box(
                    outlet + Vec3::new(side * 0.31, 0.0, 0.29),
                    Vec3::new(0.028, 0.31, 0.29),
                    Quat::IDENTITY,
                    STEEL,
                );
                self.ramp_box(
                    outlet + Vec3::new(side * 0.18, 0.0, 0.03),
                    Vec3::new(0.13, 0.31, 0.035),
                    Quat::IDENTITY,
                    FLOOR,
                );
                self.ramp_box(
                    outlet + Vec3::new(0.0, side * 0.18, 0.03),
                    Vec3::new(0.05, 0.13, 0.035),
                    Quat::IDENTITY,
                    FLOOR,
                );
            }
            let level = lane.level() * 0.48;
            if level > 0.001 {
                self.ramp_box(
                    outlet + Vec3::new(0.0, 0.0, 0.065 + level * 0.5),
                    Vec3::new(0.28, 0.28, level * 0.5),
                    Quat::IDENTITY,
                    color,
                );
            }
        }
        self.render.end();
        self.render.rgba()
    }

    fn ramp_box(&mut self, centre: Vec3, half: Vec3, orientation: Quat, color: usize) {
        mesh(
            &mut self.vertices,
            Shape3::cuboid(half),
            centre,
            orientation,
        );
        self.flush(color);
    }

    pub(super) fn new() -> Self {
        let mut render = Renderer::new(W, H).expect("valid lab viewport");
        render.options.background = Srgba8::from_rgb_u32(0x15212d);
        render.options.sun_strength = 0.6;
        render.options.sun_dir = [0.35, -0.85, -0.4];
        let textures =
            COLORS.map(|rgba| render.add_texture(Texture::from_rgba(1, 1, &rgba).unwrap()));
        Self {
            render,
            textures,
            vertices: Vec::with_capacity(1500),
            overlap: Vec::with_capacity(8),
            sagittal: false,
        }
    }

    pub(super) fn draw(&mut self, lab: &Lab, perspective: Perspective) -> &[u8] {
        let cutaway = perspective == Perspective::Section;
        // Look from the incoming side so the target cannot hide the contact marker.
        let (position, center) = match lab.demo {
            Demo::Ccd | Demo::Raycast | Demo::ShapeCast => {
                (Vec3::new(-6.5, 8.7, 13.8), Vec3::new(0.0, 1.4, 0.0))
            }
            Demo::Wall => (Vec3::new(7.5, 9.5, 15.0), Vec3::new(0.0, 2.3, 0.0)),
            Demo::RubberBand | Demo::Hose | Demo::HoseBall => {
                (Vec3::new(5.5, 10.1, 12.2), Vec3::new(0.0, 4.1, 0.0))
            }
            Demo::SoftOpening if cutaway => {
                (Vec3::new(13.2, 6.35, -3.1), Vec3::new(0.0, 5.05, 0.0))
            }
            Demo::SoftOpening if perspective == Perspective::External => {
                (Vec3::new(0.0, 8.65, -0.64), Vec3::new(0.0, 3.42, -0.02))
            }
            Demo::SoftOpening if perspective == Perspective::ExternalContact => {
                (Vec3::new(3.2, 11.1, -3.1), Vec3::new(0.0, 4.25, 0.0))
            }
            Demo::SoftOpening => (Vec3::new(1.7, 9.8, 6.7), Vec3::new(0.0, 4.26, 0.0)),
            _ => (Vec3::new(7.5, 8.7, 13.8), Vec3::new(0.0, 1.4, 0.0)),
        };
        let aim = center - position;
        self.render.begin(&Camera {
            position,
            yaw: det::atan2(aim.x, -aim.z),
            pitch: det::atan2(aim.y, (aim.x * aim.x + aim.z * aim.z).sqrt()),
            fov_y: 41.0,
            ..Camera::default()
        });
        if perspective != Perspective::Oblique
            && let Some(elastic) = &lab.elastic
        {
            self.sagittal = cutaway;
            self.draw_soft_opening(elastic, perspective);
            self.sagittal = false;
            self.render.end();
            return self.render.rgba();
        }

        self.overlap.clear();
        if lab.demo == Demo::Overlap {
            let center = lab.overlap_at(&mut self.overlap);
            let x = Vec3::new(QUERY_RADIUS, 0.0, 0.0);
            let y = Vec3::new(0.0, QUERY_RADIUS, 0.0);
            let z = UP * QUERY_RADIUS;
            self.ring(center, x, y, VIOLET);
            self.ring(center, x, z, VIOLET);
            self.ring(center, y, z, VIOLET);
        } else if matches!(lab.demo, Demo::Raycast | Demo::ShapeCast) {
            let (contact, end) = lab.cast_marks();
            let elapsed = (lab.tick as f32 / 105.0).clamp(0.0, 1.0);
            let p = QUERY_START + (end - QUERY_START) * elapsed;
            let (radius, color) = if lab.demo == Demo::Raycast {
                (0.09, TURQUOISE)
            } else {
                (QUERY_RADIUS, GOLD)
            };
            self.line(QUERY_START, p, 0.035, color);
            self.ball(p, radius, color);
            if elapsed >= 1.0 {
                let marker = contact
                    + UP * if lab.demo == Demo::ShapeCast {
                        0.85
                    } else {
                        0.08
                    };
                self.line(contact, marker, 0.035, RED);
                self.ball(marker, 0.16, RED);
            }
        }

        for (handle, body) in lab.world.bodies() {
            let p = body.position();
            if body.is_sensor() {
                let shade = if lab.sensor_active { GOLD } else { TURQUOISE };
                let corners = [
                    Vec3::new(-1.35, -1.0, 0.0),
                    Vec3::new(1.35, -1.0, 0.0),
                    Vec3::new(1.35, 1.0, 0.0),
                    Vec3::new(-1.35, 1.0, 0.0),
                ];
                for i in 0..4 {
                    self.line(p + corners[i], p + corners[(i + 1) % 4], 0.045, shade);
                }
                continue;
            }
            let color = match body.kind() {
                BodyKind::Static if handle.index() == 0 => FLOOR,
                BodyKind::Static if self.overlap.contains(&handle) => GOLD,
                BodyKind::Static => STEEL,
                BodyKind::Kinematic => TURQUOISE,
                BodyKind::Dynamic if Some(handle) == lab.focus => GOLD,
                BodyKind::Dynamic if lab.demo == Demo::Wall => {
                    [BLUE, ORANGE, TURQUOISE][(handle.index() as usize / 14) % 3]
                }
                BodyKind::Dynamic if body.is_asleep() => BLUE,
                BodyKind::Dynamic => [BLUE, ORANGE, TURQUOISE][handle.index() as usize % 3],
            };
            mesh(&mut self.vertices, *body.shape(), p, body.rotation());
            self.flush(color);
        }
        for i in -6..=6 {
            self.line(
                Vec3::new(i as f32, -3.2, 0.004),
                Vec3::new(i as f32, 3.2, 0.004),
                0.012,
                STEEL,
            );
        }
        for i in -3..=3 {
            self.line(
                Vec3::new(-6.6, i as f32, 0.006),
                Vec3::new(6.6, i as f32, 0.006),
                0.012,
                STEEL,
            );
        }
        if let Some(elastic) = &lab.elastic {
            self.draw_elastic(elastic);
        }
        for &(body, anchor, color) in &lab.links {
            let color = [ORANGE, TURQUOISE, GOLD][color];
            self.ball(anchor, 0.12, color);
            self.line(
                anchor,
                lab.world.body(body).unwrap().position(),
                0.035,
                color,
            );
        }
        if lab.grabbing() {
            let body = lab.world.body(lab.focus.unwrap()).unwrap();
            let held = body.position() + body.rotation().rotate(UP * 0.42);
            self.ball(lab.hand, 0.13, TURQUOISE);
            self.line(held, lab.hand, 0.028, TURQUOISE);
        }
        if lab.demo == Demo::Wall {
            for (id, &(born, at)) in lab.cracks.iter().enumerate() {
                let age = (lab.tick - born) as f32 / 60.;
                for chip in knorke_integration::physics::detail::chips(
                    knorke_types::Seed(id as u64),
                    at,
                    age,
                    3,
                ) {
                    self.ball(chip.position, chip.radius, ORANGE);
                }
            }
        }
        if lab.demo == Demo::Blast {
            self.ball(BLAST, 0.13, ORANGE);
            if let Some(age @ 0..=23) = lab.tick.checked_sub(62) {
                let radius = 0.2 + age as f32 * 0.15;
                self.ring(
                    Vec3::new(BLAST.x, BLAST.y, 0.025),
                    Vec3::new(radius, 0.0, 0.0),
                    Vec3::new(0.0, radius, 0.0),
                    ORANGE,
                );
            }
        }
        if lab.demo == Demo::Ccd && lab.tick > 31 {
            let point = lab.world.body(lab.focus.unwrap()).unwrap().position();
            self.line(CCD_START, point, 0.022, GOLD);
        }
        if lab.demo == Demo::Stack {
            for (_, _, contact) in lab.world.contacts() {
                for p in contact.points() {
                    self.ball(p.point + UP * 0.035, 0.051, RED);
                }
            }
        }
        self.render.end();
        self.render.rgba()
    }

    fn flush(&mut self, color: usize) {
        if self.sagittal {
            // In the sagittal illustration, the cavity extends upwards into the
            // pelvis and the shaft approaches the opening from below.
            for point in &mut self.vertices {
                point.y = 8.3 - point.y;
                point.z = -point.z;
            }
        }
        self.render
            .draw_triangles(&self.vertices, self.textures[color], 1.0, false);
        self.vertices.clear();
    }

    fn ball(&mut self, p: Vec3, radius: f32, color: usize) {
        mesh(
            &mut self.vertices,
            Shape3::sphere(radius),
            p,
            Quat::IDENTITY,
        );
        self.flush(color);
    }

    fn draw_elastic(&mut self, elastic: &Elastic) {
        let at = elastic.tip;
        match elastic.tool {
            Tool::Point => {
                let tool = [
                    (at, 0.0),
                    (at + TAPER_LENGTH, TAPER_RADIUS),
                    (at + TAPER_LENGTH + TAPER_SHAFT, TAPER_RADIUS),
                    (at + TAPER_LENGTH + TAPER_SHAFT, 0.0),
                ];
                surface(&mut self.vertices, &tool, false);
                self.flush(STEEL);
            }
            Tool::Ball => {
                let shaft = [
                    (at, BALL_SHAFT_RADIUS),
                    (at + BALL_SHAFT_LENGTH, BALL_SHAFT_RADIUS),
                    (at + BALL_SHAFT_LENGTH, 0.0),
                ];
                surface(&mut self.vertices, &shaft, false);
                self.flush(STEEL);
                self.ball(UP * at, BALL_RADIUS, GOLD);
            }
            Tool::Rounded => {
                self.draw_soft_opening(elastic, Perspective::Oblique);
                return;
            }
        }

        let rings = elastic.rings();
        let mut outer = [(0.0, 0.0); 9];
        let mut inner = outer;
        let count = if let [ring] = rings {
            for (i, dz) in [-0.065, 0.065].into_iter().enumerate() {
                outer[i] = (ring.height + dz, ring.outer_radius());
                inner[i] = (ring.height + dz, ring.radius);
            }
            2
        } else {
            for (i, ring) in rings.iter().enumerate() {
                outer[i] = (ring.height, ring.outer_radius());
                inner[i] = (ring.height, ring.radius);
            }
            rings.len()
        };
        surface(&mut self.vertices, &outer[..count], false);
        surface(&mut self.vertices, &inner[..count], true);
        self.flush(RUBBER);
        surface(&mut self.vertices, &[inner[0], outer[0]], false);
        surface(
            &mut self.vertices,
            &[outer[count - 1], inner[count - 1]],
            false,
        );
        self.flush(RUBBER_RIM);
    }

    fn draw_rounded_tool(&mut self, elastic: &Elastic) {
        let at = elastic.tip;
        const TOOL_SEGMENTS: usize = 64;
        const GLANS_SEGMENTS: usize = 24;
        let mut tool = [(0.0, 0.0); TOOL_SEGMENTS + 2];
        for (i, section) in tool[..=TOOL_SEGMENTS].iter_mut().enumerate() {
            let distance = if i <= GLANS_SEGMENTS {
                ROUNDED_TIP * i as f32 / GLANS_SEGMENTS as f32
            } else {
                let t = (i - GLANS_SEGMENTS) as f32 / (TOOL_SEGMENTS - GLANS_SEGMENTS) as f32;
                ROUNDED_TIP + t * (ROUNDED_LENGTH - ROUNDED_TIP - 0.001)
            };
            let height = at + distance;
            *section = (height, elastic.tool.radius_at(at, height));
        }
        tool[TOOL_SEGMENTS + 1] = (tool[TOOL_SEGMENTS].0, 0.0);
        let tool_point = |section: (f32, f32), side| {
            let mut point = narrow_section(section, side);
            point.x += elastic.bend_at(section.0);
            point
        };
        surface_with(
            &mut self.vertices,
            &tool[..=GLANS_SEGMENTS],
            false,
            tool_point,
        );
        self.flush(GLANS);
        surface_with(
            &mut self.vertices,
            &tool[GLANS_SEGMENTS..],
            false,
            tool_point,
        );
        self.flush(ROUNDED_TOOL);
    }

    fn draw_soft_opening(&mut self, elastic: &Elastic, perspective: Perspective) {
        let cutaway = perspective == Perspective::Section;
        if cutaway {
            self.draw_pelvic_context();
        }
        // Keep the vestibule visible in the axial view while the same forces act on it.
        if perspective != Perspective::External {
            self.draw_rounded_tool(elastic);
        }

        const SUBDIVISIONS: usize = 8;
        const WALL_SEGMENTS: usize = 8 * SUBDIVISIONS;
        let inner: [(f32, f32); WALL_SEGMENTS + 1] = core::array::from_fn(|i| {
            let height = CANAL_DEEP_END
                + (CANAL_ENTRANCE - CANAL_DEEP_END) * (i as f32 / WALL_SEGMENTS as f32);
            (height, elastic.rendered_bore_radius(height))
        });
        let inner_point = |section: (f32, f32), side| {
            let mut point = narrow_section(section, side);
            point.x += elastic.bore_offset(section.0);
            point
        };
        let outer = core::array::from_fn::<_, { WALL_SEGMENTS + 1 }, _>(|i| {
            let rings = elastic.rings();
            let lower = (i / SUBDIVISIONS).min(rings.len() - 2);
            let t = (i - lower * SUBDIVISIONS) as f32 / SUBDIVISIONS as f32;
            let a = soft_outer_radius(lower, rings[lower].radius);
            let b = soft_outer_radius(lower + 1, rings[lower + 1].radius);
            (inner[i].0, a + (b - a) * t)
        });
        let last = outer.len() - 1;
        let outer_point = |(height, radius), side| {
            let axis = radial(1.0, side, PROFILE_SIDES);
            let along = (height - outer[0].0) / (outer[last].0 - outer[0].0);
            let raised = along * along * (0.18 * axis.x.abs() + 0.035 * axis.x);
            let anterior = det::max(-axis.y, 0.0);
            Vec3::new(
                axis.x * radius * (1.0 - 0.25 * axis.y.abs()),
                canal_center(height) + axis.y * radius * 1.65
                    - along * along * anterior * anterior * 0.38,
                height + raised,
            )
        };
        let sides = if cutaway { 5..23 } else { 0..PROFILE_SIDES };
        surface_sector(
            &mut self.vertices,
            &outer,
            false,
            sides.clone(),
            outer_point,
        );
        self.flush(SOFT_OUTER);
        surface_sector(&mut self.vertices, &inner, true, sides.clone(), inner_point);
        // Close off the deep end of the schematic canal.
        for side in sides.clone() {
            triangle(
                &mut self.vertices,
                [
                    Vec3::new(0.0, canal_center(inner[0].0), inner[0].0),
                    inner_point(inner[0], side),
                    inner_point(inner[0], side + 1),
                ],
            );
        }
        self.flush(SOFT_INNER);

        let lip_point = |side, t: f32| {
            let outside = outer_point(outer[last], side);
            let inside = inner_point(inner[last], side);
            let axis = radial(1.0, side, PROFILE_SIDES).x;
            let thickness = outer[last].1 - inner[last].1;
            let lobe = axis * axis;
            let compression = elastic.fold_load(axis);
            let fold = |center: f32, span: f32| {
                let f = 1.0 - ((t - center) / span).abs();
                let r = f.clamp(0.0, 1.0);
                r * r * (3.0 - 2.0 * r)
            };
            let outer_fold = fold(0.27, 0.27) * 0.91 * (1.0 - 0.31 * compression);
            let inner_center = 0.73 - 0.05 * compression * lobe;
            let inner_fold = fold(inner_center, 0.20) * 0.75 * (1.0 - 0.62 * compression);
            outside + (inside - outside) * t + UP * (thickness * (outer_fold + inner_fold) * lobe)
        };
        const LIP_STRIPS: usize = 16;
        for (strips, color) in [
            (0..8, OUTER_FOLD),
            (8..14, SOFT_LIP),
            (14..LIP_STRIPS, VESTIBULE),
        ] {
            for strip in strips {
                let start = strip as f32 / LIP_STRIPS as f32;
                let end = (strip + 1) as f32 / LIP_STRIPS as f32;
                for side in sides.clone() {
                    let next = side + 1;
                    quad(
                        &mut self.vertices,
                        [
                            lip_point(side, start),
                            lip_point(next, start),
                            lip_point(next, end),
                            lip_point(side, end),
                        ],
                    );
                }
            }
            self.flush(color);
        }
        if !cutaway {
            // The anterior end (negative Y) carries the hood, followed by the
            // urethral opening and then the vaginal entrance. Both landmarks
            // follow the deforming vestibular surface.
            let anterior = 3 * PROFILE_SIDES / 4;
            let hood = lip_point(anterior, 0.38);
            let glans = lip_point(anterior, 0.47);
            let meatus = lip_point(anterior, 0.70);
            self.ellipsoid(hood + UP * 0.022, Vec3::new(0.15, 0.12, 0.078), SOFT_LIP);
            self.ellipsoid(
                glans + UP * 0.025,
                Vec3::new(0.069, 0.076, 0.051),
                CLITORAL_GLANS,
            );
            self.ellipsoid(
                meatus + UP * 0.008,
                Vec3::new(0.047, 0.061, 0.010),
                SOFT_INNER,
            );
        }
        if cutaway {
            for side in [sides.start, sides.end] {
                for i in 0..last {
                    let a = outer_point(outer[i], side);
                    let b = outer_point(outer[i + 1], side);
                    let c = inner_point(inner[i + 1], side);
                    let d = inner_point(inner[i], side);
                    quad(
                        &mut self.vertices,
                        if side == sides.start {
                            [a, d, c, b]
                        } else {
                            [a, b, c, d]
                        },
                    );
                }
                for strip in 0..LIP_STRIPS {
                    let a = lip_point(side, strip as f32 / LIP_STRIPS as f32);
                    let b = lip_point(side, (strip + 1) as f32 / LIP_STRIPS as f32);
                    let floor = inner_point(inner[last], side);
                    triangle(&mut self.vertices, [a, b, floor]);
                }
            }
            self.flush(CUT_FACE);
        }
        for side in sides {
            let next = side + 1;
            quad(
                &mut self.vertices,
                [
                    inner_point(inner[0], side),
                    inner_point(inner[0], next),
                    outer_point(outer[0], next),
                    outer_point(outer[0], side),
                ],
            );
        }
        self.flush(SOFT_OUTER);
    }

    fn ellipsoid(&mut self, center: Vec3, radii: Vec3, color: usize) {
        rounded(&mut self.vertices, 1.0, 0.0, Axis3::Z, |p| {
            center + Vec3::new(p.x * radii.x, p.y * radii.y, p.z * radii.z)
        });
        self.flush(color);
    }

    fn draw_pelvic_context(&mut self) {
        let outline = [
            (-2.46, 0.18),
            (-2.10, -0.65),
            (-0.95, -0.92),
            (1.55, -0.87),
            (2.31, -0.38),
            (2.55, 0.65),
            (2.28, 1.83),
            (1.80, 2.71),
            (1.03, 3.37),
            (0.25, 3.65),
            (-0.78, 3.48),
            (-1.63, 2.94),
            (-2.24, 1.82),
        ]
        .map(|(y, z)| Vec3::new(-1.22, y, z));
        let center = Vec3::new(-1.22, 0.0, 1.25);
        for i in 0..outline.len() {
            triangle(
                &mut self.vertices,
                [center, outline[(i + 1) % outline.len()], outline[i]],
            );
        }
        self.flush(PELVIC_TISSUE);

        self.pelvic_tube(
            &[
                Vec3::new(-0.2, 2.00, -0.40),
                Vec3::new(-0.2, 2.06, 0.55),
                Vec3::new(-0.2, 1.88, 1.59),
                Vec3::new(-0.2, 1.48, 2.42),
            ],
            0.17,
            PELVIC_BONE,
        );
        self.ellipsoid(
            Vec3::new(-0.1, -2.04, 2.10),
            Vec3::new(0.30, 0.25, 0.59),
            PELVIC_BONE,
        );

        self.pelvic_tube(
            &[
                Vec3::new(0.0, 1.54, -0.38),
                Vec3::new(0.0, 1.73, 0.68),
                Vec3::new(0.0, 1.58, 1.72),
                Vec3::new(0.0, 1.15, 2.67),
                Vec3::new(0.0, 1.03, 3.16),
            ],
            0.25,
            RECTUM,
        );
        self.ellipsoid(
            Vec3::new(0.05, -1.08, 1.45),
            Vec3::new(0.33, 0.65, 0.53),
            BLADDER,
        );
        self.pelvic_tube(
            &[
                Vec3::new(0.0, -1.16, 1.78),
                Vec3::new(0.0, -1.27, 2.39),
                Vec3::new(0.0, -1.19, 3.03),
                Vec3::new(0.0, -1.02, 3.38),
            ],
            0.073,
            BLADDER,
        );

        self.ellipsoid(
            Vec3::new(0.06, -0.23, 0.59),
            Vec3::new(0.30, 0.53, 0.72),
            UTERUS,
        );
        self.pelvic_tube(
            &[
                Vec3::new(0.04, -0.19, 0.91),
                Vec3::new(0.04, 0.10, 1.32),
                Vec3::new(0.04, canal_center(CANAL_DEEP_END), CANAL_DEEP_END),
            ],
            0.19,
            UTERUS,
        );
    }

    fn pelvic_tube(&mut self, path: &[Vec3], radius: f32, color: usize) {
        const SIDES: usize = 12;
        let point = |index: usize, side| {
            let tangent = (path[(index + 1).min(path.len() - 1)] - path[index.saturating_sub(1)])
                .normalized();
            let ring = radial(radius, side, SIDES);
            path[index] + Vec3::new(ring.x, -tangent.z * ring.y, tangent.y * ring.y)
        };
        for i in 0..path.len() - 1 {
            for side in 0..SIDES {
                quad(
                    &mut self.vertices,
                    [
                        point(i, side),
                        point(i, side + 1),
                        point(i + 1, side + 1),
                        point(i + 1, side),
                    ],
                );
            }
        }
        self.flush(color);
    }

    fn ring(&mut self, center: Vec3, u: Vec3, v: Vec3, color: usize) {
        let point = |i| {
            let angle = i as f32 * core::f32::consts::TAU / 24.0;
            center + u * det::cos(angle) + v * det::sin(angle)
        };
        for i in 0..24 {
            self.line(point(i), point(i + 1), 0.025, color);
        }
    }

    fn line(&mut self, a: Vec3, b: Vec3, radius: f32, color: usize) {
        let direction = b - a;
        let length = direction.length();
        if length < 0.001 {
            return;
        }
        let x = direction / length;
        let reference = if x.z.abs() < 0.8 {
            UP
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let y = reference.cross(x).normalized();
        let z = x.cross(y);
        let center = (a + b) * 0.5;
        box_faces(
            &mut self.vertices,
            Vec3::new(length * 0.5, radius, radius),
            |p| center + x * p.x + y * p.y + z * p.z,
        );
        self.flush(color);
    }
}

fn mesh(out: &mut Vec<Vertex>, shape: Shape3, at: Vec3, rotation: Quat) {
    let point = |p| at + rotation.rotate(p);
    match shape {
        Shape3::Cuboid { half } => box_faces(out, half, point),
        Shape3::Cup(cup) => {
            for (offset, half) in cup.parts() {
                box_faces(out, half, |p| point(p + offset));
            }
        }
        Shape3::Sphere { radius } => rounded(out, radius, 0.0, Axis3::Z, point),
        Shape3::Capsule {
            axis,
            half_height,
            radius,
        } => rounded(out, radius, half_height, axis, point),
    }
}

fn clip_surface(points: &[Vec3], z: f32, keep_above: bool) -> Vec<Vec3> {
    let mut result = Vec::with_capacity(6);
    let Some(mut previous) = points.last().copied() else {
        return result;
    };
    let inside = |point: Vec3| {
        if keep_above {
            point.z >= z
        } else {
            point.z <= z
        }
    };
    for &current in points {
        if inside(previous) != inside(current) {
            let t = (z - previous.z) / (current.z - previous.z);
            result.push(previous + (current - previous) * t);
        }
        if inside(current) {
            result.push(current);
        }
        previous = current;
    }
    result
}

fn box_faces(out: &mut Vec<Vertex>, half: Vec3, point: impl Fn(Vec3) -> Vec3) {
    let p = [
        Vec3::new(-half.x, -half.y, -half.z),
        Vec3::new(half.x, -half.y, -half.z),
        Vec3::new(half.x, half.y, -half.z),
        Vec3::new(-half.x, half.y, -half.z),
        Vec3::new(-half.x, -half.y, half.z),
        Vec3::new(half.x, -half.y, half.z),
        Vec3::new(half.x, half.y, half.z),
        Vec3::new(-half.x, half.y, half.z),
    ]
    .map(point);
    for [a, b, c, d] in [
        [3, 2, 1, 0],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
    ] {
        quad(out, [p[a], p[b], p[c], p[d]]);
    }
}

fn rounded(
    out: &mut Vec<Vertex>,
    radius: f32,
    half: f32,
    axis: Axis3,
    point: impl Fn(Vec3) -> Vec3,
) {
    const SIDES: usize = 12;
    const HEMI: usize = 4;
    let sample = |ring: usize, side: usize| {
        let (offset, elevation) = if ring <= HEMI {
            (
                -half,
                (ring as f32 / HEMI as f32 - 1.0) * core::f32::consts::FRAC_PI_2,
            )
        } else {
            (
                half,
                ((ring - HEMI - 1) as f32 / HEMI as f32) * core::f32::consts::FRAC_PI_2,
            )
        };
        let azimuth = (side % SIDES) as f32 * core::f32::consts::TAU / SIDES as f32;
        let rr = radius * det::cos(elevation);
        let (x, y, z) = (
            rr * det::cos(azimuth),
            rr * det::sin(azimuth),
            offset + radius * det::sin(elevation),
        );
        point(match axis {
            Axis3::X => Vec3::new(z, x, y),
            Axis3::Y => Vec3::new(y, z, x),
            Axis3::Z => Vec3::new(x, y, z),
        })
    };
    for r in 0..=2 * HEMI {
        if r == HEMI && half == 0.0 {
            continue;
        }
        for s in 0..SIDES {
            quad(
                out,
                [
                    sample(r, s),
                    sample(r, s + 1),
                    sample(r + 1, s + 1),
                    sample(r + 1, s),
                ],
            );
        }
    }
}

fn radial(radius: f32, index: usize, sides: usize) -> Vec3 {
    let angle = index as f32 * core::f32::consts::TAU / sides as f32;
    Vec3::new(radius * det::cos(angle), radius * det::sin(angle), 0.0)
}

const PROFILE_SIDES: usize = 32;

fn narrow_section((height, radius): (f32, f32), side: usize) -> Vec3 {
    let circle = radial(radius, side, PROFILE_SIDES);
    // The closed opening reads as a narrow oval and becomes rounder under load.
    // Use the same monotone map for the body and the opening to preserve clearance.
    Vec3::new(
        circle.x * rounded_section_width(radius),
        canal_center(height) + circle.y * rounded_section_depth(radius),
        height,
    )
}

fn surface(out: &mut Vec<Vertex>, profile: &[(f32, f32)], inward: bool) {
    surface_with(out, profile, inward, |(height, radius), side| {
        UP * height + radial(radius, side, PROFILE_SIDES)
    });
}

fn surface_with(
    out: &mut Vec<Vertex>,
    profile: &[(f32, f32)],
    inward: bool,
    point: impl Fn((f32, f32), usize) -> Vec3,
) {
    surface_sector(out, profile, inward, 0..PROFILE_SIDES, point);
}

fn surface_sector(
    out: &mut Vec<Vertex>,
    profile: &[(f32, f32)],
    inward: bool,
    sides: Range<usize>,
    point: impl Fn((f32, f32), usize) -> Vec3,
) {
    for pair in profile.windows(2) {
        let [lower, upper] = [pair[0], pair[1]];
        for side in sides.clone() {
            let a = point(lower, side);
            let b = point(lower, side + 1);
            let c = point(upper, side + 1);
            let d = point(upper, side);
            quad(out, if inward { [b, a, d, c] } else { [a, b, c, d] });
        }
    }
}

fn triangle(out: &mut Vec<Vertex>, points: [Vec3; 3]) {
    out.extend(points.map(|p| Vertex {
        x: p.x,
        y: p.z,
        z: -p.y,
        u: 0.0,
        v: 0.0,
    }));
}

fn quad(out: &mut Vec<Vertex>, [a, b, c, d]: [Vec3; 4]) {
    triangle(out, [a, b, c]);
    triangle(out, [a, c, d]);
}
