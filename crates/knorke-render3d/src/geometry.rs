//! Offline virtual geometry and seekable, losslessly compressed triangle pages.
//! Tree nodes are in heap order. Every internal page replaces BOTH children.
//! Only the directory and root must be read when opening an asset.

use knorke_math::bytemuck;
use knorke_scene3d::{mesh::Mesh, sprite::Vertex};
use knorke_types::{Diagnostic, DiagnosticCode, StableHasher};
use meshoptimizer as opt;
use std::{
    collections::BTreeMap,
    hash::Hasher,
    io::{Read, Seek, SeekFrom},
};

/// Bad geometry, damaged page or unsupported on-disk version.
pub const INVALID: DiagnosticCode = DiagnosticCode::new("knorke.render3d.geometry.invalid");
/// Error accessing a page source.
pub const IO: DiagnosticCode = DiagnosticCode::new("knorke.render3d.geometry.io");
/// A node's full vertex count is limited even for an incompressible mesh.
const MAX_VERTICES: usize = 3 * 65536;
const LEAF: usize = 512;
const MAGIC: &[u8; 8] = b"KNVG0001";
const HEADER: usize = 20;
const ENTRY: usize = 44;
const MAX_NODES: usize = (1 << 21) - 1;
type Point = [f32; 5];
type Triangle = [Point; 3];

pub(crate) fn invalid(reason: &'static str) -> Diagnostic {
    Diagnostic::error(INVALID, reason)
}
fn io(e: std::io::Error) -> Diagnostic {
    Diagnostic::error(IO, e.to_string())
}
fn codec(_: opt::Error) -> Diagnostic {
    invalid("geometry codec failed")
}
fn sum(bytes: &[u8]) -> u64 {
    let mut h = StableHasher::default();
    h.write(bytes);
    h.finish()
}
fn valid(p: &Point) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() <= 1e12)
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Node {
    pub centre: [f32; 3],
    pub extent: [f32; 3],
    pub error: f32,
    pub vertices: usize,
    offset: u64,
    bytes: usize,
    hash: u64,
}

fn bounds(tris: &[Triangle]) -> Node {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let centre = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5);
    let extent = std::array::from_fn(|k| (centre[k] - lo[k]).max(hi[k] - centre[k]).next_up());
    Node {
        centre,
        extent,
        ..Default::default()
    }
}

fn simplify(tris: &[Triangle]) -> Result<(Vec<Triangle>, f32), Diagnostic> {
    let mut unique = BTreeMap::new();
    let mut verts = Vec::new();
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for p in tris.iter().flatten() {
        let index = *unique
            .entry(p.map(|x| if x == 0.0 { 0 } else { x.to_bits() }))
            .or_insert_with(|| {
                verts.push(*p);
                (verts.len() - 1) as u32
            });
        indices.push(index);
    }
    let mut result = vec![0u32; indices.len()];
    let mut error = 0.;
    let flat = verts.as_flattened();
    // Lock open edges at every reduction, including all cuts against neighbouring
    // subtrees. An ancestor may simplify an internal seam only after joining both sides.
    let len = opt::simplify_with_attributes(
        &mut result,
        &indices,
        indices.len(),
        flat,
        verts.len(),
        20,
        &flat[3..],
        20,
        &[1., 1.],
        2,
        None,
        LEAF * 3,
        f32::MAX,
        opt::SIMPLIFY_LOCK_BORDER | opt::SIMPLIFY_ERROR_ABSOLUTE,
        Some(&mut error),
    )
    .map_err(codec)?;
    if len == 0 || len >= indices.len() {
        return Ok((tris.to_vec(), 0.));
    }
    let reduced = result[..len]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.map(|i| verts[i as usize]))
        .collect();
    Ok((reduced, error))
}

fn build(
    tris: &mut [Triangle],
    i: usize,
    nodes: &mut [Node],
    data: &mut Vec<u8>,
) -> Result<Vec<Triangle>, Diagnostic> {
    let mut n = bounds(tris);
    let left = 2 * i + 1;
    let page = if left < nodes.len() {
        let axis = (0..3)
            .max_by(|&a, &b| n.extent[a].total_cmp(&n.extent[b]))
            .unwrap_or(0);
        let mid = tris.len() / 2;
        let key = |t: &Triangle| t[0][axis] + t[1][axis] + t[2][axis];
        tris.select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
        let (a, b) = tris.split_at_mut(mid);
        let mut joined = build(a, left, nodes, data)?;
        joined.extend(build(b, left + 1, nodes, data)?);
        let (page, delta) = simplify(&joined)?;
        n.error = nodes[left].error.max(nodes[left + 1].error) + delta;
        if !n.error.is_finite() {
            return Err(invalid("non-finite simplification error"));
        }
        page
    } else {
        tris.to_vec()
    };
    n.vertices = page.len() * 3;
    if n.vertices > MAX_VERTICES {
        return Err(invalid(
            "unsimplifiable page: partition this model into smaller meshes",
        ));
    }
    let cap = opt::encode_vertex_buffer_bound(n.vertices, 20).map_err(codec)?;
    let start = data.len();
    data.resize(start + cap, 0);
    let raw: &[u8] = bytemuck::cast_slice(&page);
    n.bytes =
        opt::encode_vertex_buffer(&mut data[start..], cap, raw, n.vertices, 20).map_err(codec)?;
    data.truncate(start + n.bytes);
    n.offset = start as u64;
    n.hash = sum(&data[start..]);
    nodes[i] = n;
    Ok(page)
}

/// Cook a world-space triangle mesh at import time. The result can be written to a
/// file verbatim. No per-frame simplification or access to the source mesh is needed.
pub fn cook(mesh: &Mesh) -> Result<Vec<u8>, Diagnostic> {
    if !cfg!(target_endian = "little")
        || mesh.triangle_count() == 0
        || mesh.triangle_count() > LEAF * MAX_NODES.div_ceil(2)
    {
        return Err(invalid("unsupported mesh size or byte order"));
    }
    let mut tris: Vec<_> = mesh
        .vertices()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.map(|v| [v.x, v.y, v.z, v.u, v.v]))
        .collect();
    if !tris.iter().flatten().all(valid) {
        return Err(invalid("invalid vertex"));
    }
    let count = tris.len().div_ceil(LEAF).next_power_of_two() * 2 - 1;
    let mut nodes = vec![Node::default(); count];
    let mut data = vec![0; HEADER + count * ENTRY];
    build(&mut tris, 0, &mut nodes, &mut data)?;
    data[..8].copy_from_slice(MAGIC);
    data[8..12].copy_from_slice(&(count as u32).to_le_bytes());
    // Page offsets follow post-order, reconstructed from lengths at open time.
    for (n, row) in nodes
        .iter()
        .zip(data[HEADER..].as_chunks_mut::<ENTRY>().0.iter_mut())
    {
        let floats = [
            n.centre[0],
            n.centre[1],
            n.centre[2],
            n.extent[0],
            n.extent[1],
            n.extent[2],
            n.error,
        ];
        row[..28].copy_from_slice(bytemuck::cast_slice(&floats));
        row[28..32].copy_from_slice(&(n.vertices as u32).to_le_bytes());
        row[32..36].copy_from_slice(&(n.bytes as u32).to_le_bytes());
        row[36..44].copy_from_slice(&n.hash.to_le_bytes());
    }
    let checksum = sum(&data[HEADER..HEADER + count * ENTRY]);
    data[12..20].copy_from_slice(&checksum.to_le_bytes());
    Ok(data)
}

trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

/// A seekable model. Holds only its directory and reusable scratch for one decoded page.
pub struct Geometry {
    source: Box<dyn Source>,
    pub(crate) nodes: Vec<Node>,
    encoded: Vec<u8>,
    decoded: Vec<Point>,
    pub(crate) root: Mesh,
}

impl std::fmt::Debug for Geometry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Geometry")
            .field("pages", &self.nodes.len())
            .finish_non_exhaustive()
    }
}

fn offsets(nodes: &mut [Node], i: usize, next: &mut u64) {
    if i >= nodes.len() {
        return;
    }
    offsets(nodes, i * 2 + 1, next);
    offsets(nodes, i * 2 + 2, next);
    nodes[i].offset = *next;
    *next += nodes[i].bytes as u64;
}

impl Geometry {
    /// Read and validate metadata and the always-resident root, leaving details on disk.
    pub fn open(mut source: impl Read + Seek + Send + 'static) -> Result<Self, Diagnostic> {
        let size = source.seek(SeekFrom::End(0)).map_err(io)?;
        source.rewind().map_err(io)?;
        let mut h = [0; HEADER];
        source.read_exact(&mut h).map_err(io)?;
        let count = u32::from_le_bytes(h[8..12].try_into().unwrap()) as usize;
        if !cfg!(target_endian = "little")
            || &h[..8] != MAGIC
            || count == 0
            || count > MAX_NODES
            || !(count + 1).is_power_of_two()
            || (HEADER + ENTRY * count) as u64 > size
        {
            return Err(invalid("invalid geometry header"));
        }
        let mut rows = vec![0; count * ENTRY];
        source.read_exact(&mut rows).map_err(io)?;
        if sum(&rows).to_le_bytes() != h[12..20] {
            return Err(invalid("damaged directory"));
        }
        let mut nodes = Vec::with_capacity(count);
        let (mut max_bytes, mut max_vertices) = (0, 0);
        for row in rows.as_chunks::<ENTRY>().0.iter() {
            let word = |i: usize| u32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap());
            let centre = std::array::from_fn(|k| f32::from_bits(word(k)));
            let extent = std::array::from_fn(|k| f32::from_bits(word(k + 3)));
            let error = f32::from_bits(word(6));
            let vertices = word(7) as usize;
            let bytes = word(8) as usize;
            if !centre.iter().all(|v| v.is_finite())
                || !extent
                    .iter()
                    .chain([&error])
                    .all(|v| v.is_finite() && *v >= 0.)
                || vertices == 0
                || vertices > MAX_VERTICES
                || !vertices.is_multiple_of(3)
                || bytes == 0
                || bytes > opt::encode_vertex_buffer_bound(vertices, 20).map_err(codec)?
            {
                return Err(invalid("invalid node"));
            }
            let hash = u64::from_le_bytes(row[36..44].try_into().unwrap());
            nodes.push(Node {
                centre,
                extent,
                error,
                vertices,
                bytes,
                hash,
                offset: 0,
            });
            max_bytes = max_bytes.max(bytes);
            max_vertices = max_vertices.max(vertices);
        }
        let mut end = (HEADER + rows.len()) as u64;
        offsets(&mut nodes, 0, &mut end);
        if end != size {
            return Err(invalid("wrong geometry length"));
        }
        let mut model = Self {
            source: Box::new(source),
            nodes,
            encoded: vec![0; max_bytes],
            decoded: vec![[0.; 5]; max_vertices],
            root: Mesh::default(),
        };
        let root: Vec<_> = model.read(0)?.iter().copied().map(vertex).collect();
        model.root = Mesh::new(&root);
        Ok(model)
    }
    /// A coarse complete mesh for the scene, CPU drawing and shadow maps.
    pub fn proxy(&self) -> &Mesh {
        &self.root
    }
    /// Total number of independently compressed pages.
    pub fn pages(&self) -> usize {
        self.nodes.len()
    }
    /// Device bytes of the largest page, including its face normals.
    pub fn page_bytes(&self) -> u32 {
        (self.decoded.len() * 32) as u32
    }
    pub(crate) fn read(&mut self, i: usize) -> Result<&[Point], Diagnostic> {
        let n = self.nodes[i];
        self.source.seek(SeekFrom::Start(n.offset)).map_err(io)?;
        let bytes = &mut self.encoded[..n.bytes];
        self.source.read_exact(bytes).map_err(io)?;
        if sum(bytes) != n.hash {
            return Err(invalid("damaged geometry page"));
        }
        let out = &mut self.decoded[..n.vertices];
        opt::decode_vertex_buffer(
            bytemuck::cast_slice_mut(out),
            n.vertices,
            20,
            bytes,
            n.bytes,
        )
        .map_err(codec)?;
        if !out.iter().all(valid) {
            return Err(invalid("invalid decoded vertex"));
        }
        Ok(out)
    }
}
pub(crate) fn vertex([x, y, z, u, v]: Point) -> Vertex {
    Vertex { x, y, z, u, v }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn surface() -> Mesh {
        let p = |x: usize, y: usize| {
            vertex([
                x as f32,
                y as f32,
                ((x + y) as f32 * 0.2).sin(),
                x as f32 / 64.,
                y as f32 / 64.,
            ])
        };
        let mut v = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                let (a, b, c, d) = (p(x, y), p(x + 1, y), p(x + 1, y + 1), p(x, y + 1));
                v.extend([a, b, c, a, c, d]);
            }
        }
        Mesh::new(&v)
    }

    #[test]
    fn hierarchy_roundtrip_and_corruption() {
        let mesh = surface();
        let mut bytes = cook(&mesh).unwrap();
        assert_eq!(bytes, cook(&mesh).unwrap());
        let mut g = Geometry::open(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(g.pages(), 31);
        assert!(g.proxy().triangle_count() < mesh.triangle_count() / 2);
        let mut source: Vec<_> = mesh
            .vertices()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|v| [v.x, v.y, v.z, v.u, v.v].map(f32::to_bits)))
            .collect();
        let mut decoded = Vec::new();
        for i in g.pages() / 2..g.pages() {
            decoded.extend(
                g.read(i)
                    .unwrap()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| t.map(|p| p.map(f32::to_bits))),
            );
        }
        source.sort_unstable();
        decoded.sort_unstable();
        assert_eq!(source, decoded);
        let detail = g.nodes[15].offset as usize;
        bytes[detail] ^= 1;
        let mut bad = Geometry::open(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(bad.read(15).unwrap_err().code, INVALID);
        bytes[HEADER] ^= 1;
        assert_eq!(
            Geometry::open(Cursor::new(bytes)).unwrap_err().code,
            INVALID
        );
        assert!(cook(&Mesh::default()).is_err());
        assert!(cook(&Mesh::new(&[vertex([f32::NAN; 5]); 3])).is_err());
    }
}
