#!/usr/bin/env python3
"""Downloads free sample libraries for knorke-music into a folder outside the repository.

    python fetch_libs.py <dest> orchestra|rock|piano|all

Only Python 3 (standard library) is needed. Nothing is installed or written elsewhere.
Each library folder gets a SOURCES.txt (source, licence) and, where several instruments
make a kit, a kit.txt for `knorke_music::Kit`. All three sets are free to use; see
docs/musik.md for the licences and what each asks of you (the piano needs credit).
"""
import hashlib, io, json, os, sys, urllib.parse, urllib.request, zipfile
from concurrent.futures import ThreadPoolExecutor

UA = {"User-Agent": "knorke-fetch-libs"}


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
        return r.read()


def save(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def sources(dest, text):
    save(os.path.join(dest, "SOURCES.txt"), text.encode())


# --- orchestra: VSCO 2 Community Edition (CC0), branch SFZ -----------------------------

VSCO = "sgossner/VSCO-2-CE"
VSCO_SFZ = [
    "ViolinEnsSusVib", "ViolaEnsSusVib", "CelloEnsSusVib", "ContrabassSusVB", "ViolinEnsPizz",
    "FHornSus", "TrumpetSus", "TromboneSus", "FluteSusVib", "OboeSusVib", "ClarinetSus",
    "Timpani", "Harp", "Glockenspiel",
]
VSCO_KIT = """# General MIDI program -> VSCO 2 CE instrument
default ViolinEnsSusVib.sfz
40 ViolinEnsSusVib.sfz
41 ViolaEnsSusVib.sfz
42 CelloEnsSusVib.sfz
43 ContrabassSusVB.sfz
44-45 ViolinEnsPizz.sfz
46 Harp.sfz
47 Timpani.sfz
48-51 ViolinEnsSusVib.sfz
56-57 TrumpetSus.sfz
57 TromboneSus.sfz
60-61 FHornSus.sfz
68 OboeSusVib.sfz
71 ClarinetSus.sfz
72-75 FluteSusVib.sfz
9 Glockenspiel.sfz
"""


def orchestra(dest):
    dest = os.path.join(dest, "orchestra")
    tree = json.loads(get(f"https://api.github.com/repos/{VSCO}/git/trees/SFZ?recursive=1"))["tree"]
    want, prefixes = [], []
    for b in tree:
        if b["type"] != "blob":
            continue
        p = b["path"]
        if p in ("LICENSE", "Readme.txt") or p[:-4] in [s for s in VSCO_SFZ] and p.endswith(".sfz"):
            want.append(p)
    for name in VSCO_SFZ:
        text = get(f"https://raw.githubusercontent.com/{VSCO}/SFZ/{urllib.parse.quote(name)}.sfz").decode("latin-1")
        for line in text.splitlines():
            if line.strip().lower().startswith("default_path="):
                prefixes.append(line.split("=", 1)[1].strip().replace("\\", "/").lower())
    for b in tree:
        if b["type"] == "blob" and any(b["path"].lower().startswith(p) for p in prefixes):
            want.append(b["path"])
    print(f"orchestra: {len(want)} files")

    def one(p):
        out = os.path.join(dest, p)
        if not os.path.exists(out):
            save(out, get(f"https://raw.githubusercontent.com/{VSCO}/SFZ/{urllib.parse.quote(p)}"))

    with ThreadPoolExecutor(8) as ex:
        list(ex.map(one, want))
    save(os.path.join(dest, "kit.txt"), VSCO_KIT.encode())
    sources(dest, "VSCO 2 Community Edition (Versilian Studios, Sam Gossner, Simon Dalzell)\n"
            f"https://github.com/{VSCO} branch SFZ, release 1.1.0\nLicence: CC0 1.0 (public domain), see LICENSE\n")


# --- zip based libraries (Karoryfer CC0, Salamander CC BY 3.0) ----------------------------

def from_zip(repo, dest, keep=lambda n: True):
    print(f"downloading {repo} ...")
    data = get(f"https://github.com/{repo}/archive/refs/heads/master.zip")
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        for n in z.namelist():
            rel = n.split("/", 1)[1] if "/" in n else ""
            if rel and not n.endswith("/") and keep(rel):
                save(os.path.join(dest, rel), z.read(n))


# The repository's * text eol=crlf rule corrupts PCM in source archives.
GUITAR_URL = ("https://github.com/sfzinstruments/karoryfer.black-and-green-guitars/releases/"
              "download/v1.000/Karoryfer_Black_And_Green_Guitars_1000.zip")


def guitar(dest):
    print(f"downloading {GUITAR_URL} ...")
    data = get(GUITAR_URL)
    if hashlib.sha256(data).hexdigest() != "ba95221d32fb6386c5d0a0799b93904fd55520aca017c5f121da290075c140c0":
        raise ValueError("unexpected guitar release checksum")
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        for name in z.namelist():
            if not name.startswith("Samples/black/") and not name.endswith("/"):
                z.extract(name, dest)


def rock(dest):
    base = os.path.join(dest, "rock")
    skip = ("/brush/", "/mallet/", "/bstir/", "/bflutter/", "/bdig/")
    from_zip("sfzinstruments/karoryfer.big-rusty-drums", os.path.join(base, "drums"),
             lambda r: not any(s in "/" + r for s in skip))
    from_zip("sfzinstruments/karoryfer.sneakybass", os.path.join(base, "bass"))
    guitar(os.path.join(base, "guitar"))
    save(os.path.join(base, "kit.txt"), b"""# General MIDI program -> Karoryfer instrument (all CC0)
drums drums/Programs/02-basic.sfz
default guitar/Programs/05-green_staccato.sfz
24-31 guitar/Programs/05-green_staccato.sfz
32-39 bass/Programs/02-sneakybass_pluck.sfz
""")
    sources(base, "Karoryfer Samples via sfzinstruments (https://github.com/sfzinstruments):\n"
            "  Big Rusty Drums, SneakyBass, Black and Green Guitars (green part only)\n"
            f"  {GUITAR_URL}\n"
            "Licence: CC0 1.0 each, see the LICENSE file in every folder\n")


def piano(dest):
    base = os.path.join(dest, "piano")
    from_zip("sfzinstruments/SalamanderGrandPiano", base)
    sources(base, "Salamander Grand Piano V3, Alexander Holm (https://archive.org/details/SalamanderGrandPianoV3),\n"
            "SFZ remap by kinwie (https://github.com/sfzinstruments/SalamanderGrandPiano)\n"
            "Licence: Creative Commons Attribution 3.0 (credit required), see LICENSE\n")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[2] not in ("orchestra", "rock", "piano", "all"):
        sys.exit(__doc__)
    dest, what = sys.argv[1], sys.argv[2]
    for name, fn in (("orchestra", orchestra), ("rock", rock), ("piano", piano)):
        if what in (name, "all"):
            fn(dest)
    print("done")
