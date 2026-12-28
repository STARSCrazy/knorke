"""Works out how the soft parts about the hips give way to a turned thigh, for `src/hips.rs`.

    python crates/knorke-figure/tools/hips.py <trousers.glb> crates/knorke-figure/assets/hips.bin

The mesh is tight trousers on a figure of the wardrobe (used: `kleidung/yogahose.glb`), so skin
without any detail. It is filled with a lattice. What lies in the pelvis and in the thigh bone
moves with those, all between them stays as rigid as possible (Sorkine and Alexa 2007) and does
not go through itself. What the skin does beyond its joints is kept for each way the left thigh
is turned, as a few moves of which all are mixed, and so is what is different when both thighs
are turned alike: between them one leaves the other no room. Needs numpy, scipy and numba; 12
threads take about an hour.
"""

import json
import os
import struct
import sys
from concurrent.futures import ProcessPoolExecutor

for name in ("OPENBLAS_NUM_THREADS", "OMP_NUM_THREADS"):
    os.environ.setdefault(name, "1")

import numba
import numpy as np
from scipy.sparse import csr_matrix, diags
from scipy.sparse.linalg import splu
from scipy.spatial import cKDTree
from scipy.spatial.transform import Rotation

# up ahead, out to the side, about itself; hips.rs stops at the ends
UP = np.radians([-60, -30, 0, 30, 60, 90, 120, 145, 170])
OUT = np.radians([-20, 10, 40, 65])
ABOUT = np.radians([-60, -25, 10, 45])
MOVES = 24
STEP = 0.012  # of the lattice; 0.010 looks the same
STEPS, ROUNDS, LAST = 10, 8, 30  # from rest to the pose, and rounds in each and at the end
TOUCH = 2.0  # how much what touches keeps apart
SPAN = 80  # rounds in which skin and cloth draw taut over a fold instead of falling into it
SHARE = 0.5  # of the way from what the joints do to the tissue: at 1 thighs ripple, at 0 groins tear open
EVEN = 10  # rounds along the skin: the lattice leaves faint stripes
REACH = np.linspace(0.08, 0.16, 4)  # so far up and down the leg goes what spans the hip


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


def load(path):
    data = open(path, "rb").read()
    size = struct.unpack("<I", data[12:16])[0]
    head, body = json.loads(data[20 : 20 + size]), data[28 + size :]

    def column(i):
        a = head["accessors"][i]
        view = head["bufferViews"][a["bufferView"]]
        kind = np.dtype({5126: "f4", 5123: "u2", 5121: "u1", 5125: "u4"}[a["componentType"]])
        wide = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}[a["type"]]
        start = view.get("byteOffset", 0) + a.get("byteOffset", 0)
        stride = view.get("byteStride", 0) or kind.itemsize * wide
        at = np.arange(a["count"])[:, None] * stride + np.arange(kind.itemsize * wide) + start
        return np.frombuffer(body, np.uint8)[at].copy().view(kind).reshape(a["count"], wide)

    skin = head["skins"][0]
    names = [head["nodes"][k]["name"] for k in skin["joints"]]
    binds = column(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
    joints = np.array([np.linalg.inv(m)[:3, 3] for m in binds])
    parts = (m["primitives"][0] for m in head["meshes"])
    part = next(p for p in parts if "JOINTS_0" in p["attributes"])
    of = part["attributes"]
    on = np.zeros((len(column(of["POSITION"])), len(names)))
    for j, w in zip(column(of["JOINTS_0"]).T, column(of["WEIGHTS_0"]).astype(float).T):
        np.add.at(on, (np.arange(len(on)), j), w)
    triangles = column(part["indices"]).reshape(-1, 3).astype(int)
    at, first, point = np.unique(
        np.round(column(of["POSITION"]).astype(float), 5), axis=0, return_index=True, return_inverse=True
    )
    on = on[first] / on[first].sum(1, keepdims=True)
    return dict(zip(names, range(99))), joints, at, on, point.ravel()[triangles]


@numba.njit(parallel=True)
def winding(points, a, b, c):
    """How often the surface goes around each point: about 1 inside, 0 outside."""
    out = np.zeros(len(points))
    for i in numba.prange(len(points)):
        total = 0.0
        for t in range(len(a)):
            u, v, w = a[t] - points[i], b[t] - points[i], c[t] - points[i]
            x, y, z = np.sqrt((u * u).sum()), np.sqrt((v * v).sum()), np.sqrt((w * w).sum())
            box = (
                u[0] * (v[1] * w[2] - v[2] * w[1])
                - u[1] * (v[0] * w[2] - v[2] * w[0])
                + u[2] * (v[0] * w[1] - v[1] * w[0])
            )
            flat = x * y * z + (u * v).sum() * z + (v * w).sum() * x + (w * u).sum() * y
            total += np.arctan2(box, flat)
        out[i] = total / (2 * np.pi)
    return out


def skinned(at, on, turns, moves):
    """Dual quaternions, as the renderer does it. Also gives the turn of each point."""
    dual = np.array([mul(np.append(t, 0), q) / 2 for q, t in zip(turns, moves)])
    most = turns[on.argmax(1)]
    sign = np.where(most @ turns.T < 0, -1, 1) * on
    turn, dual = sign @ turns, sign @ dual
    long = np.linalg.norm(turn, axis=1, keepdims=True)
    turn, dual = turn / long, dual / long
    v, w, dv, dw = turn[:, :3], turn[:, 3:], dual[:, :3], dual[:, 3:]
    return Rotation.from_quat(turn).apply(at) + 2 * (w * dv - dw * v + np.cross(v, dv)), turn


def mul(a, b):
    v = a[3] * b[:3] + b[3] * a[:3] + np.cross(a[:3], b[:3])
    return np.append(v, a[3] * b[3] - a[:3] @ b[:3])


class Tissue:
    def __init__(self, path):
        self.names, self.joints, self.at, self.on, self.triangles = load(path)
        names, joints = self.names, self.joints
        self.pelvis = names["pelvis"]
        self.thighs = {side: names[f"thigh_{side}"] for side in "lr"}
        self.knees = {side: names[f"calf_{side}"] for side in "lr"}
        self.height = joints[self.thighs["l"]][1]
        up = self.at[:, 1] - self.height
        self.region = np.where((up > -0.29) & (up < 0.17))[0]
        self.much = (smooth((up + 0.29) / 0.05) * (1 - smooth((up - 0.12) / 0.05)))[self.region]
        self.surface()
        self.muscles()
        self.fill()

    def surface(self):
        n = len(self.region)
        new = np.full(len(self.at), -1)
        new[self.region] = np.arange(n)
        triangles = new[self.triangles]
        self.faces = triangles[(triangles >= 0).all(1)]
        skin = self.at[self.region]
        edges = np.unique(np.sort(self.faces[:, [[0, 1], [1, 2], [2, 0]]].reshape(-1, 2), 1), axis=0)
        edges = edges[edges[:, 0] != edges[:, 1]]
        share = 1 / np.linalg.norm(skin[edges[:, 0]] - skin[edges[:, 1]], axis=1)
        a, b = np.r_[edges[:, 0], edges[:, 1]], np.r_[edges[:, 1], edges[:, 0]]
        around = csr_matrix((np.r_[share, share], (a, b)), shape=(n, n))
        self.around = diags(1 / np.asarray(around.sum(1)).ravel()) @ around
        self.middle = self.joints[list(self.thighs.values())].mean(0)
        self.sign = 1
        if (self.normals(skin) * (skin - self.middle))[:, [0, 2]].sum() < 0:
            self.sign = -1
        self.hollow = np.maximum(self.sinks(skin)[0], 0)

    def normals(self, skin):
        a, b, c = (skin[self.faces[:, k]] for k in range(3))
        normals = np.zeros_like(skin)
        for k in range(3):
            np.add.at(normals, self.faces[:, k], np.cross(b - a, c - a))
        return self.sign * normals / np.linalg.norm(normals, axis=1, keepdims=True)

    def sinks(self, skin):
        """How far each point is below those around it, and its normal."""
        normals = self.normals(skin)
        return ((self.around @ skin - skin) * normals).sum(1), normals

    def evened(self, values, rounds):
        for _ in range(rounds):
            values = 0.5 * (values + self.around @ values)
        return values

    def muscles(self):
        """What the lattice lacks: from the pelvis to the thigh they span the hip, all of its side
        and less of its front, so that the groin does not go on around it as a sharp fold."""
        skin = self.at[self.region]
        normals = self.normals(skin)
        x = skin[:, 0] - self.middle[0]
        side = smooth((normals[:, 0] * np.sign(x) - 0.35) / 0.5)
        front = 0.7 * smooth(normals[:, 2] / 0.4) * smooth((np.abs(x) - 0.03) / 0.05)
        self.spans = self.evened(np.maximum(side, front) * self.much, 14)
        up = np.array([0, 1, 0]) - normals * normals[:, 1:2]
        tree = cKDTree(skin)

        def end(by):
            far, near = tree.query(skin + up * by, 12)
            alike = np.clip((normals[near] * normals[:, None]).sum(2) + 0.2, 0, 1)
            w = alike * np.exp(-0.5 * ((far - far[:, :1]) / 0.012) ** 2) + 1e-12
            return near, (w / w.sum(1, keepdims=True))[:, :, None]

        self.lines = [(end(by), end(-by)) for by in REACH]
        self.slack = [np.maximum(self.across(skin, normals, line)[1], 0) for line in self.lines]

    def across(self, skin, normals, line):
        """The way from each point to the middle of its `line`, and how far out that is."""
        a, b = ((skin[near] * w).sum(1) for near, w in line)
        out = sum((normals[near] * w).sum(1) for near, w in line)
        way = (a + b) / 2 - skin
        return way, (way * out).sum(1) / (np.linalg.norm(out, axis=1) + 1e-9)

    def spanned(self, skin):
        """`skin` with what sinks in between pelvis and thigh lifted to the muscles."""
        normals = self.normals(skin)
        lift = np.zeros_like(skin)
        for line, slack in zip(self.lines, self.slack):
            way, deep = self.across(skin, normals, line)
            lift += way * smooth((deep - slack) / 0.02)[:, None]
        return skin + self.evened(lift * self.spans[:, None] / len(self.lines), 14)

    def fill(self):
        spans = (-0.24, 0.24), (self.height - 0.32, self.height + 0.20), (-0.14, 0.18)
        axes = [np.arange(a, b, STEP) for a, b in spans]
        x = np.stack(np.meshgrid(*axes, indexing="ij"), -1).reshape(-1, 3)
        x[:, 0] += STEP / 2
        x = x[np.abs(winding(x, *(self.at[self.triangles[:, k]] for k in range(3)))) > 0.5]
        self.x, up = x, x[:, 1] - self.height
        self.bone = self.bones(x)
        self.held = (self.bone >= 0) | (up > 0.165) | (up < -0.285)
        pairs = np.array(list(cKDTree(x).query_pairs(STEP * 1.75)))
        self.a, self.b = np.r_[pairs[:, 0], pairs[:, 1]], np.r_[pairs[:, 1], pairs[:, 0]]
        self.way = x[self.a] - x[self.b]
        share = STEP**2 / (self.way**2).sum(1)
        n = len(x)
        links = csr_matrix((share, (self.a, self.b)), shape=(n, n))
        self.outer = np.where(np.diff(links.indptr) < 26)[0]
        self.sums = csr_matrix((share, (self.a, np.arange(len(share)))), shape=(n, len(share)))
        self.net = (diags(np.asarray(links.sum(1)).ravel()) - links).tocsr()
        # on its joints: the bones on their own, as the figure at the ends, evenly between
        far, near = cKDTree(self.at).query(x, 6)
        w = 1 / (far + 0.004) ** 2
        on = (self.on[near] * (w / w.sum(1, keepdims=True))[:, :, None]).sum(1)
        inside = self.bone >= 0
        on[inside] = 0
        on[inside, self.bone[inside]] = 1
        free = ~self.held
        solve = splu(self.net[free][:, free].tocsc())
        on[free] = solve.solve(-(self.net[free][:, self.held] @ on[self.held]))
        self.x_on = four(on)
        skin = self.at[self.region]
        far, self.near = cKDTree(x).query(skin, 16)
        w = np.exp(-0.5 * (far / STEP) ** 2) + 1e-9
        self.shares = w / w.sum(1, keepdims=True)
        own = (self.x_on[self.near] * self.shares[:, :, None]).sum(1)
        much = self.much[:, None]
        self.skin_on = own * much + self.on[self.region] * (1 - much)

    def bones(self, x):
        bone = np.full(len(x), -1)
        hip, z = self.height, 0.028

        def within(a, b, radius):
            a, b = np.array(a), np.array(b)
            t = np.clip((x - a) @ (b - a) / max((b - a) @ (b - a), 1e-12), 0, 1)
            return np.linalg.norm(x - a - t[:, None] * (b - a), axis=1) < radius

        for s in (1, -1):
            blade, back = (s * 0.095, hip + 0.10, z + 0.02), (s * 0.05, hip + 0.06, z - 0.05)
            bone[within(blade, back, 0.022)] = self.pelvis
            bone[within(back, (0, hip + 0.02, z - 0.055), 0.022)] = self.pelvis
            seat = (s * 0.05, hip - 0.05, z - 0.015)
            bone[within((s * 0.075, hip + 0.03, z), seat, 0.018)] = self.pelvis
            front = (s * 0.05, hip - 0.02, z + 0.03)
            bone[within(front, (0, hip - 0.01, z + 0.055), 0.014)] = self.pelvis
        for side, s in (("l", 1), ("r", -1)):
            thigh, head, knee = self.thighs[side], *self.joints[[self.thighs[side], self.knees[side]]]
            bend = head + np.array([s * 0.045, -0.02, -0.005])
            bone[within(head, head, 0.02)] = thigh
            bone[within(head, bend, 0.016)] = thigh
            bone[within(bend, knee, 0.022)] = thigh
        return bone

    def pose(self, up, out, about, legs, share):
        """The joints with the thighs of these `legs` so far there."""
        turns, moves = np.tile([0, 0, 0, 1.0], (len(self.joints), 1)), np.zeros((len(self.joints), 3))
        for leg in legs:
            side = 1 if leg == "l" else -1
            hip, knee = self.joints[self.thighs[leg]], self.joints[self.knees[leg]]
            down = (knee - hip) / np.linalg.norm(knee - hip)
            rest_up, rest_out = np.arctan2(down[2], -down[1]), np.arcsin(down[0] * side)
            turn = (
                Rotation.from_rotvec([-up, 0, 0])
                * Rotation.from_rotvec([0, 0, side * (out - rest_out)])
                * Rotation.from_rotvec([rest_up, 0, 0])
                * Rotation.from_rotvec(down * about * side)
            )
            turn = Rotation.from_rotvec(turn.as_rotvec() * share)
            for name, j in self.names.items():
                part, _, of = name.rpartition("_")
                if of == leg and part in ("thigh", "calf", "foot", "patella", "ball"):
                    turns[j], moves[j] = turn.as_quat(), hip - turn.apply(hip)
        return turns, moves

    def solve(self, way, legs):
        x, n = self.x, len(self.x)
        free, held = np.where(~self.held)[0], np.where(self.held)[0]
        inner = self.net[free][:, free]
        solver = splu((inner + diags(np.full(len(free), TOUCH))).tocsc())
        ends = self.net[free][:, held]
        was, _ = skinned(x, self.x_on, *self.pose(*way, legs, 0.0))
        at = was.copy()
        for step in range(1, STEPS + 1):
            now, _ = skinned(x, self.x_on, *self.pose(*way, legs, step / STEPS))
            at, was = at + now - was, now
            at[held] = now[held]
            for _ in range(ROUNDS if step < STEPS else LAST):
                bent = at[self.a] - at[self.b]
                u, _, v = np.linalg.svd(
                    (self.sums @ (bent[:, :, None] * self.way[:, None, :]).reshape(-1, 9)).reshape(-1, 3, 3)
                )
                u[:, :, 2] *= np.sign(np.linalg.det(u @ v))[:, None]
                turn = u @ v
                pull = self.sums @ (0.5 * np.einsum("nij,nj->ni", turn[self.a] + turn[self.b], self.way))
                pairs = cKDTree(at[self.outer]).query_pairs(STEP, output_type="ndarray")
                a, b = self.outer[pairs[:, 0]], self.outer[pairs[:, 1]]
                apart = np.linalg.norm(x[a] - x[b], axis=1) > 3.2 * STEP
                a, b = a[apart], b[apart]
                off = at[a] - at[b]
                far = np.linalg.norm(off, axis=1)[:, None] + 1e-9
                off *= 0.5 * (STEP - far) / far
                push, count = np.zeros((n, 3)), np.zeros((n, 1))
                for points, by in ((a, off), (b, -off)):
                    np.add.at(push, points, by)
                    np.add.at(count, points, 1)
                goal = at + push / np.maximum(count, 1) * 2
                at[free] = solver.solve(pull[free] - ends @ at[held] + TOUCH * goal[free])
        return at, turn

    def beyond(self, way, legs):
        """How far the skin goes beyond its joints, as moves of the figure at rest."""
        at, turn = self.solve(way, legs)
        skin = self.at[self.region]
        there = np.einsum("vkij,vkj->vki", turn[self.near], skin[:, None] - self.x[self.near]) + at[self.near]
        there = (there * self.shares[:, :, None]).sum(1)
        for _ in range(SPAN):
            sinks, normals = self.sinks(there)
            out = 0.5 * self.much * np.clip(sinks - self.hollow, 0, 0.003)
            there = there + normals * out[:, None]
        return self.settled(there, way, legs)

    def settled(self, there, way, legs):
        """What `beyond` gives where the lattice puts the skin `there`."""
        plain, turns = skinned(self.at[self.region], four(self.skin_on), *self.pose(*way, legs, 1.0))
        turns = Rotation.from_quat(turns)
        there = plain + (there - plain) * self.much[:, None]
        # soft parts give way and do not shrink: where the skin is drawn taut it does not sink in
        normals = self.normals(there)
        there += normals * np.maximum(((plain - there) * normals).sum(1), 0)[:, None]
        moved = SHARE * self.evened(turns.inv().apply(there - plain), EVEN)
        there = self.spanned(self.spanned(plain + turns.apply(moved)))
        return turns.inv().apply(there - plain)

    def mirrored(self, table):
        """What the right thigh does, from what the left one does."""
        skin = self.at[self.region] - self.middle
        far, near = cKDTree(skin).query(skin * [-1, 1, 1], 3)
        w = 1 / (far + 0.001) ** 2
        w /= w.sum(1, keepdims=True)
        return (table[:, near] * w[:, :, None]).sum(2) * [-1, 1, 1]

    def moves(self, table):
        """`table` as a few moves, and how much of each there is per way."""
        table = table.reshape(len(table), -1)
        shares, sizes, moves = np.linalg.svd(table, full_matrices=False)
        shares, moves = shares[:, :MOVES] * sizes[:MOVES], moves[:MOVES]
        most = np.abs(moves).max(1) / 32767
        moves = np.round(moves / most[:, None]).astype("<i2")
        off = np.linalg.norm(((shares * most) @ moves - table).reshape(-1, 3), axis=1) * 1000
        print(f"{MOVES} moves: off by {off.mean():.2f} mm, 1 of 100 by {np.percentile(off, 99):.2f}")
        return shares * most, moves.reshape(MOVES, -1, 3).transpose(1, 0, 2)

    def write(self, one, both, path):
        (shares, moves), (more, both) = (self.moves(t) for t in (one, both - one - self.mirrored(one)))
        on = self.skin_on
        on = np.stack(
            [on[:, self.pelvis], on[:, self.names["spine_01"]]]
            + [on[:, self.names["spine_02"]] + on[:, self.names["spine_03"]]]
            + [on[:, self.thighs[side]] for side in "lr"],
            1,
        )
        on /= on.sum(1, keepdims=True)
        size = np.linalg.norm(self.joints[self.knees["l"]] - self.joints[self.thighs["l"]])
        skin = self.at[self.region]
        counts = [len(skin), MOVES, len(UP), len(OUT), len(ABOUT)]
        floats = [[size], UP, OUT, ABOUT, shares.ravel(), more.ravel(), np.c_[skin - self.middle, self.normals(skin), on].ravel()]
        with open(path, "wb") as file:
            file.write(np.array(counts, "<u4").tobytes())
            file.write(np.concatenate(floats).astype("<f4").tobytes())
            file.write(moves.tobytes())
            file.write(both.tobytes())


def four(on):
    """Only the four joints that pull most."""
    least = np.sort(on, 1)[:, -4][:, None]
    on = np.where(on >= least, np.maximum(on, 0), 0)
    return on / on.sum(1, keepdims=True)


def begin(path):
    global tissue
    tissue = Tissue(path)


def beyond(job):
    return tissue.beyond(*job)


if __name__ == "__main__":
    mesh, out = sys.argv[1:]
    ways = [(a, b, c) for a in UP for b in OUT for c in ABOUT]
    # both thighs across the middle would stand in each other
    pairs = [(a, max(b, OUT[1]), c) for a, b, c in ways]
    jobs = [(way, "l") for way in ways] + [(way, "lr") for way in sorted(set(pairs))]
    done = {}
    with ProcessPoolExecutor(9, initializer=begin, initargs=(mesh,)) as pool:
        for job, moved in zip(jobs, pool.map(beyond, jobs)):
            done[job] = moved
            if len(done) % 18 == 0:
                print(f"{len(done)} of {len(jobs)}", flush=True)
    one, both = (np.array([done[way, legs] for way in of]) for of, legs in ((ways, "l"), (pairs, "lr")))
    Tissue(mesh).write(one, both, out)
