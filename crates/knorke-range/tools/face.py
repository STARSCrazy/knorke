"""Gives a figure with the MakeHuman body a face that moves.

    python face.py <figure.glb> <base.obj> <folder with *.target> <out.glb>

Adds to the figure (needs numpy and scipy):
- the shapes of the `.target` files as sparse morph targets of the body, carried over by the
  texture coordinates, which every refinement of the MakeHuman body keeps;
- teeth and tongue as the part `Mund`, with the same shapes;
- a round iris and pupil as a texture of the eyes;
- the joints `eye_l` and `eye_r` in the middle of the eyeballs, which the part `Augen` hangs on.

base.obj: github.com/makehumancommunity/makehuman, data/3dobjs (CC0).
Targets: static.makehumancommunity.org, asset packs faceunits01 and visemes02 (CC0).
"""

import json
import struct
import sys
import zlib
from pathlib import Path

import numpy as np
from scipy.interpolate import RBFInterpolator

BODY, EYES, MOUTH = "Koerper", "Augen", "Mund"
SMALLEST = 2e-5  # metres; a point that moves less stays out of a shape
FLOAT, U16, U32 = 5126, 5123, 5125
WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
KIND = {FLOAT: "<f4", U16: "<u2", U32: "<u4", 5121: "u1"}


class Glb:
    def __init__(self, path):
        data = Path(path).read_bytes()
        size = struct.unpack_from("<I", data, 12)[0]
        self.j = json.loads(data[20 : 20 + size])
        self.bin = bytearray(data[28 + size :])

    def read(self, i):
        a = self.j["accessors"][i]
        v = self.j["bufferViews"][a["bufferView"]]
        kind, width = np.dtype(KIND[a["componentType"]]), WIDTH[a["type"]]
        assert v.get("byteStride", width * kind.itemsize) == width * kind.itemsize
        at = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(bytes(self.bin), kind, a["count"] * width, at).reshape(-1, width)

    def view(self, array):
        self.bin += bytes(-len(self.bin) % 4)
        data = array.tobytes()
        self.j["bufferViews"].append({"buffer": 0, "byteOffset": len(self.bin), "byteLength": len(data)})
        self.bin += data
        return len(self.j["bufferViews"]) - 1

    def accessor(self, **a):
        self.j["accessors"].append(a)
        return len(self.j["accessors"]) - 1

    def write(self, array, kind, comp):
        array = np.ascontiguousarray(array, KIND[comp])
        extra = {"min": array.min(0).tolist(), "max": array.max(0).tolist()} if kind == "VEC3" else {}
        return self.accessor(bufferView=self.view(array), componentType=comp, count=len(array), type=kind, **extra)

    def shape(self, delta):
        """A morph target: only the points that move."""
        ids = np.flatnonzero(np.linalg.norm(delta, axis=1) > SMALLEST)
        a = {"componentType": FLOAT, "count": len(delta), "type": "VEC3"}
        if len(ids):
            a["sparse"] = {
                "count": len(ids),
                "indices": {"bufferView": self.view(ids.astype("<u4")), "componentType": U32},
                "values": {"bufferView": self.view(delta[ids].astype("<f4"))},
            }
        return self.accessor(**a)

    def save(self, path):
        self.bin += bytes(-len(self.bin) % 4)
        self.j["buffers"][0]["byteLength"] = len(self.bin)
        text = json.dumps(self.j, separators=(",", ":"), ensure_ascii=False).encode()
        text += b" " * (-len(text) % 4)
        total = 28 + len(text) + len(self.bin)
        head = struct.pack("<4sII", b"glTF", 2, total) + struct.pack("<I4s", len(text), b"JSON")
        Path(path).write_bytes(head + text + struct.pack("<I4s", len(self.bin), b"BIN\0") + self.bin)


def read_obj(path):
    points, uvs, faces, group = [], [], {}, ""
    for line in open(path, encoding="utf8"):
        w = line.split()
        if not w:
            continue
        if w[0] == "v":
            points.append([float(x) for x in w[1:4]])
        elif w[0] == "vt":
            uvs.append([float(w[1]), 1 - float(w[2])])
        elif w[0] == "g":
            group = w[1]
        elif w[0] == "f":
            f = [tuple(int(x or 0) - 1 for x in c.split("/")[:2]) for c in w[1:]]
            faces.setdefault(group, []).extend([f[0], f[i], f[i + 1]] for i in range(1, len(f) - 1))
    return np.array(points), np.array(uvs), {g: np.array(f) for g, f in faces.items()}


def read_shapes(folder, count):
    shapes = {}
    for path in sorted(Path(folder).rglob("*.target")):
        delta = np.zeros((count, 3))
        for line in open(path, encoding="utf8"):
            w = line.split()
            if len(w) == 4 and w[0] != "#":
                delta[int(w[0])] = [float(x) for x in w[1:]]
        shapes[path.stem] = delta
    return shapes


def carry(uv, base_uv, triangles, moved):
    """For each point of the figure the three base points around it and their shares."""
    ids, share = np.zeros((len(uv), 3), int), np.zeros((len(uv), 3))
    near = triangles[moved[triangles[:, :, 0]].any(1)]
    a, b, c = (base_uv[near[:, k, 1]] for k in range(3))
    area = (b[:, 0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (c[:, 0] - a[:, 0])
    ok = np.abs(area) > 1e-14
    near, a, b, c, area = near[ok], a[ok], b[ok], c[ok], area[ok]
    low, high = np.minimum(np.minimum(a, b), c) - 1e-5, np.maximum(np.maximum(a, b), c) + 1e-5
    for i, p in enumerate(uv):
        k = np.flatnonzero((p >= low).all(1) & (p <= high).all(1))
        if not len(k):
            continue
        cross = lambda s, t: (s[k, 0] - p[0]) * (t[k, 1] - p[1]) - (s[k, 1] - p[1]) * (t[k, 0] - p[0])
        w = np.stack([cross(b, c), cross(c, a), cross(a, b)], 1) / area[k, None]
        best = w.min(1).argmax()
        if w[best].min() > -0.02:
            ids[i], share[i] = near[k[best], :, 0], w[best]
    return ids, share


def inside(mouth, skin):
    """Shrinks the teeth until they lie behind the skin; faces differ in how flat they are."""
    middle = np.array([0, mouth[:, 1].mean(), mouth[:, 2].min()])
    front = skin[skin[:, 2] > mouth[:, 2].min() - 0.02]
    for size in np.arange(1, 0.6, -0.02):
        small = middle + (mouth - middle) * size
        deep = [
            front[np.hypot(front[:, 0] - x, front[:, 1] - y) < 0.006][:, 2].max(initial=-1) - z
            for x, y, z in small
        ]
        if min(deep) > 0.004:
            print(f"teeth at {size:.2f} of their size, {min(deep) * 1000:.1f} mm below the skin")
            return small
    raise SystemExit("the teeth do not fit into the mouth")


def iris(size=256, color=(0.36, 0.21, 0.10)):
    """The eyeball from the front as sRGB bytes."""
    y, x = (np.mgrid[:size, :size] + 0.5) / size * 2 - 1
    r, angle = np.hypot(x, y), np.arctan2(y, x)
    step = lambda low, high: np.clip((r - low) / (high - low), 0, 1)[..., None]
    streaks = 1 + 0.22 * np.sin(angle * 23 + 3 * np.sin(angle * 5)) + 0.12 * np.sin(angle * 57)
    inner = np.array(color) * streaks[..., None] * (1.5 - 1.3 * step(0.2, 0.46))
    white = np.array([0.90, 0.87, 0.84]) - np.array([0.05, 0.22, 0.24]) * step(0.6, 1.0)
    out = np.where(r[..., None] < 0.17, 0, inner)
    out = out + (inner - out) * step(0.155, 0.185)
    out = out + (white - out) * step(0.43, 0.49)
    glint = np.clip((0.075 - np.hypot(x + 0.13, y + 0.16)) / 0.03, 0, 1)[..., None]
    return (np.clip(out + (1 - out) * glint, 0, 1) * 255).round().astype("u1")


def png(rgb):
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    head = struct.pack(">IIBBBBB", rgb.shape[1], rgb.shape[0], 8, 2, 0, 0, 0)
    rows = b"".join(b"\0" + row.tobytes() for row in rgb)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def main(figure, base, targets, out):
    g = Glb(figure)
    points, base_uv, faces = read_obj(base)
    shapes = read_shapes(targets, len(points))
    moved = np.any([np.abs(d).max(1) > 0 for d in shapes.values()], axis=0)
    meshes = {n["name"]: g.j["meshes"][n["mesh"]] for n in g.j["nodes"] if "mesh" in n}
    body = meshes[BODY]["primitives"][0]
    at = g.read(body["attributes"]["POSITION"]).astype(float)
    ids, share = carry(g.read(body["attributes"]["TEXCOORD_0"]).astype(float), base_uv, faces["body"], moved)
    found = share.any(1)
    was = np.einsum("ij,ijk->ik", share, points[ids])

    # How the base lies in the figure: turned, resized, and here and there a little different.
    a, b = was[found], at[found]
    ca, cb = a.mean(0), b.mean(0)
    u, s, vt = np.linalg.svd((a - ca).T @ (b - cb))
    turn = u @ vt * (s.sum() / ((a - ca) ** 2).sum())
    print(f"{found.sum()} points carried over, size {np.cbrt(np.linalg.det(turn)):.4f}")

    names = list(shapes)
    body["targets"] = [
        {"POSITION": g.shape(np.einsum("ij,ijk->ik", share, shapes[n][ids]) @ turn)} for n in names
    ]
    meshes[BODY]["extras"] = {**meshes[BODY].get("extras", {}), "targetNames": names}

    # Teeth and tongue follow the mouth around them.
    tris = np.concatenate([faces[f"helper-{n}"] for n in ("upper-teeth", "lower-teeth", "tongue")])[:, :, 0]
    own, tris = np.unique(tris, return_inverse=True)
    tris = tris.reshape(-1, 3)
    mouth = points[own]
    gap = np.linalg.norm(a - mouth.mean(0), axis=1)
    _, first = np.unique(a.round(4), axis=0, return_index=True)
    close = first[np.argsort(gap[first])[:500]]
    warp = RBFInterpolator(a[close], b[close] - (a[close] - ca) @ turn - cb, smoothing=1e-3)
    mouth = inside((mouth - ca) @ turn + cb + warp(mouth), at)
    normal = np.zeros_like(mouth)
    p, q, r = (mouth[tris[:, k]] for k in range(3))
    for k in range(3):
        np.add.at(normal, tris[:, k], np.cross(q - p, r - p))
    normal /= np.maximum(np.linalg.norm(normal, axis=1, keepdims=True), 1e-12)
    tongue = np.isin(own, faces["helper-tongue"][:, :, 0])
    color = np.where(tongue[:, None], [0.42, 0.10, 0.09, 1], [0.72, 0.68, 0.58, 1])

    skin = g.j["skins"][0]
    nodes, joints = g.j["nodes"], skin["joints"]
    head = next(i for i, n in enumerate(joints) if nodes[n]["name"] == "head")
    rigid = np.zeros((len(mouth), 4), int)
    rigid[:, 0] = head
    primitive = {
        "attributes": {
            "POSITION": g.write(mouth, "VEC3", FLOAT),
            "NORMAL": g.write(normal, "VEC3", FLOAT),
            "COLOR_0": g.write(color, "VEC4", FLOAT),
            "JOINTS_0": g.write(rigid, "VEC4", U16),
            "WEIGHTS_0": g.write(np.eye(4)[np.zeros(len(mouth), int)], "VEC4", FLOAT),
        },
        "indices": g.write(tris.reshape(-1, 1), "SCALAR", U32),
        "material": meshes[EYES]["primitives"][0].get("material"),
        "targets": [{"POSITION": g.shape(shapes[n][own] @ turn)} for n in names],
    }
    if primitive["material"] is None:
        del primitive["material"]
    g.j["meshes"].append({"name": MOUTH, "primitives": [primitive], "extras": {"targetNames": names}})
    beside = next(i for i, n in enumerate(nodes) if n.get("name") == EYES)
    nodes.append({"name": MOUTH, "mesh": len(g.j["meshes"]) - 1, "skin": 0})
    for owner in [*g.j["scenes"], *nodes]:
        for key in ("nodes", "children"):
            if beside in owner.get(key, []):
                owner[key].append(len(nodes) - 1)

    # The eyeballs turn about their middle.
    eyes = meshes[EYES]["primitives"][0]
    eye_at = g.read(eyes["attributes"]["POSITION"]).astype(float)
    bind = g.read(skin["inverseBindMatrices"]).reshape(-1, 4, 4)  # rows are glTF's columns
    uv = np.zeros((len(eye_at), 2))
    binds, hang = list(bind), np.zeros((len(eye_at), 4), int)
    for name, side in (("eye_l", eye_at[:, 0] > 0), ("eye_r", eye_at[:, 0] <= 0)):
        ball = eye_at[side]
        middle = (ball.min(0) + ball.max(0)) / 2
        radius = (ball.max(0) - ball.min(0)).max() / 2
        uv[side] = 0.5 + (ball - middle)[:, :2] * [0.5, -0.5] / radius
        local = np.append(middle, 1) @ bind[head]
        print(name, "at", middle.round(4), "radius", ((ball.max(0) - ball.min(0)) / 2).round(4))
        nodes.append({"name": name, "translation": local[:3].tolist()})
        nodes[joints[head]].setdefault("children", []).append(len(nodes) - 1)
        joints.append(len(nodes) - 1)
        back = np.eye(4)
        back[3, :3] = -local[:3]
        binds.append(bind[head] @ back)
        hang[side, 0] = len(joints) - 1
    skin["inverseBindMatrices"] = g.write(np.array(binds).reshape(-1, 16), "MAT4", FLOAT)
    eyes["attributes"]["JOINTS_0"] = g.write(hang, "VEC4", U16)
    eyes["attributes"]["WEIGHTS_0"] = g.write(np.eye(4)[np.zeros(len(hang), int)], "VEC4", FLOAT)
    for key in ("images", "textures", "materials"):
        g.j.setdefault(key, [])
    g.j["images"].append({"mimeType": "image/png", "bufferView": g.view(np.frombuffer(png(iris()), "u1"))})
    g.j["textures"].append({"source": len(g.j["images"]) - 1})
    g.j["materials"].append(
        {"name": EYES, "pbrMetallicRoughness": {"baseColorTexture": {"index": len(g.j["textures"]) - 1}}}
    )
    eyes["material"] = len(g.j["materials"]) - 1
    del eyes["attributes"]["COLOR_0"]
    eyes["attributes"]["TEXCOORD_0"] = g.write(uv, "VEC2", FLOAT)
    note = "Gesichtsformen, Zähne, Zunge: MakeHuman faceunits01/visemes02 (Mika Suominen) und base.obj (CC0 1.0)."
    g.j["asset"]["copyright"] = f"{g.j['asset'].get('copyright', '')} {note}".strip()
    g.save(out)
    print(f"{len(names)} shapes, {Path(out).stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main(*sys.argv[1:])
