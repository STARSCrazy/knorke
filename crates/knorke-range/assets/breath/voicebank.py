"""Build a local six-take bank from a folder of licensed, isolated mono WAV files.

Python 3, numpy, scipy and FFmpeg. Filenames end in -air.wav, -hum.wav,
-tone.wav or -long.wav. The part before the first dash identifies a source.
No network access or changes to the input directory.
"""
import argparse
import json
from pathlib import Path
import random
import subprocess
import numpy as np
from scipy import signal
from scipy.io import wavfile
from scipy.ndimage import gaussian_filter1d

HZ = 48000
DURATIONS = (0.36, 0.36, 0.36, 1.52, 0.94, 1.19)
# Pitch ratio, donor colour, relative air energy, high end.
PROFILES = {
    'warm': (0.93, 0.47, 0.12, 6400),
    'klar': (1.035, 0.36, 0.08, 9400),
    'sanft': (0.985, 0.54, 0.29, 7900),
}


def fit(path, n, ratio):
    rate, x = wavfile.read(path)
    if rate != HZ or x.ndim != 1 or x.dtype != np.int16 or not np.any(x):
        raise ValueError(f'Expected a non-silent mono WAV, 48 kHz, s16: {path.name}')
    # Stretch without changing pitch, then apply a small pitch shift.
    tempo = len(x) / (n * ratio)
    if not 0.42 <= tempo <= 2.8:
        raise ValueError(f'Incompatible duration: {path.name}')
    chain = f'asetrate={round(HZ * ratio)},aresample={HZ},atempo={tempo**0.5:.7f},atempo={tempo**0.5:.7f}'
    buf = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', str(path),
        '-af', chain, '-f', 'f32le', '-'], stdin=subprocess.DEVNULL)
    y = np.frombuffer(buf, '<f4')
    if len(y) < n * 0.72:
        raise ValueError(f'Take too short: {path.name}')
    y = np.interp(np.linspace(0, len(y) - 1, n), np.arange(len(y)), y)
    return y / max(y.std(), 1e-6)


def blend(lead, donor, air, profile, rng):
    # Keep one coherent pitch. Blend the broad frequency envelopes instead
    # of layering two unrelated pitches that would sound like a duet.
    _, colour, noise, cutoff = PROFILES[profile]
    settings = dict(nperseg=1536, noverlap=1152)
    a, b = [signal.stft(x, fs=HZ, **settings)[2] for x in (lead, donor)]
    env_a, env_b = [gaussian_filter1d(abs(z), 10, axis=0) for z in (a, b)]
    weight = colour + rng.uniform(-0.06, 0.06)
    gain = np.clip((env_b + 0.002) / (env_a + 0.002), 0.27, 3.5) ** weight
    _, y = signal.istft(a * gain, fs=HZ, **settings)
    y = y[:len(lead)]
    breath = signal.sosfilt(signal.butter(2, 600, 'highpass', fs=HZ, output='sos'), air)
    t = np.linspace(0., 1., len(y))
    y += noise * (0.45 + 1.45 * t) * breath
    y = signal.sosfilt(signal.butter(3, [150, cutoff], 'bandpass', fs=HZ, output='sos'), y)
    edge = np.minimum(t / 0.105, (1. - t) / 0.21)
    y *= np.sin(np.minimum(1., edge) * np.pi * 0.5) ** 2
    if y.std() < 1e-6:
        raise ValueError('Silent result')
    y *= min(0.083 / y.std(), 0.64 / np.max(abs(y)))
    return np.round(y * 32767).astype('<i2')


def generate(folder, output, profile, seed):
    if output.exists():
        raise FileExistsError(f'Choose a new bank directory: {output}')
    rng = random.Random(seed)
    pool = {kind: sorted(folder.glob(f'*-{kind}.wav')) for kind in ('tone','air','long','hum')}
    def source(p):
        return p.name.split('-')[0]
    def pick(files, exclude=None):
        options = [f for f in files if source(f) != exclude]
        if not options:
            raise ValueError('Need air takes and short and long takes from different sources')
        return rng.choice(options)
    jobs = []
    preview = []
    last = None
    for i, duration in enumerate(DURATIONS):
        n = round(duration * HZ)
        name = f'voice{i}' if i < 3 else f'long{i-3}'
        options = pool['tone'] + (pool['hum'] if i == 1 else []) if i < 3 else pool['long']
        def fits(p):
            seconds = len(wavfile.read(p, mmap=True)[1]) / HZ
            return 0.52 * duration <= seconds <= 2.28 * duration
        options = [f for f in options if fits(f)]
        lead = pick([f for f in options if f not in [job[1] for job in jobs]] or options)
        if source(lead) == last and any(source(f) != last and f not in [j[1] for j in jobs] for f in options):
            lead = pick([f for f in options if f not in [j[1] for j in jobs]], last)
        donor = pick(options, source(lead))
        last = source(lead)
        breath = pick(pool['air'])
        x = fit(lead, n, PROFILES[profile][0] * rng.uniform(.98,1.02))
        y = fit(donor, n, 1.)
        air_n = min(n, round(.6 * HZ))
        air = fit(breath, air_n, 1.)
        if air_n < n:
            air = np.interp(np.linspace(0, air_n-1, n), np.arange(air_n), air)
        pcm = blend(x, y, air, profile, rng)
        jobs.append((name, lead, donor, breath, pcm))
        preview.extend((pcm, np.zeros(10560, dtype='<i2')))
    output.mkdir(parents=True, exist_ok=False)
    mapping = {}
    for name, a, b, c, data in jobs:
        data.tofile(output / (name + '.pcm'))
        mapping[name] = [a.name, b.name, c.name]
    wavfile.write(output / 'Vorschau.wav', HZ, np.concatenate(preview))
    (output / 'bank.json').write_text(json.dumps(dict(profile=profile,seed=seed,
        rate=HZ,sources=mapping), indent=2), encoding='utf8')
    return output


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--profile', choices=PROFILES, default='warm')
    parser.add_argument('--seed', type=int, default=41)
    args = parser.parse_args()
    print(generate(args.folder, args.output, args.profile, args.seed))
