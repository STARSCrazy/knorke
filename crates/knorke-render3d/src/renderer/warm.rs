//! The pipelines of a frame before there is one (Unreal: PSO precaching). The first time on a
//! machine a driver can take a second or more for each, so what builds them on first sight
//! stutters. SDL offers no cache to save; the driver keeps its own on the disk.
use super::*;
use knorke_gpu::{Compute64, PIPELINE_LIMIT};
use knorke_scene3d::Stain;
use knorke_scene3d::camera::Camera;

/// The compute programs of poses, hair, probe and virtual geometry.
const KERNELS: &[&str] = &[
    "scene3d_skin.comp",
    "scene3d_hair.comp",
    "scene3d_probe.comp",
    "scene3d_picture.comp",
    #[cfg(feature = "virtual-geometry")]
    "scene3d_select.comp",
    #[cfg(feature = "virtual-geometry")]
    "scene3d_occluded.comp",
    #[cfg(feature = "virtual-geometry")]
    "scene3d_depth_tiles.comp",
    #[cfg(feature = "virtual-geometry")]
    "scene3d_depth_reduce.comp",
    #[cfg(feature = "virtual-geometry")]
    "scene3d_depth_select.comp",
];

impl<'d> Renderer3d<'d> {
    /// How many pipelines, graphics and compute, the renderer has built.
    pub fn pipelines(&self) -> usize {
        self.pipelines.len() + self.shaders.kernel_count()
    }

    /// Builds up to `many` of the pipelines that frames with `options` need on a target of
    /// `format`, whatever their scene draws, and the probe's pictures with them; true once all
    /// are there. A loading screen calls it with a few until then; `usize::MAX` builds all.
    /// After it no frame with these options builds one, but for the host's own effects and a colour
    /// table.
    ///
    /// Options that are switched on later need theirs too: warm the renderer for the fullest
    /// picture, then for others only if they draw into another format (`quantize` counts as having a
    /// palette, and [`MeshDraw::bend`] as having a `flare`). Nothing of a frame drawn before is lost.
    pub fn warm(
        &mut self,
        options: &Options3d,
        format: SDL_GPUTextureFormat,
        many: usize,
    ) -> Result<bool, Diagnostic> {
        let limit = self.pipelines().saturating_add(many);
        for name in KERNELS {
            if self.pipelines() >= limit {
                return Ok(false);
            }
            Compute64::new(&self.shaders, name)?;
        }
        // An empty frame builds what any would, so this knows no list that could grow old. It is
        // drawn by another renderer: this one would take the scene's things for gone.
        let mut blank = Self::new(self.gpu, self.shaders.packs().clone())?;
        blank.trade_pipelines(self);
        blank
            .pipelines
            .limit(limit.saturating_sub(blank.shaders.kernel_count()));
        let prepared = blank.prepare_blank(options, format);
        blank.pipelines.limit(usize::MAX);
        blank.trade_pipelines(self);
        match prepared {
            Err(e) if e.code == PIPELINE_LIMIT => Ok(false),
            other => other.map(|()| true),
        }
    }

    fn trade_pipelines(&mut self, other: &mut Self) {
        // a pipeline cache knows its shaders by their place in the library
        std::mem::swap(&mut self.shaders, &mut other.shaders);
        std::mem::swap(&mut self.pipelines, &mut other.pipelines);
    }

    /// What a frame builds only once its scene holds a crowd, a mixed texture, a swarm, a ribbon, a bank
    /// of fog, glass that bends or something for [`RICH`] or [`PHOTOS`].
    fn prepare_rare(&mut self) -> Result<(), Diagnostic> {
        let (crowd, layered) = if self.surfaces {
            (CROWD + CROWD_NORMALS, LAYERED + LAYERED_NORMALS)
        } else {
            (CROWD, LAYERED)
        };
        let flights = SWARM..SWARM + 4;
        let scenic = (crowd..crowd + CROWD_NORMALS).chain(layered..layered + LAYERED_NORMALS);
        let scenic = scenic.chain(flights).map(|p| (p, self.scene_format));
        let others = [
            (SHADOW_CROWD, SHADOW_FORMAT),
            (FOGS, PICTURE_FORMAT),
            (SMOOTH_LAY, self.scene_format),
            (DEPTH_COPY, swarm::COPY_FORMAT),
            (MIRROR, PICTURE_FORMAT),
            (BEND, PICTURE_FORMAT),
            (BEND + 1, PICTURE_FORMAT),
        ];
        let last = if self.surfaces { LOOK } else { NORMALS };
        let more = (0..last).map(|p| (p, self.scene_format));
        let more = more
            .chain([(MIST, PICTURE_FORMAT)])
            .chain(scenic.clone())
            .chain([others[1]]);
        let more = more.filter(|&(p, _)| rich(PROGRAMS[p].fragment).is_some());
        let more = more.map(|(p, format)| (RICH + p, format));
        let photos = more.clone().filter(|_| self.photos.is_some());
        let more = more.chain(photos.map(|(p, format)| (PHOTOS - RICH + p, format)));
        for (program, format) in scenic.chain(others).chain(more) {
            self.pipelines.get(&mut self.shaders, program, format)?;
        }
        Ok(())
    }

    fn prepare_blank(
        &mut self,
        options: &Options3d,
        format: SDL_GPUTextureFormat,
    ) -> Result<(), Diagnostic> {
        let mut scene = Scene3d::new();
        scene.stains.push(Stain {
            radius: 1.0,
            ..Stain::default()
        });
        let list = DrawList::new();
        let palette = Palette::new(&[0; 3]).filter(|_| options.quantize);
        let mut prepare = |options, format| {
            let usage = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET;
            let target = Texture::new(self.gpu, TextureDesc::new(1, 1, format, usage))?;
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&Camera::default(), 1, 1, 0.0),
                time: 0.0,
                options,
                palette: palette.as_ref(),
            };
            self.prepare(&frame, target.texture_ref())?;
            if options.levels() > 0 {
                self.prepare_kept()?;
            }
            self.prepare_rare()
        };
        prepare(*options, format)?;
        if options.probe.is_some() {
            prepare(options.bare(), PICTURE_FORMAT)?;
        }
        Ok(())
    }
}
