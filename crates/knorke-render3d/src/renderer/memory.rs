//! What the renderer holds on the GPU (Unreal: Render Resource Viewer), read off its fields at the
//! call: who adds a map or a buffer to a module lists it in the module's `memory`.
use super::*;
use knorke_gpu::Storage;

/// A texture or buffer of the renderer ([`Renderer3d::memory`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory3d {
    /// What it is for; the chunks of a grid and the meshes of a scene share theirs.
    pub name: &'static str,
    /// Size and format of a texture, `None` for a buffer.
    pub texture: Option<TextureDesc>,
    /// Bytes on the GPU, texels tightly packed: the driver rounds up, and SDL keeps a copy
    /// per frame in flight of what the host writes every frame.
    pub bytes: u64,
    /// Bytes of the transfer buffer it is filled from, in the computer's memory.
    pub staging: u64,
}

/// The list while the modules fill it.
#[derive(Default)]
pub(super) struct Held(Vec<Memory3d>);

impl Held {
    pub(super) fn texture<'t, 'd: 't>(
        &mut self,
        name: &'static str,
        texture: impl Into<Option<&'t Texture<'d>>>,
    ) {
        self.0.extend(texture.into().map(|t| Memory3d {
            name,
            texture: Some(t.desc()),
            bytes: t.desc().bytes(),
            staging: 0,
        }));
    }

    pub(super) fn storage(&mut self, name: &'static str, storage: &Storage<'_>) {
        self.0.push(Memory3d {
            name,
            texture: None,
            bytes: storage.buffer().size().into(),
            staging: 0,
        });
    }

    pub(super) fn buffer(&mut self, buffer: &Buffer<'_>) {
        self.upload(&buffer.upload);
    }

    pub(super) fn upload(&mut self, buffer: &UploadBuffer<'_>) {
        if buffer.capacity() > 0 {
            self.0.push(Memory3d {
                name: buffer.name(),
                texture: None,
                bytes: buffer.buffer_ref().map_or(0, |b| b.size().into()),
                staging: buffer.capacity().into(),
            });
        }
    }
}

impl Renderer3d<'_> {
    /// Every texture and buffer the renderer holds at the moment, the largest first. The target
    /// is the host's and not among them, nor is what the driver keeps for the pipelines.
    pub fn memory(&self) -> Vec<Memory3d> {
        let mut held = Held::default();
        for (name, map) in [
            ("depth", &self.depth),
            ("sun shadow map", &self.shadow_map),
            ("sun shadow depth", &self.shadow_depth),
            ("lamp shadow maps", &self.cube_map),
            ("lamp shadow depth", &self.cube_depth),
            ("picture before the look pass", &self.picture),
            ("surfaces", &self.surface),
            ("ambient occlusion", &self.ambient_map),
            ("contact shadows", &self.contact_map),
            ("mist", &self.mist_map),
            ("exposure", &self.meter),
            ("before the focus", &self.near_map),
            ("picture behind glass", &self.behind),
        ] {
            held.texture(name, map);
        }
        for (name, maps) in [
            ("finished picture between passes", &self.between),
            ("flare", &self.flare_maps),
        ] {
            maps.iter().for_each(|map| held.texture(name, map));
        }
        for buffer in [
            &self.texels,
            &self.infos,
            &self.srgb,
            &self.materials,
            &self.sprites,
            &self.backdrop,
            &self.particles,
            &self.casters,
            &self.palette,
            &self.capsules,
        ] {
            held.buffer(buffer);
        }
        let rare = self.lut.iter().chain(&self.many_rows);
        rare.for_each(|b| held.buffer(b));
        self.crowds.iter().for_each(|(_, c)| held.buffer(&c.places));
        for (_, g) in self.grids.iter() {
            let chunks = g.buffers.iter().chain(&g.shadow_buffers);
            chunks.for_each(|b| held.buffer(b));
        }
        for (_, m) in self.meshes.iter() {
            m.buffer.memory(&mut held);
            m.kept.memory(&mut held);
        }
        #[cfg(feature = "virtual-geometry")]
        {
            held.upload(&self.indices);
            self.streams.iter().for_each(|(_, s)| s.memory(&mut held));
            self.pyramid.iter().for_each(|p| p.memory(&mut held));
        }
        self.levels.memory(&mut held);
        self.skins.iter().for_each(|m| m.memory(&mut held));
        self.hair.iter().for_each(|m| m.memory(&mut held));
        self.probe.iter().for_each(|m| m.memory(&mut held));
        self.pictures.memory(&mut held);
        self.photos.iter().for_each(|m| m.memory(&mut held));
        self.bounce.iter().for_each(|m| m.memory(&mut held));
        self.air_maps.iter().for_each(|m| m.memory(&mut held));
        self.clouds.memory(&mut held);
        self.flights.iter().for_each(|m| m.memory(&mut held));
        self.sea_maps.iter().for_each(|m| m.memory(&mut held));
        self.mirror.iter().for_each(|m| m.memory(&mut held));
        self.stains.iter().for_each(|m| m.memory(&mut held));
        self.motion.memory(&mut held);
        self.temporal.iter().for_each(|m| m.memory(&mut held));
        held.0
            .sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(b.name)));
        held.0
    }
}
