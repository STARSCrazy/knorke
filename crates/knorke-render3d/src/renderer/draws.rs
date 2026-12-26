//! Records the frame's draws ([`Draw`]) into a pass of the scene.

use super::*;

/// What the programs of the scene read in every draw of a frame.
pub(super) struct Shared<'a> {
    pub view: &'a [u8],
    pub light: &'a [u8],
    pub look: &'a [u8],
    pub materials: BufferRef<'a>,
    /// Texture infos, texels and the decode table, which every program reads, then for the lit
    /// ones the probe's table; without a probe any buffer does.
    pub lit: [BufferRef<'a>; 4],
    /// The sun's map and the cube atlas.
    pub shadows: [TextureRef<'a>; 2],
    /// Those and the last picture, which the opaque programs mirror; without one any texture
    /// does.
    pub opaque_maps: [TextureRef<'a>; 3],
}

impl<'a> Shared<'a> {
    fn unlit(&self) -> &[BufferRef<'a>] {
        &self.lit[..3]
    }
}

/// An opaque draw of vertices from a buffer.
struct Solid<'a> {
    program: ProgramIndex,
    vertex_buffers: &'a [BufferRef<'a>],
    params: &'a [u8],
}

impl<'d> Renderer3d<'d> {
    /// What the frame's draws share, once its maps are recorded.
    pub(super) fn shared(&self) -> Result<Shared<'_>, Diagnostic> {
        let srgb = self.srgb.buffer()?;
        let probe = self.probe.as_ref().and_then(|maps| maps.table());
        let shadows = [
            map_ref(&self.shadow_map, "the shadow map")?,
            map_ref(&self.cube_map, "the cube atlas")?,
        ];
        let mirror = self.mirror.as_ref().map(|m| m.picture());
        Ok(Shared {
            view: bytemuck::bytes_of(&self.view),
            light: bytemuck::cast_slice(&self.light[..]),
            look: bytemuck::cast_slice(&self.look[..]),
            materials: self.materials.buffer()?,
            lit: [
                self.infos.buffer()?,
                self.texels.buffer()?,
                srgb,
                probe.unwrap_or(srgb),
            ],
            shadows,
            opaque_maps: [shadows[0], shadows[1], mirror.unwrap_or(shadows[0])],
        })
    }

    fn scene_pipeline(
        &self,
        program: ProgramIndex,
    ) -> Result<knorke_gpu::PipelineRef<'_>, Diagnostic> {
        self.pipelines
            .pipeline(program, self.scene_format)
            .ok_or_else(|| not_prepared("a pipeline"))
    }

    /// The opaque `program`, with the outlines' second target if the frame has them.
    fn opaque_pipeline(
        &self,
        program: ProgramIndex,
    ) -> Result<knorke_gpu::PipelineRef<'_>, Diagnostic> {
        self.scene_pipeline(program + if self.outlines { NORMALS } else { 0 })
    }

    pub(super) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        shared: &Shared<'_>,
        draw: &Draw,
    ) -> Result<(), Diagnostic> {
        let solid = |pass: &mut RenderPass<'_>, program, buffer, vertices, params: &[f32]| {
            // only grids and sprites read the material table
            let buffers = [buffer, shared.materials];
            let used = if matches!(program, GRID | QUADS) {
                2
            } else {
                1
            };
            let solid = Solid {
                program,
                vertex_buffers: &buffers[..used],
                params: bytemuck::cast_slice(params),
            };
            self.bind_solid(pass, shared, &solid, shared.view)?;
            pass.draw(vertices, 1, 0, 0)
        };
        match *draw {
            Draw::Backdrop { ref params } => self.draw_backdrop(pass, shared, params),
            Draw::Particles { first, count } => self.draw_particles(pass, shared, first, count),
            Draw::Blend { .. } => self.draw_blend(pass, shared, draw),
            Draw::Grid {
                grid,
                chunk,
                vertices,
                ref params,
            } => {
                let g = self.grids.get(grid).ok_or_else(|| not_prepared("a grid"))?;
                let buffer = g.buffers[chunk as usize].buffer()?;
                solid(pass, GRID, buffer, vertices, params)
            }
            Draw::Sprites { quads, ref params } => {
                solid(pass, QUADS, self.sprites.buffer()?, quads * 6, params)
            }
            Draw::Hairs {
                mesh,
                vertices,
                ref params,
            } => {
                let hair = self.hair.as_ref().ok_or_else(|| not_prepared("hair"))?;
                solid(pass, HAIR, hair.points(mesh)?, vertices, params)
            }
            Draw::Mesh {
                mesh,
                vertices,
                ref params,
                cull,
                smooth,
            } => {
                let program = match (smooth, cull) {
                    (false, true) => MESH_CULL,
                    (false, false) => MESH,
                    (true, true) => SMOOTH_CULL,
                    (true, false) => SMOOTH,
                };
                #[cfg(feature = "virtual-geometry")]
                if let Some(stream) = self.streams.get(mesh) {
                    let solid = Solid {
                        program,
                        vertex_buffers: &[stream.pool.buffer()],
                        params: bytemuck::cast_slice(params),
                    };
                    return self.draw_stream(pass, shared, &solid, stream);
                }
                solid(pass, program, self.mesh_buffer(mesh)?, vertices, params)
            }
        }
    }

    fn mesh_buffer(&self, mesh: Handle<Mesh>) -> Result<BufferRef<'_>, Diagnostic> {
        let mesh = self.meshes.get(mesh);
        mesh.ok_or_else(|| not_prepared("a mesh"))?.buffer.buffer()
    }

    fn bind_solid(
        &self,
        pass: &mut RenderPass<'_>,
        shared: &Shared<'_>,
        solid: &Solid<'_>,
        view: &[u8],
    ) -> Result<(), Diagnostic> {
        pass.bind_program(
            self.opaque_pipeline(solid.program)?,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: solid.vertex_buffers,
                    uniforms: &[view, solid.params],
                    ..Default::default()
                },
                fragment: StageBindings {
                    storage_textures: &shared.opaque_maps,
                    storage_buffers: &shared.lit,
                    uniforms: &[bytemuck::bytes_of(&self.lod), shared.light, shared.look],
                    ..Default::default()
                },
            },
        )
    }

    /// Draws what the GPU picked of virtual geometry.
    #[cfg(feature = "virtual-geometry")]
    fn draw_stream(
        &self,
        pass: &mut RenderPass<'_>,
        shared: &Shared<'_>,
        solid: &Solid<'_>,
        stream: &stream::Stream<'_>,
    ) -> Result<(), Diagnostic> {
        let indices = self
            .indices
            .buffer_ref()
            .ok_or_else(|| not_prepared("geometry indices"))?;
        for batch in &stream.batches {
            // Mesh vertices stay local. Fragment lighting still uses the world camera.
            let mut local = self.view;
            local[0][0] -= batch.offset.x;
            local[0][1] -= batch.offset.y;
            local[0][2] -= batch.offset.z;
            let mut first = batch.first;
            let end = first + batch.count;
            while first < end {
                let mut next = end;
                if stream.fade {
                    let mask = |i: u32| stream::ranks(stream.records[i as usize][1][3]);
                    let (lo, hi) = mask(first);
                    if lo == hi {
                        first += 1;
                        continue;
                    }
                    next = first + 1;
                    while next < end {
                        let (a, b) = mask(next);
                        if a != b && (a, b) != (lo, hi) {
                            break;
                        }
                        next += 1;
                    }
                    local[5][2] = lo as f32;
                    local[5][3] = if (lo, hi) == (0, 16) { 0. } else { hi as f32 };
                }
                self.bind_solid(pass, shared, solid, bytemuck::bytes_of(&local))?;
                pass.draw_indexed_indirect_range(
                    indices,
                    stream.indirect.buffer(),
                    first,
                    next - first,
                )?;
                first = next;
            }
        }
        Ok(())
    }

    fn draw_backdrop(
        &self,
        pass: &mut RenderPass<'_>,
        shared: &Shared<'_>,
        params: &[[f32; 4]; 6],
    ) -> Result<(), Diagnostic> {
        let [infos, texels, srgb, _] = shared.lit;
        pass.bind_program(
            self.opaque_pipeline(BACKDROP)?,
            &Bindings {
                fragment: StageBindings {
                    storage_buffers: &[infos, texels, srgb, self.backdrop.buffer()?],
                    uniforms: &[bytemuck::cast_slice(params), shared.look],
                    ..Default::default()
                },
                ..Default::default()
            },
        )?;
        pass.draw(3, 1, 0, 0)
    }

    fn draw_particles(
        &self,
        pass: &mut RenderPass<'_>,
        shared: &Shared<'_>,
        first: u32,
        count: u32,
    ) -> Result<(), Diagnostic> {
        pass.bind_program(
            self.opaque_pipeline(PARTICLES)?,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: &[self.particles.buffer()?],
                    uniforms: &[shared.view, bytemuck::bytes_of(&[first, 0, 0, 0])],
                    ..Default::default()
                },
                fragment: StageBindings {
                    storage_buffers: shared.unlit(),
                    uniforms: &[shared.look],
                    ..Default::default()
                },
            },
        )?;
        pass.draw(count * 6, 1, 0, 0)
    }

    /// Draws a [`Draw::Blend`].
    fn draw_blend(
        &self,
        pass: &mut RenderPass<'_>,
        shared: &Shared<'_>,
        draw: &Draw,
    ) -> Result<(), Diagnostic> {
        let Draw::Blend {
            program,
            source,
            vertices,
            ref params,
            ref blend,
        } = *draw
        else {
            return Ok(());
        };
        let (buffer, used, params) = match source {
            Source::Quads => (self.sprites.buffer()?, 2, &params[..]),
            Source::Mesh(mesh) => (self.mesh_buffer(mesh)?, 1, &params[..4]),
            Source::Particles => (self.particles.buffer()?, 1, &params[..4]),
        };
        let surface: [[f32; 4]; 2] = [*blend, self.lod];
        let uniforms = [bytemuck::cast_slice(&surface), shared.light, shared.look];
        let fragment = match source {
            Source::Particles => StageBindings {
                storage_buffers: shared.unlit(),
                uniforms: &uniforms[2..],
                ..Default::default()
            },
            _ => StageBindings {
                storage_textures: &shared.shadows,
                storage_buffers: &shared.lit,
                uniforms: &uniforms,
                ..Default::default()
            },
        };
        pass.bind_program(
            self.scene_pipeline(program)?,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: &[buffer, shared.materials][..used],
                    uniforms: &[shared.view, bytemuck::cast_slice(params)],
                    ..Default::default()
                },
                fragment,
            },
        )?;
        pass.draw(vertices, 1, 0, 0)
    }
}
