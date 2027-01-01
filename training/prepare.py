"""音源を、48 kHz・モノラル・RMS 0.032のf32ファイルへそろえ、学習用（tr）と評価用（te）に分ける。

帯域の広い楽曲（Slakh2100）だけは、別のフォルダ（tr-full、te-full）に入れる。

使い方: python prepare.py <フォルダ>
<フォルダ>の中に置くもの（どれもCC BY 4.0）:
  vocalset/      VocalSet 1.2のwav
  nsynth/        NSynthのtestとvalidation（同じ53種類の楽器）
  nsynth-train/  NSynthのtrainの一部
  slakh/         BabySlakh（16 kHz）
  slakh2100/     Slakh2100（44.1 kHzのflac）の一部。BabySlakhと同じ1〜20曲目は使わない
  speech/        Mini LibriSpeechを話者ごとにつないだ、48 kHzのf32
歌手・楽器・曲・話者は、学習用と評価用で重ならない。
"""
import glob
import os
import random
import re
import sys
from multiprocessing import Pool

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly

D = sys.argv[1].rstrip('/') + '/'


def instrument(p):
    return re.match(r'(.+_\d+)-', os.path.basename(p)).group(1)


def track(p):
    return re.search(r'Track\d+', p).group(0)


def wavs(folder, kind='wav'):
    return sorted(glob.glob(f'{D}{folder}/**/*.{kind}', recursive=True))


def put(te, name, x, full=''):
    x = x.astype('f4')
    (x * 0.032 / (np.sqrt(np.mean(x * x)) + 1e-9)).astype('<f4').tofile(f"{D}{'te' if te else 'tr'}{full}/{name}.f32")


def read(p, **part):
    x, rate = sf.read(p, **part)
    x = x if x.ndim == 1 else x.mean(1)
    return resample_poly(x, 160, 147) if rate == 44100 else resample_poly(x, 48000, rate)


def voice(p):
    name = os.path.basename(p)[:-4]
    singer = re.match(r'[fm](\d+)', name)
    if singer:
        put(int(singer.group(1)) % 4 == 0, 'voc_' + name, read(p)[:48000 * 15])


def notes(job):
    """単音をつないで、1〜4声の12秒のフレーズにする"""
    k, te, files = job
    r, out = random.Random(k), np.zeros(48000 * 12, 'f4')
    short = r.random() < .3
    for _ in range(r.choice([1, 1, 2, 3, 4])):
        t = int(r.random() * 24000)
        while t < 48000 * 11:
            x = read(r.choice(files))
            n = int(len(x) * (r.uniform(.05, .3) if short else r.uniform(.15, 1)))
            x = x[:n].copy()
            x[-480:] *= np.linspace(1, 0, 480)
            end = min(n, len(out) - t)
            out[t:t + end] += x[:end] * r.uniform(.3, 1)
            t += int(n * r.uniform(.8, 1.3))
    put(te, f'ns_{k}', out)


def song(job):
    k, p, te = job
    r, info, mix = random.Random(k * 13 + 1), sf.info(p), 'mix.' in p
    w = 12 * info.samplerate
    for j in range(8 if mix else 2):
        x = read(p, start=r.randrange(max(1, info.frames - w)), frames=w)
        if len(x) > 48000 * 10 and np.sqrt(np.mean(x * x)) > 2e-3:
            put(te, f"{'sm' if mix else 'ss'}_{k}_{j}", x)


def full(p):
    k, mix = int(track(p)[5:]), 'mix.' in p
    if k <= 20:
        return
    r, info = random.Random(k), sf.info(p)
    w = 12 * info.samplerate
    for j in range(4 if mix else 2):
        x = read(p, start=r.randrange(max(1, info.frames - w)), frames=w)
        if len(x) > 48000 * 11 and np.sqrt(np.mean(x * x)) > 2e-3:
            put(k % 8 == 0, f"{'mix' if mix else 'part'}_{k}_{os.path.basename(p)[:-5]}_{j}", x, '-full')


if __name__ == '__main__':
    for d in ('tr', 'te', 'tr-full', 'te-full'):
        os.makedirs(D + d, exist_ok=True)
    few = wavs('nsynth')
    kinds = sorted({instrument(p) for p in few})
    random.Random(5).shuffle(kinds)
    held = set(kinds[:len(kinds) // 4])
    known, unknown = [p for p in few if instrument(p) not in held], [p for p in few if instrument(p) in held]
    many = [p for p in wavs('nsynth-train') if instrument(p) not in held]
    songs = wavs('slakh')
    out = set(sorted({track(p) for p in songs})[::5])
    jobs = [(k, False, known) for k in range(500)] + [(1000 + k, False, many) for k in range(800)] + [(9000 + k, True, unknown) for k in range(80)]
    with Pool() as pool:
        pool.map(voice, wavs('vocalset'))
        pool.map(notes, jobs)
        pool.map(song, [(k, p, track(p) in out) for k, p in enumerate(songs)])
        pool.map(full, wavs('slakh2100', 'flac'))
    for i, p in enumerate(sorted(glob.glob(D + 'speech/*.f32'))):
        put(i % 4 == 0, 'sp_' + os.path.basename(p)[:-4], np.fromfile(p, '<f4'))
