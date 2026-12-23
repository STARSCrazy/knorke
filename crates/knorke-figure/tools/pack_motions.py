"""Packs free motions (CC0) into `assets/`.

python -I pack_motions.py <folder of motions> <puppet .glb> <assets folder>

The motions are those of Mesh2Motion, https://github.com/Mesh2Motion/mesh2motion-app at commit
342da14956893dab0d2a4687588c2ce09f423e01, `static/assets/human/animations/*.glb` through
`unpack.mjs`. The puppet is the demonstration body of the second Universal Animation Library of
Quaternius, `Unreal-Godot/UAL2_Standard.glb`.

Writes `motions.glb`, skeleton and motions by the names of their files, `_loop` added to those
that go round, without tracks that stay in the rest pose and without keys that lie on the way
between their neighbours, and `puppet.glb`, one mesh for each of its materials.
"""

import glob
import json
import math
import os
import struct
import sys
from array import array

# How far a pose may be off: radians, metres.
OFF = {"rotation": 0.004, "translation": 0.0004}
# What goes round, and what does not after all, by the start of its name.
LOOPS = """angry bow-pull-hold clapping climb- crawl crouch- dance- dizzy driving drumming drunk-walk
farm- fighting-idle fishing-reel fixing- flying- freefall glide golf-idle guitar- hammering idle-
jog jump-air jumping-jacks ladder-idle ledge-hang levitate-idle meditate mining moonwalk mount-idle
ninjajump-idle one-hand-weapon-idle pistol-aim pistol-idle pistol-prone pistol-walk polearm- pray push
pushup rifle-idle rifle-run rifle-walk rope- run- shiver shovel-dig singing sit-ground sitting-idle
sitting-talking sitting-writing sleeping slide spell-simple-idle sprint staff-spin strafe- swim-
texting-walk tightrope-walk tired- tumbling walk zombie-idle zombie-run zombie-walk""".split()
STOPS = "climbup idle-rail-call idle-shield-break slide-exit slide-start".split()
COUNT = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
CODES = {5121: "B", 5122: "h", 5123: "H", 5125: "I", 5126: "f"}


def read(path):
    data = open(path, "rb").read()
    length = struct.unpack("<I", data[12:16])[0]
    return json.loads(data[20 : 20 + length]), data[28 + length :]


def values(doc, blob, index):
    a = doc["accessors"][index]
    view = doc["bufferViews"][a["bufferView"]]
    start = view.get("byteOffset", 0) + a.get("byteOffset", 0)
    out = array(CODES[a["componentType"]])
    assert view.get("byteStride", 0) in (0, out.itemsize * COUNT[a["type"]])
    out.frombytes(blob[start : start + a["count"] * COUNT[a["type"]] * out.itemsize])
    n = COUNT[a["type"]]
    if a.get("normalized"):
        out = [max(x / 32767, -1.0) for x in out]
    return [tuple(out[i : i + n]) for i in range(0, len(out), n)]


def far(kind, a, b):
    if kind == "translation":
        return math.dist(a, b)
    dot = abs(sum(x * y for x, y in zip(a, b))) / (math.hypot(*a) * math.hypot(*b))
    return 2 * math.acos(min(dot, 1.0))


def between(a, b, f):
    if len(a) == 4 and sum(x * y for x, y in zip(a, b)) < 0:
        b = [-x for x in b]
    return [x + (y - x) * f for x, y in zip(a, b)]


def thin(kind, times, keys):
    """The keys needed: from each on as far as the straight way stays near enough."""
    kept, i = [0], 0
    while i < len(keys) - 1:
        j = i + 1
        while j + 1 < len(keys) and all(
            far(kind, between(keys[i], keys[j + 1], (times[k] - times[i]) / (times[j + 1] - times[i])), keys[k])
            <= OFF[kind]
            for k in range(i + 1, j + 1)
        ):
            j += 1
        kept.append(j)
        i = j
    return kept


class Glb:
    def __init__(self):
        self.blobs = {34962: bytearray(), 34963: bytearray(), 0: bytearray()}
        self.accessors = []

    def add(self, rows, kind, code="f", target=0):
        blob = self.blobs[target]
        blob.extend(b"\0" * (-len(blob) % 4))
        component = next(k for k, v in CODES.items() if v == code)
        a = {"bufferView": target, "byteOffset": len(blob), "componentType": component, "count": len(rows), "type": kind}
        if kind == "SCALAR" and code == "f" or kind == "VEC3" and target == 34962:
            a["min"] = [min(c) for c in zip(*rows)]
            a["max"] = [max(c) for c in zip(*rows)]
        blob.extend(array(code, [x for r in rows for x in r]).tobytes())
        self.accessors.append(a)
        return len(self.accessors) - 1

    def write(self, path, doc):
        # A view each for the numbers of motions, and one for each thing a mesh has.
        blob, views, moved = bytearray(), [], []
        for a in self.accessors:
            target = a.pop("bufferView")
            if target == 0:
                moved.append(a)
                continue
            size = a["count"] * COUNT[a["type"]] * struct.calcsize(CODES[a["componentType"]])
            start = a.pop("byteOffset")
            a["bufferView"] = len(views)
            views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": size, "target": target})
            blob.extend(self.blobs[target][start : start + size])
            blob.extend(b"\0" * (-len(blob) % 4))
        for a in moved:
            a["bufferView"] = len(views)
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(self.blobs[0])})
        blob.extend(self.blobs[0])
        doc |= {"accessors": self.accessors, "bufferViews": views, "buffers": [{"byteLength": len(blob)}]}
        text = json.dumps(doc, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        with open(path, "wb") as f:
            f.write(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(blob)))
            f.write(struct.pack("<I4s", len(text), b"JSON") + text)
            f.write(struct.pack("<I4s", len(blob), b"BIN\0") + blob)


def file(skin, nodes, scenes, credit):
    new = {"asset": {"version": "2.0", "generator": "knorke-figure pack_motions.py", "copyright": credit}}
    return new | {"scene": 0, "scenes": scenes, "nodes": nodes, "skins": [skin]}


def motion(doc, blob, name, glb):
    nodes, [clip] = doc["nodes"], doc["animations"]
    samplers, channels, inputs = [], [], {}
    end = max(values(doc, blob, s["input"])[-1][0] for s in clip["samplers"])
    for c in clip["channels"]:
        node, kind = c["target"]["node"], c["target"]["path"]
        s = clip["samplers"][c["sampler"]]
        times = [t for (t,) in values(doc, blob, s["input"])]
        keys = values(doc, blob, s["output"])
        if kind == "scale":
            assert all(max(map(abs, (x - 1 for x in k))) < 0.01 for k in keys), name
            continue
        # a track that holds one pose came out as steps
        assert s.get("interpolation") != "STEP" or all(far(kind, k, keys[0]) < 1e-4 for k in keys), name
        rest = nodes[node].get(kind, [0, 0, 0, 1] if kind == "rotation" else [0, 0, 0])
        # one track to the end stays in any case: it tells how long the motion is
        ends = end in (t[-1] for t in inputs)
        if all(far(kind, k, rest) <= OFF[kind] for k in keys) and (ends or times[-1] < end):
            continue
        kept = thin(kind, times, keys)
        at = tuple(times[i] for i in kept)
        if at not in inputs:
            inputs[at] = glb.add([(t,) for t in at], "SCALAR")
        out = glb.add([keys[i] for i in kept], "VEC4" if kind == "rotation" else "VEC3")
        channels.append({"sampler": len(samplers), "target": {"node": node, "path": kind}})
        samplers.append({"input": inputs[at], "output": out})
    assert max(at[-1] for at in inputs) == end, name
    return {"name": name, "channels": channels, "samplers": samplers}


def motions(folder, out):
    glb, clips, first = Glb(), [], None
    for path in sorted(glob.glob(f"{folder}/*.glb")):
        name = os.path.basename(path)[:-4]
        # `-rm` walks off by itself
        if name == "rest-pose" or name.endswith("-rm"):
            continue
        doc, blob = read(path)
        if first is None:
            first = doc
            skin = doc["skins"][0]
            skin["inverseBindMatrices"] = glb.add(values(doc, blob, skin["inverseBindMatrices"]), "MAT4")
        names = [n["name"] for n in doc["nodes"]]
        assert names == [n["name"] for n in first["nodes"]], name
        if name.startswith(tuple(LOOPS)) and not name.startswith(tuple(STOPS)):
            name += "_loop"
        clips.append(motion(doc, blob, name, glb))
    nodes = [{k: v for k, v in n.items() if k not in ("mesh", "skin")} for n in first["nodes"]]
    new = file(skin, nodes, first["scenes"], "Mesh2Motion, Quaternius, CC0 1.0")
    glb.write(out, new | {"animations": clips})
    print(len(clips), "motions,", sum(c["name"].endswith("_loop") for c in clips), "go round")


def puppet(path, out):
    doc, blob = read(path)
    glb, nodes, skin = Glb(), doc["nodes"], doc["skins"][0]
    skin["inverseBindMatrices"] = glb.add(values(doc, blob, skin["inverseBindMatrices"]), "MAT4")
    at = next(i for i, n in enumerate(nodes) if "mesh" in n)
    meshes = []
    for p, name in zip(doc["meshes"][nodes[at]["mesh"]]["primitives"], ["Puppe", "Gelenke"], strict=True):
        a = p["attributes"]
        attributes = {
            key: glb.add(values(doc, blob, a[key]), kind, code, 34962)
            for key, kind, code in [
                ("POSITION", "VEC3", "f"),
                ("NORMAL", "VEC3", "f"),
                ("JOINTS_0", "VEC4", "B"),
                ("WEIGHTS_0", "VEC4", "f"),
            ]
        }
        indices = glb.add(values(doc, blob, p["indices"]), "SCALAR", "H", 34963)
        made = {"attributes": attributes, "indices": indices, "material": p["material"]}
        meshes.append({"name": name, "primitives": [made]})
    nodes[at] |= {"name": "Puppe", "mesh": 0}
    above = next(n for n in nodes if at in n.get("children", []))
    above["children"].append(len(nodes))
    nodes.append(dict(nodes[at], name="Gelenke", mesh=1))
    new = file(skin, nodes, doc["scenes"], "Quaternius, CC0 1.0")
    glb.write(out, new | {"meshes": meshes, "materials": doc["materials"]})


folder, body, assets = sys.argv[1:]
motions(folder, f"{assets}/motions.glb")
puppet(body, f"{assets}/puppet.glb")
