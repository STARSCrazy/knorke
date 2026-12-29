//! Optional single-threaded WebAssembly host for the material lab.
//! The offline recorder and this host share the same scene constructors and tick script.
#[path = "../../../crates/knorke-integration/examples/grain_lab/scenes.rs"]
mod scenes;
use knorke_math::Vec3;
use knorke_physics::{
    Shape3,
    grains::{Grain, Material, Tool},
};
use scenes::{ALL, Lab, R, TICKS};
use std::cell::RefCell;

struct Live {
    lab: Lab,
    tick: u32,
    output: Vec<f32>,
    ball: Option<Vec3>,
}
thread_local! {static LIVE:RefCell<Option<Live>>=const{RefCell::new(None)};}

/// Load a scene in the same order as the recording.
#[allow(unsafe_code)]
// SAFETY: unique C symbol, integer input is checked before indexing.
#[unsafe(no_mangle)]
pub extern "C" fn grain_start(scene: u32) -> u32 {
    let Some(&scene) = ALL.get(scene as usize) else {
        return 0;
    };
    let lab = Lab::new(scene);
    let linked = lab.linked;
    debug_assert!(!scene.info().0.is_empty());
    LIVE.with_borrow_mut(|s| {
        *s = Some(Live {
            lab,
            tick: 0,
            output: Vec::with_capacity(10 * 3200 + 12),
            ball: None,
        })
    });
    linked as u32
}

impl Live {
    fn advance(&mut self, mode: u32, at: Vec3) {
        let mut extra = None;
        if mode == 1 {
            let from = self.ball.unwrap_or(Vec3::new(at.x, at.y, 3.2));
            let dx = at - from;
            let to = if dx.length() > 0.14 {
                from + dx.normalize_or_zero() * 0.14
            } else {
                at
            };
            let mut tool = Tool::new(Shape3::sphere(0.26), from);
            tool.to = to;
            self.ball = Some(to);
            extra = Some(tool);
        } else {
            self.ball = None;
            // Keep space for the scripted source. One small cluster every
            // other tick, sharing its velocity with the original stream.
            if mode == 2 && self.tick.is_multiple_of(2) && self.lab.g.particles().len() < 3100 {
                for x in [-R, R] {
                    for y in [-R, R] {
                        let p = Vec3::new(at.x + x, at.y + y, 2.85);
                        let mut grain = Grain::new(p, Material::SAND);
                        grain.velocity.z = -3.4;
                        if self.lab.g.add(grain).is_err() {
                            break;
                        }
                    }
                }
            }
        }
        self.lab.step(self.tick, extra.as_mut());
        self.tick += 1;
        let (p, r) = self.lab.scene.obstacle(self.tick).unwrap_or_default();
        let b = self.ball.unwrap_or_default();
        self.output.clear();
        self.output.extend_from_slice(&[
            self.lab.g.particles().len() as f32,
            self.lab.cracks as f32,
            self.lab.g.bridge_count() as f32,
            self.tick as f32,
            p.x,
            p.y,
            p.z,
            r,
            b.x,
            b.y,
            b.z,
            if self.ball.is_some() { 0.26 } else { 0. },
        ]);
        for g in self.lab.g.particles() {
            let v = g.position;
            self.output.extend_from_slice(&[v.x, v.y, v.z]);
        }
        for q in &self.lab.orientation {
            self.output.extend_from_slice(&[q.x, q.y, q.z, q.w]);
        }
        match self.lab.scene {
            scenes::Scene::Vessel => {
                self.output
                    .extend(self.lab.broken_glass().map(|pair| pair as f32));
            }
            scenes::Scene::Cloth => {
                for p in &self.lab.g.particles()[self.lab.linked..] {
                    let v = p.velocity;
                    self.output.extend_from_slice(&[v.x, v.y, v.z]);
                }
            }
            _ => {}
        }
    }
}

/// Advance one tick. Returns a read-only float buffer valid until the next call.
/// Header: count, ruptures, bridges, tick, two (x,y,z,r) tools. Then xyz per point.
/// The two pouring demos, sheet and vessel append an xyzw quaternion per point.
/// The sheet then appends xyz velocities of its loose grains. The vessel
/// appends one packed endpoint pair per broken link (a * shell_count + b).
/// A null pointer signals an invalid request or the end of a one-minute session.
#[allow(unsafe_code)]
// SAFETY: unique export, never dereferences host pointers. The thread-local
// vector retains its allocation between calls and is read synchronously by JS.
#[unsafe(no_mangle)]
pub extern "C" fn grain_tick(mode: u32, x: f32, y: f32, z: f32) -> *const f32 {
    LIVE.with_borrow_mut(|slot| {
        let Some(s) = slot else {
            return std::ptr::null();
        };
        if mode > 2 || ![x, y, z].iter().all(|v| v.abs() <= 10.) || s.tick >= 15 * TICKS {
            return std::ptr::null();
        }
        s.advance(mode, Vec3::new(x, y, z));
        s.output.as_ptr()
    })
}
