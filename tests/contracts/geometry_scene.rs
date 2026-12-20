//! A lit relief wall shared by the GPU contract and benchmark.
#![allow(clippy::disallowed_methods)]
pub use knorke_gpu::test_support::on_each_backend;
use knorke_gpu::{
    CommandBuffer, DownloadBuffer, Gpu, Texture as Target, sys::gpu::*, test_support::texture,
};
pub use knorke_render::Scene3d;
use knorke_render::{
    Camera, DrawItem, DrawList, Mesh, MeshDraw, Texture, Vec3, Vertex, camera::View,
};
use knorke_render3d::{Frame3d, Options3d};
pub use knorke_render3d::{
    GeometryBudget, Renderer3d,
    geometry::{Geometry, cook},
};
use knorke_types::Handle;

pub fn wall(n: usize) -> Mesh {
    let p = |i: usize, j: usize| {
        let u = i as f32 / n as f32;
        let v = j as f32 / n as f32;
        let x = (u - 0.5) * 16.;
        let y = (v - 0.5) * 12.;
        let z = 0.07 * (x * 3.).sin() * (y * 2.).cos() + 0.014 * (x * 10.).sin() * (y * 12.).cos();
        Vertex { x, y, z, u, v }
    };
    let mut vertices = Vec::with_capacity(n * n * 6);
    for j in 0..n {
        for i in 0..n {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            vertices.extend([a, c, b, a, d, c]);
        }
    }
    Mesh::new(&vertices)
}

pub fn material(scene: &mut Scene3d) -> i32 {
    let pixels: Vec<_> = (0..128 * 128)
        .flat_map(|i| {
            let (x, y) = (i % 128, i / 128);
            if y % 8 == 0 || (x + 8 * (y / 8 % 2)) % 16 == 0 {
                [114, 105, 95, 255]
            } else {
                [191, 125, 81, 255]
            }
        })
        .collect();
    scene
        .textures
        .add(Texture::from_rgba(128, 128, &pixels).unwrap())
}
pub fn list(h: Handle<Mesh>, tex: i32) -> DrawList {
    let mut list = DrawList::new();
    list.push(DrawItem::Mesh(h, MeshDraw::new(tex, 1., false)));
    list
}
pub fn target(gpu: Gpu<'_>, w: u32, h: u32) -> Target<'_> {
    texture(
        gpu,
        (w, h),
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
        None,
    )
}
pub fn view(w: usize, h: usize, distance: f32, x: f32) -> View {
    View::new(
        &Camera {
            position: Vec3::new(x, 0., distance),
            ..Default::default()
        },
        w,
        h,
        0.,
    )
}
pub fn draw<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    target: &Target<'d>,
    scene: &Scene3d,
    list: &DrawList,
    view: View,
) {
    let frame = Frame3d {
        scene,
        list,
        view,
        time: 0.,
        options: Options3d {
            sun_dir: [0.6, 0., -0.8],
            sun_strength: 0.65,
            ..Default::default()
        },
        palette: None,
    };
    r.prepare(&frame, target.texture_ref()).unwrap();
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    r.record(&mut cmd, target.texture_ref()).unwrap();
    cmd.submit_and_wait().unwrap();
}
pub fn count(gpu: Gpu<'_>, r: &Renderer3d<'_>, id: Handle<Mesh>) -> usize {
    commands(gpu, r, id)
        .into_iter()
        .map(|n| n as usize / 3)
        .sum()
}
pub fn commands(gpu: Gpu<'_>, r: &Renderer3d<'_>, id: Handle<Mesh>) -> Vec<u32> {
    let (src, n) = r.geometry_commands(id).unwrap();
    let mut down = DownloadBuffer::new(gpu, n * 20).unwrap();
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    cmd.copy_pass()
        .unwrap()
        .download_buffer(src, &down, n * 20)
        .unwrap();
    cmd.submit_and_wait().unwrap();
    let mut data = vec![0; n as usize * 20];
    down.read(&mut data).unwrap();
    data.as_chunks::<20>()
        .0
        .iter()
        .map(|p| u32::from_le_bytes(p[..4].try_into().unwrap()))
        .collect()
}
