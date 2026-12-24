//! The probe (3D-3 C9): six pictures of the scene all around one place, kept as a table the lit
//! surface programs read in place of ambient light and environment (`Probe` of `light.rs`,
//! `ProbeAround` and `ProbeAlong` of `scene3d_light.hlsli`).
//!
//! `knorke-gpu` has neither cube textures nor mip levels, and the surface programs sample
//! nothing: they read storage buffers. So the pictures become one more buffer. Each is drawn as
//! any frame, copied into a strip of all six, and one compute pass (`scene3d_probe.comp`) packs
//! the strip into the table, with every halved size down to one texel a picture, the blur of a
//! rough surface, and at the end the light of a matte surface facing each side.
use super::*;
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREUSAGE_SAMPLER;
use knorke_gpu::{Compute64, ComputeInput, Filter, Samplers, Storage};

/// Largest picture size: one compute pass reaches 65535 groups of 64 entries, and the table
/// has about `8 * size * size` of them.
const MAX_SIZE: u32 = 512;

/// Forward and up of the six views (right is forward x up, as a camera's), in the order of the
/// table: +x -x +y -y +z -z. `ProbeForward` and `ProbeUp` of `scene3d_light.hlsli`.
const FACES: [([f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
];

/// The view of picture `face` from `eye`: a quarter turn wide and high, `size` pixels a side.
fn face_view(eye: Vec3, near: f32, face: usize, size: u32) -> View {
    let (f, u) = FACES[face];
    let forward = Vec3::new(f[0], f[1], f[2]);
    let up = Vec3::new(u[0], u[1], u[2]);
    let right = forward.cross(up);
    // the picture's edge is as far from its centre as the picture plane from the eye
    let half = size as f32 * 0.5;
    // one pixel of margin, as `View::new`
    let slope = (half + 1.0) / half;
    View {
        eye,
        forward,
        right,
        up,
        flat_right: right,
        near,
        focal: half,
        cx: half,
        cy: half,
        tan_l: slope,
        tan_r: slope,
        tan_t: slope,
        tan_b: slope,
    }
}

/// What the probe is made of on the GPU.
#[derive(Debug)]
pub(super) struct ProbeMaps<'d> {
    /// Texels a side of a picture.
    size: u32,
    /// The picture being drawn and its depth target: the renderer's own while it is drawn, so
    /// the frame's depth target keeps its size.
    face: Texture<'d>,
    depth: Option<Texture<'d>>,
    /// All six pictures side by side, as the compute program samples them.
    strip: Texture<'d>,
    kernel: Compute64<'d>,
    samplers: Samplers<'d>,
    table: Storage<'d>,
    /// Where the table's pictures were taken; `None` before the first.
    at: Option<Vec3>,
}

impl<'d> ProbeMaps<'d> {
    fn new(gpu: Gpu<'d>, shaders: &ShaderLibrary<'d>, size: u32) -> Result<Self, Diagnostic> {
        let picture =
            |width, usage| Texture::new(gpu, TextureDesc::new(width, size, PICTURE_FORMAT, usage));
        Ok(Self {
            size,
            face: picture(size, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET)?,
            depth: None,
            strip: picture(6 * size, SDL_GPU_TEXTUREUSAGE_SAMPLER)?,
            kernel: Compute64::new(shaders, "scene3d_probe.comp")?,
            samplers: Samplers::new(gpu)?,
            // four bytes an entry; storage comes in multiples of 16
            table: Storage::computed(gpu, (entries(size) * 4).next_multiple_of(16))?,
            at: None,
        })
    }

    /// Where the pictures were taken and their size, once there are any.
    pub(super) fn taken(&self) -> Option<(Vec3, u32)> {
        Some((self.at?, self.size))
    }

    /// The table, once it holds pictures.
    pub(super) fn table(&self) -> Option<BufferRef<'_>> {
        self.at.map(|_| self.table.buffer())
    }
}

/// Entries of the table for pictures of `size` a side: six pictures of every halved size down
/// to one texel, then the light of each side.
fn entries(size: u32) -> u32 {
    8 * size * size - 2 + 6
}

impl<'d> Renderer3d<'d> {
    /// Takes the probe's pictures: the scene and list of `frame` six times, all around its eye
    /// (where its view looks does not matter), `size` texels a side (a power of two up to 512;
    /// the larger, the sharper a smooth surface mirrors). From then on `Options3d::probe`
    /// lights the surfaces by them, until the next call replaces them.
    ///
    /// The pictures are drawn with the frame's options, but without probe, colour grade,
    /// palette, outlines and ambient occlusion: the frame that mirrors them applies those itself. Leave out of the
    /// list what moves, a mirror image does not follow it. Billboards and backdrop layers are
    /// drawn for each view apart and may break where two pictures meet; a sky gradient does not.
    /// Virtual geometry shows the detail that is loaded at the call, nothing is fetched for the
    /// six views.
    ///
    /// Records into `cmd` and never submits (ADR 0002); a frame that uses the probe must come
    /// later in `cmd` or in a command buffer submitted after it. A frame prepared before the
    /// call is gone: `prepare` again. Each call draws the sun's shadow map once more, as the
    /// next frame from another eye does. Fails with [`RENDER3D_PROBE_SIZE`] for another size,
    /// else as `prepare` and `record`; the pictures taken before stay in use then.
    pub fn take_probe(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        size: u32,
    ) -> Result<(), Diagnostic> {
        if !size.is_power_of_two() || size > MAX_SIZE {
            return Err(Diagnostic::error(
                RENDER3D_PROBE_SIZE,
                format!(
                    "a probe picture is a power of two up to {MAX_SIZE} texels a side, not {size}"
                ),
            ));
        }
        if self.probe.as_ref().is_none_or(|maps| maps.size != size) {
            // the old pictures go before the new ones come
            self.probe = None;
            self.probe = Some(Box::new(ProbeMaps::new(self.gpu, &self.shaders, size)?));
        }
        // out of the renderer while the pictures are drawn: they are frames without a probe
        let mut maps = self.probe.take().ok_or_else(|| not_prepared("the probe"))?;
        std::mem::swap(&mut self.depth, &mut maps.depth);
        let taken = self.record_probe(cmd, frame, &maps);
        std::mem::swap(&mut self.depth, &mut maps.depth);
        self.target = None;
        if taken.is_ok() {
            maps.at = Some(frame.view.eye);
        }
        self.probe = Some(maps);
        taken
    }

    fn record_probe(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        maps: &ProbeMaps<'d>,
    ) -> Result<(), Diagnostic> {
        let size = maps.size;
        let o = frame.options;
        let options = Options3d {
            quantize: false,
            outlines: None,
            ambient_occlusion: None,
            mist: None,
            exposure: None,
            focus: None,
            reflections: false,
            inspect: None,
            look: Look {
                grade: None,
                ..o.look
            },
            ..o
        };
        let target = maps.face.texture_ref();
        for face in 0..FACES.len() {
            let shot = Frame3d {
                view: face_view(frame.view.eye, frame.view.near, face, size),
                options,
                ..*frame
            };
            self.prepare(&shot, target)?;
            self.record(cmd, target)?;
            cmd.copy_pass()?.copy_texture_region(
                target,
                [0, 0],
                maps.strip.texture_ref(),
                [face as u32 * size, 0],
                [size, size],
                // the first copy starts a new strip
                face == 0,
            )?;
        }
        // `Size` of scene3d_probe.comp.hlsl: picture size and levels
        let uniform = [size, size.trailing_zeros() + 1, 0, 0];
        maps.kernel.run(
            cmd,
            ComputeInput::Sampled(
                maps.strip.texture_ref(),
                maps.samplers.sampler(Filter::Linear),
            ),
            maps.table.buffer(),
            bytemuck::bytes_of(&uniform),
            entries(size).div_ceil(64),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_views_look_along_the_axes_as_a_camera() {
        let eye = Vec3::new(1.0, 2.0, 3.0);
        for face in 0..6 {
            let v = face_view(eye, 0.1, face, 64);
            let mut axis = [0.0; 3];
            axis[face / 2] = if face % 2 == 0 { 1.0 } else { -1.0 };
            assert_eq!([v.forward.x, v.forward.y, v.forward.z], axis, "{face}");
            // a camera's up is right x forward (`View::new`)
            let up = v.right.cross(v.forward);
            assert_eq!([up.x, up.y, up.z], [v.up.x, v.up.y, v.up.z], "{face}");
            assert_eq!(v.flat_right.y, 0.0, "{face}");
            // the pixel centres at the edges are half a pixel short of a quarter turn
            let edge = v.ray(0, 32);
            let side = edge.dot(v.right) / edge.dot(v.forward);
            assert!((side + 63.0 / 64.0).abs() < 1e-6, "{face}: {side}");
            assert_eq!(v.to_view(eye + v.forward).z, 1.0, "{face}");
        }
        // as a level camera looking along -z
        let cam = knorke_scene3d::camera::Camera {
            position: eye,
            fov_y: 90.0,
            ..Default::default()
        };
        let (a, b) = (
            View::new(&cam, 64, 64, 0.0),
            face_view(eye, cam.near, 5, 64),
        );
        for (x, y) in [(a.forward, b.forward), (a.right, b.right), (a.up, b.up)] {
            assert!((x - y).length() < 1e-6);
        }
        assert!((a.focal - b.focal).abs() < 1e-4 && (a.tan_l - b.tan_l).abs() < 1e-5);
    }

    #[test]
    fn the_table_holds_every_halved_size_and_the_sides() {
        assert_eq!(entries(1), 6 + 6);
        assert_eq!(entries(4), 6 * (16 + 4 + 1) + 6);
        // the largest size fits one compute pass
        assert!(entries(MAX_SIZE).div_ceil(64) <= 65535);
    }
}
