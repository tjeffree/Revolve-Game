"""Builds assets/sound from public-domain (CC0) recordings.

    python tools/sounds/build.py CACHE_DIR [--only NAME]

Downloads each recording once into CACHE_DIR, checks it against
tools/sounds/sources.json, then trims, layers and levels it into small mono
Ogg files. The game never needs this: the finished files are committed. It is
here so that any sound can be rebuilt or changed.

Needs curl, ffmpeg with libvorbis, numpy and scipy.
"""

import hashlib
import json
import subprocess
import sys
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from fractions import Fraction
from pathlib import Path
from threading import Lock
from urllib.parse import quote

import numpy as np
from scipy import signal

RATE = 44100
HERE = Path(__file__).resolve().parent
OUT = HERE.parent.parent / "assets" / "sound"
MANIFEST = HERE / "sources.json"

LIBS = {
    # VSCO 2 Community Edition, Versilian Studios.
    "V": ("sgossner/VSCO-2-CE", "440300901dfe9275fd84e0b7763af1f8443ae62e", ""),
    # Versilian Community Sample Library.
    "C": ("sgossner/VCSL", "c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e", ""),
    # Karoryfer Samples, 272 Merry Orks.
    "O": (
        "sfzinstruments/karoryfer.272-merry-orks",
        "a437e2c02014e02710a104a6692193eab8672d0a",
        "samples/",
    ),
    # Kenney, Impact Sounds and RPG Audio.
    "K": (
        "Boyquotes/kenney-impact-sounds-for-godot",
        "999dd1684873f8b020a3aa5b26e713da21688924",
        "addons/kenney impact sounds/",
    ),
    "R": (
        "Boyquotes/kenney-rpg-audio-for-godot",
        "22eb79bb843bbcadcaa6ed119353a33265ffad11",
        "addons/kenney rpg audio/",
    ),
}
MISC = "V:Miscellania Raw/Misc 1/"
ORGAN = "C:Aerophones/Edge-blown Aerophones/Pipe Organ/"
STRUCK = "C:Idiophones/Struck Idiophones/"
DRUM = "C:Membranophones/Struck Membranophones/"

cache = Path(".")
known, used = {}, {}
locks = defaultdict(Lock)


# --- Getting recordings -----------------------------------------------------


def fetch(key):
    """Path of a recording such as "K:footstep_concrete_000.ogg"."""
    lib, name = key.split(":", 1)
    repo, commit, prefix = LIBS[lib]
    path = cache / hashlib.sha256(key.encode()).hexdigest()[:20]
    path = path.with_suffix(Path(name).suffix)
    url = f"https://raw.githubusercontent.com/{repo}/{commit}/{quote(prefix + name)}"
    # Several sounds may want the same recording at once.
    with locks[key]:
        if not path.exists():
            part = path.with_suffix(".part")
            cmd = ["curl", "-sSfL", "--retry", "3", "-o", str(part), url]
            subprocess.run(cmd, check=True)
            part.replace(path)
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if known.get(key, {}).get("sha256", digest) != digest:
        sys.exit(f"{key} is not the recording this was built from")
    used[key] = {"url": url, "sha256": digest}
    return path


def load(key):
    cmd = ["ffmpeg", "-v", "error", "-i", str(fetch(key))]
    cmd += ["-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"]
    raw = subprocess.run(cmd, check=True, stdout=subprocess.PIPE).stdout
    x = np.frombuffer(raw, dtype="<f4").astype(np.float64)
    return trim(x / max(np.abs(x).max(), 1e-9))


def kenney(name):
    return load(f"K:{name}.ogg")


def rpg(name):
    return load(f"R:{name}.ogg")


def misc(name):
    return load(f"{MISC}{name}.wav")


# --- Shaping ----------------------------------------------------------------


def db(v):
    return 10 ** (v / 20)


def trim(x, floor=-46.0):
    """Cut the silence off both ends, so a sound starts when it is asked to."""
    loud = np.flatnonzero(np.abs(x) > db(floor) * np.abs(x).max())
    a, b = max(loud[0] - RATE // 500, 0), min(loud[-1] + RATE // 50, len(x))
    return x[a:b]


def speed(x, k):
    """Play at `k` times the speed; below 1 is slower and deeper."""
    f = Fraction(1 / k).limit_denominator(200)
    return signal.resample_poly(x, f.numerator, f.denominator)


def band(x, lo=None, hi=None, order=2):
    if lo:
        x = signal.sosfilt(signal.butter(order, lo, "high", fs=RATE, output="sos"), x)
    if hi:
        x = signal.sosfilt(signal.butter(order, hi, "low", fs=RATE, output="sos"), x)
    return x


def fade(x, a=0.002, b=0.03):
    x = x.copy()
    i, j = min(int(a * RATE), len(x)), min(int(b * RATE), len(x))
    if i:
        x[:i] *= np.linspace(0, 1, i)
    if j:
        x[-j:] *= np.cos(np.linspace(0, np.pi / 2, j)) ** 2
    return x


def cut(x, a, b, i=0.004, o=0.05):
    return fade(x[int(a * RATE) : int(b * RATE)], i, o)


def prompt(x, at):
    """Start late enough that the loudest moment comes `at` seconds in. A
    sound that swells behind the action makes the controls feel slow."""
    n = RATE // 50
    p = np.convolve(x**2, np.ones(n) / n, "same")
    i = max(int(p.argmax()) - int(at * RATE), 0)
    return fade(x[i:], min(at, 0.012), 0.03)


def dying(x, tau):
    """Damp a ring so that it is gone after a few `tau`."""
    return x * np.exp(-np.arange(len(x)) / RATE / tau)


def noise(secs, seed):
    return np.random.default_rng(seed).uniform(-1, 1, int(secs * RATE))


def mix(*layers):
    """Layers are (seconds, decibels, samples)."""
    n = max(int(t * RATE) + len(x) for t, _, x in layers)
    out = np.zeros(n)
    for t, g, x in layers:
        i = int(t * RATE)
        out[i : i + len(x)] += x / max(np.abs(x).max(), 1e-9) * db(g)
    return out


def loudness(x):
    """Loudest tenth of a second, weighted roughly the way an ear does."""
    y = band(x, 110)
    y = y + 0.6 * band(x, 1800)
    n = RATE // 10
    y = np.pad(y, (0, max(0, n - len(y))))
    p = np.convolve(y**2, np.ones(n) / n, "valid")
    return 10 * np.log10(p.max() + 1e-12)


def level(x, target):
    """Bring to `target` loudness, rounding off any peak that will not fit."""
    x = x * db(target - loudness(x))
    top, knee = 0.92, 0.6
    over = np.abs(x) > knee
    x[over] = np.sign(x[over]) * (
        knee + (top - knee) * np.tanh((np.abs(x[over]) - knee) / (top - knee))
    )
    return x


# --- Effects ----------------------------------------------------------------


def rubble(seed, n, over, lo=0.55, hi=1.1):
    """Several stones landing, big ones first."""
    r = np.random.default_rng(seed)
    out = []
    for i in range(n):
        at = over * (i / n) ** 1.3 + r.uniform(0, over / n)
        stone = speed(kenney(f"impact_mining_00{r.integers(5)}"), r.uniform(lo, hi))
        out.append((at, -12 * i / n - r.uniform(0, 4), band(stone, 50, 5200)))
    return out


def boom(v="v7", rr=1, k=1.0, tau=0.35):
    return dying(speed(load(f"{DRUM}Bass Drum 1/BDrumNew_hit_{v}_rr{rr}_Sum.wav"), k), tau)


def swish(name, k, lo=250, hi=7000):
    return prompt(band(speed(rpg(name), k), lo, hi), 0.06)


def hiss(secs, seed, hi, lo, tau):
    """Escaping steam whose brightness falls as the pressure does."""
    x = noise(secs, seed)
    k = np.exp(-np.arange(len(x)) / RATE / tau)
    return band(x, 300, hi) * k + band(x, 120, lo) * np.sqrt(k) * 0.5


def anvil(hit, vel):
    return load(f"{STRUCK}Anvil/Anvil_Hit{hit}_v{vel}_rr1_Mid.wav")


def ratchet(a, b, k):
    return speed(cut(load(f"{STRUCK}Ratchet/Ratchet1_Slow_rr1_Mid.wav"), a, b), k)


def chime(note):
    return load(f"{STRUCK}Hand Chimes/sus_{note}_r01_main.wav")


def tube(note):
    return load(f"{STRUCK}Tubular Bells 1/chimes_{note}.wav")


def step(i):
    return band(kenney(f"footstep_concrete_00{i}"), 70, 5000)


def cloth(i):
    return prompt(band(rpg(f"cloth_{i}"), 150, 6000), 0.04)


def jump(i):
    return mix(
        (0.0, 0, cloth(i + 1)),
        (0.0, -7, speed(step(i), 0.9)),
    )


def double_jump(i):
    return mix(
        (0.0, 0, swish(["knife_slice", "knife_slice_2"][i % 2], 0.62 + 0.05 * i)),
        (0.0, -3, cloth(4 - i)),
    )


def land(i):
    return mix(
        (0.0, 0, speed(kenney(f"impact_soft_heavy_00{i}"), 0.9)),
        (0.0, -5, speed(step(i), 0.8)),
        (0.03, -12, cloth(i % 4 + 1)),
    )


def dash(i):
    air = noise(0.42, 40 + i)
    air *= np.sin(np.pi * np.linspace(0, 1, len(air)) ** 0.45) ** 2
    return mix(
        (0.0, 0, swish("knife_slice_2", 0.52 + 0.06 * i)),
        (0.0, -9, band(air, 180, 1500)),
        (0.0, -8, speed(cloth(i + 2), 0.8)),
    )


def chain_on(i):
    return mix(
        (0.0, 0, band(speed(rpg("metal_latch"), 0.8 + 0.06 * i), 120, 5500)),
        (0.02, -5, band(cut(misc("chain_grind"), 0.05 + 0.1 * i, 0.4 + 0.1 * i), 150, 6000)),
    )


def chain_off(i):
    return mix(
        (0.0, 0, prompt(band(cut(misc("chain_loop"), 0.2 + 0.25 * i, 0.6 + 0.25 * i), 150, 5500), 0.03)),
        (0.0, -4, band(speed(rpg("metal_click"), 0.8), 120, 5500)),
    )


def slam(i):
    return mix(
        (0.0, 0, boom("v7", i % 2 + 1, 0.95 - 0.06 * i, 0.30)),
        (0.0, -4, speed(kenney(f"impact_soft_heavy_00{i}"), 0.7)),
        (0.005, -5, band(speed(kenney(f"impact_mining_00{i}"), 0.62), 60, 5000)),
        *[(t + 0.08, g - 12, x) for t, g, x in rubble(70 + i, 4, 0.3, 0.8, 1.3)],
    )


def crack(i):
    a, b = kenney(f"impact_mining_00{i}"), kenney(f"impact_mining_00{(i + 2) % 5}")
    return mix((0.0, 0, band(a, 350, 7000)), (0.06, -5, band(speed(b, 1.25), 500, 7000)))


def collapse(i):
    return mix(*rubble(10 + i, 6, 0.55), (0.0, -6, boom("v5", i % 2 + 1, 0.8, 0.22)))


def shatter(i):
    return mix(*rubble(20 + i, 10, 1.1, 0.45, 1.0), (0.0, -2, boom("v7", i % 2 + 1, 0.75)))


def hurt(i):
    plate = band(speed(kenney(f"impact_plate_heavy_00{i}"), 0.72), 60, 2600)
    return mix(
        (0.0, 0, speed(kenney(f"impact_punch_heavy_00{i}"), 0.85)),
        (0.0, -7, dying(plate, 0.12)),
        (0.02, -10, cloth(i + 1)),
    )


def death(_):
    plates = [
        (0.10 + 0.17 * i, -9 - 2 * i, band(speed(kenney(f"impact_plate_heavy_00{i}"), 0.6), 60, 2400))
        for i in range(4)
    ]
    toll = dying(speed(tube("C3_f_rr1"), 0.5), 0.9)
    return mix(
        (0.0, 0, boom("v7", 1, 0.7, 0.6)),
        (0.0, -3, speed(kenney("impact_punch_heavy_002"), 0.65)),
        (0.05, -9, band(toll, 60, 1800)),
        *plates,
        *[(t + 0.2, g - 10, x) for t, g, x in rubble(33, 6, 0.9)],
    )


def slash(i):
    return swish(["knife_slice", "knife_slice_2"][i % 2], [0.86, 0.80, 0.95, 0.90][i], 350)


def hit(i):
    ring = band(kenney(f"impact_plate_medium_00{i}"), 180, 3200)
    return mix(
        (0.0, 0, kenney(f"impact_punch_medium_00{i}")),
        (0.0, -5, dying(speed(ring, 0.85), 0.06)),
        (0.0, -9, band(cut(rpg("chop"), 0, 0.2), 300, 5000)),
    )


def kill(i):
    a = speed(kenney(f"impact_plate_heavy_00{i}"), 0.75)
    b = speed(kenney(f"impact_metal_light_00{i}"), 0.7)
    return mix(
        (0.0, 0, speed(kenney(f"impact_punch_heavy_00{i}"), 0.75)),
        (0.0, -5, dying(band(a, 70, 3000), 0.16)),
        (0.0, -8, boom("v5", i % 2 + 1, 1.0, 0.16)),
        (0.13, -13, dying(band(b, 200, 3400), 0.08)),
        (0.22, -16, dying(band(speed(b, 0.85), 200, 3000), 0.08)),
    )


def shoot(i):
    return mix(
        (0.0, 0, speed(kenney(f"impact_wood_medium_00{i}"), 1.1)),
        (0.0, -4, cut(swish("knife_slice", 1.25), 0, 0.16)),
        (0.0, -6, band(speed(rpg("metal_click"), 0.9), 200, 5000)),
    )


def enemy_shoot(i):
    return mix(
        (0.0, 0, speed(kenney(f"impact_wood_light_00{i}"), 0.8)),
        (0.01, -4, cut(swish("knife_slice_2", 0.95), 0, 0.22)),
    )


def telegraph(i):
    return prompt(band(speed(rpg(f"draw_knife_{i + 1}"), 0.9), 250, 7000), 0.09)


def block(i):
    return mix(
        (0.0, 0, dying(speed(anvil(i + 1, 2), 0.92), 0.10)),
        (0.0, -2, dying(kenney(f"impact_metal_medium_00{i}"), 0.08)),
        (0.0, -4, kenney(f"impact_punch_medium_00{i}")),
    )


def shrine(_):
    organ = cut(load(f"{ORGAN}Quiet/NT5_Man3Quiet_A2_rr1.wav"), 0.2, 2.6, 0.5, 1.4)
    return mix(
        (0.0, 0, fade(chime("A4")[: 3 * RATE], 0.002, 1.5)),
        (0.16, -3, fade(chime("E5")[: 3 * RATE], 0.002, 1.5)),
        (0.0, -8, organ),
    )


def gate(_):
    chord = [
        (0.35, -7, cut(load(f"{ORGAN}Quiet/NT5_Man3Quiet_{n}_rr1.wav"), 0.1, 3.4, 0.4, 1.8))
        for n in ("A2", "A3")
    ]
    # One pipe moved to the major third: the way out is the one bright chord.
    third = speed(load(f"{ORGAN}Quiet/NT5_Man3Quiet_C4_rr1.wav"), 2 ** (1 / 12))
    fifth = speed(load(f"{ORGAN}Quiet/NT5_Man3Quiet_D#3_rr1.wav"), 2 ** (1 / 12))
    return mix(
        (0.0, 0, band(speed(rpg("door_open_2"), 0.6), 60, 5000)),
        (0.1, -6, band(speed(rpg("creak_2"), 0.5), 80, 4000)),
        (0.15, -10, band(ratchet(0.3, 1.5, 0.7), 80, 3500)),
        *chord,
        (0.35, -11, cut(third, 0.1, 3.4, 0.5, 1.8)),
        (0.35, -8, cut(fifth, 0.1, 3.4, 0.5, 1.8)),
    )


def swallowed(_):
    return mix(
        (0.0, 0, hiss(1.6, 7, 3200, 700, 0.45)),
        (0.05, -2, band(cut(speed(misc("bubbles"), 0.5), 0, 1.8, 0.01, 0.6), 50, 2600)),
        (0.0, -4, boom("v5", 1, 0.7, 0.3)),
    )


def bell(i):
    low = speed(tube(["C3_f_rr1", "D3_ff_rr1"][i]), [0.45, 0.40][i])
    clang = speed(misc("metal_hit6"), 0.55)
    return mix(
        (0.0, 0, fade(low[: int(4.5 * RATE)], 0.002, 2.5)),
        (0.0, -9, dying(band(clang, 80, 2600), 0.35)),
    )


def burst(i):
    plate = speed(kenney(f"impact_plate_heavy_00{i}"), 0.65)
    return mix(
        (0.0, 0, hiss(0.9, 50 + i, 5200, 900, 0.17)),
        (0.0, -1, boom("v5", i % 2 + 1, 0.9, 0.18)),
        (0.0, -10, dying(band(plate, 70, 2500), 0.12)),
    )


def glass(i):
    n = ["", "3", "5"][i]
    return mix(
        (0.0, 0, band(misc(f"glass_break{n}"), 300, 9000)),
        (0.02, -9, fade(chime("A4")[: int(1.6 * RATE)], 0.01, 1.0)),
    )


def gears(i):
    drum = load(f"{STRUCK}Brake Drum/BrakeDrum1_Hammer_v{i + 1}_rr1_Mid.wav")
    return mix(
        (0.0, 0, band(ratchet(0.2 + 0.8 * i, 1.0 + 0.8 * i, 0.62), 70, 3800)),
        (0.0, -3, band(speed(rpg(f"door_close_{i + 1}"), 0.65), 50, 3500)),
        (0.0, -14, dying(band(speed(drum, 0.55), 80, 2000), 0.15)),
    )


def grind(i):
    """Stone dragged over stone. Long soft ends, so one runs into the next."""
    a = band(speed(misc("brick_scrape"), 0.45), 45, 3000)
    b = band(speed(misc("brick_scrape2"), 0.38), 45, 2200)
    rumble = band(noise(3.0, 90 + i), 32, 85, 3)
    n = int(1.25 * RATE)
    off = int((0.12 + 0.35 * i) * RATE)
    parts = [np.resize(x[off:] if len(x) > off + n else x, n) for x in (a, b, rumble)]
    out = mix(*[(0.0, g, p) for g, p in zip((0, -2, -3), parts)])
    # Evened out: a scrape that surges sounds like a heartbeat when repeated.
    env = np.sqrt(signal.sosfiltfilt(signal.butter(1, 5, fs=RATE, output="sos"), out**2).clip(1e-6))
    return fade(out / (env + 0.15 * env.max()), 0.38, 0.38)


def roar(i):
    a = speed(load(f"O:vowels/a_from_car_rr{i + 1}.wav"), 0.55)
    b = speed(load(f"O:vowels/oo_from_door_rr{i + 1}.wav"), 0.42)
    out = mix(
        (0.0, 0, band(a, 45, 2600)),
        (0.06, -2, band(b, 40, 1800)),
        (0.0, -9, band(noise(2.2, 60 + i), 30, 120, 3)),
    )
    return fade(out[: int(2.6 * RATE)], 0.03, 0.9)


def ui_move(_):
    return prompt(band(speed(rpg("metal_click"), 1.15), 300, 4200), 0.004)


def ui_confirm(_):
    return mix(
        (0.0, 0, band(rpg("metal_latch"), 120, 4500)),
        (0.0, -4, kenney("impact_soft_medium_001")),
    )


def ui_back(_):
    return band(rpg("book_close"), 80, 5000)


# name: (maker, takes, loudness)
EFFECTS = {
    "jump": (jump, 3, -25),
    "double_jump": (double_jump, 3, -22),
    "land": (land, 4, -17),
    "step": (step, 5, -32),
    "dash": (dash, 2, -18),
    "chain_on": (chain_on, 3, -19),
    "chain_off": (chain_off, 3, -21),
    "slam": (slam, 3, -11),
    "crack": (crack, 4, -20),
    "collapse": (collapse, 3, -15),
    "hurt": (hurt, 3, -13),
    "death": (death, 1, -12),
    "slash": (slash, 4, -20),
    "hit": (hit, 5, -15),
    "kill": (kill, 4, -13),
    "shoot": (shoot, 4, -18),
    "enemy_shoot": (enemy_shoot, 4, -19),
    "telegraph": (telegraph, 3, -20),
    "block": (block, 3, -16),
    "shrine": (shrine, 1, -19),
    "gate": (gate, 1, -15),
    "swallowed": (swallowed, 1, -14),
    "bell": (bell, 2, -16),
    "burst": (burst, 3, -15),
    "glass": (glass, 3, -18),
    "shatter": (shatter, 3, -13),
    "gears": (gears, 2, -17),
    "grind": (grind, 3, -20),
    "roar": (roar, 3, -13),
    "ui_move": (ui_move, 1, -30),
    "ui_confirm": (ui_confirm, 1, -23),
    "ui_back": (ui_back, 1, -25),
}

# --- Instruments ------------------------------------------------------------

STRINGS = "V:Strings/"
NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]

# name: (file pattern, notes as labelled, semitones the labels are out by,
#        seconds kept, loudness)
INSTRUMENTS = {
    "bass": (STRINGS + "Solo Contrabass/SusNV/BKCtbss_SusNV_{}_v1_rr1.wav", "E0 G0 A#0 C#2 E1", 12, 7.6, -21),
    "cello": (STRINGS + "Cello Section/susvib/susvib_{}_v1_1.wav", "C1 E1 G1 B1 D2 F2 A2 C3", 12, 7.4, -21),
    "cello_f": (STRINGS + "Cello Section/susvib/susvib_{}_v3_1.wav", "C1 G1 D2 A2 E3", 12, 7.4, -21),
    "viola": (STRINGS + "Viola Section/susvib/ViolaEns_susvib_{}_v1_1.wav", "C2 E2 G2 B2 D3 F3 A3", 12, 7.4, -21),
    "violin": (STRINGS + "Solo Violin/Arco Vib/LLVln_ArcoVib_{}_p.wav", "A3 C4 E4 G4 A4 C5 E5", 0, 3.8, -21),
    "organ": (ORGAN + "Quiet/NT5_Man3Quiet_{}_rr1.wav", "C2 F#2 C3 F#3 C4", 12, 7.4, -21),
    "pedal": (ORGAN + "Quiet Pedal/NT5_PedalQuiet_{}_rr1.wav", "C1 F#1 C2", 12, 7.6, -21),
    "pedal_f": (ORGAN + "Loud Pedal/Rode_Pedal_{}.wav", "C1 F#1 C2 F#2", 0, 7.6, -21),
    "harpsichord": (
        "C:Chordophones/Zithers/Harpsichord, French/Sustains/Harpsi2_Normal_{}_rr1_Main.wav",
        "A#1 D2 F#2 A#2 D3 F#3 A#3 D4",
        12,
        2.6,
        -19,
    ),
    "bell": (STRUCK + "Tubular Bells 1/chimes_{}.wav", "C3_f_rr1 E3_pp_rr1 G#3_p_rr2 C4_p_rr1", 12, 6.0, -20),
    "timpani": (DRUM + "Timpani 1/Hit/Timpani{}_Hit_v3_rr1_Sum.wav", "2 3 4", None, 2.8, -17),
}


# What each drum sounds, in keys. A drum's lowest strong tone is not its loudest,
# so this was worked out from the 2:3:4 spacing of its first three.
DRUMS = {"2": 47.1, "3": 49.1, "4": 52.0}


def midi(label):
    name = label.split("_")[0]
    return NAMES.index(name[:-1]) + 12 * (int(name[-1]) + 1)


def pitch(x, near):
    """MIDI pitch of a steady note: the pitch whose harmonics hold the most."""
    a = x[int(0.25 * RATE) : int(3.0 * RATE)]
    n = 1 << 19
    s = np.abs(np.fft.rfft(a * np.hanning(len(a)), n))
    s /= s.max()
    best = (0.0, 0.0)
    for m in np.arange(near - 1.2, near + 1.2, 0.01):
        f = 440 * 2 ** ((m - 69) / 12)
        score = 0.0
        for h in range(1, 9):
            c, w = f * h * n / RATE, max(f * h * n / RATE * 0.0012, 2)
            if c + w < len(s):
                score += s[int(c - w) : int(c + w) + 1].max() / h**0.3
        best = max(best, (score, m))
    return best[1]


def note(name, label):
    pattern, _, shift, secs, loud = INSTRUMENTS[name]
    x = load(pattern.format(label))
    bowed = pattern.startswith(STRINGS)
    # Bows speak slowly; starting part-way into the swell keeps them in time.
    x = trim(x, -34.0 if not bowed else -17.0 if name == "violin" else -24.0)
    # A tube bell has no true harmonics to measure, so its label is trusted.
    if name == "timpani":
        m = DRUMS[label]
    elif name == "bell":
        m = float(midi(label) + shift)
    else:
        m = pitch(x, midi(label) + shift)
    # Tuned to the nearest key, so the game can work in whole semitones.
    key = round(m)
    x = band(speed(x, 2 ** ((key - m) / 12)) if abs(key - m) > 0.02 else x, 28)
    x = fade(x[: int(secs * RATE)], 0.09 if bowed else 0.004, min(0.6, secs * 0.2))
    return key, m, level(x, loud)


# --- Output -----------------------------------------------------------------


def encode(x, path, quality):
    path.parent.mkdir(parents=True, exist_ok=True)
    cmd = ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(RATE), "-ac", "1"]
    cmd += ["-i", "-", "-c:a", "libvorbis", "-q:a", str(quality), "-map_metadata", "-1"]
    cmd += ["-fflags", "+bitexact", "-flags:a", "+bitexact", str(path)]
    subprocess.run(cmd, check=True, input=x.astype("<f4").tobytes())


def effect(job):
    name, i = job
    make, _, loud = EFFECTS[name]
    x = level(fade(trim(make(i), -58.0)), loud)
    encode(x, OUT / "effects" / f"{name}_{i}.ogg", 3)
    return f"{name}_{i}: {len(x) / RATE:.2f} s, peak {np.abs(x).max():.2f}"


def instrument(job):
    name, label = job
    key, heard, x = note(name, label)
    encode(x, OUT / "notes" / f"{name}_{key}.ogg", 2)
    return f"{name} {label} -> {key} (heard {heard:.2f}), {len(x) / RATE:.2f} s"


def main():
    global cache, known
    cache = Path(sys.argv[1])
    cache.mkdir(parents=True, exist_ok=True)
    only = sys.argv[3] if "--only" in sys.argv else None
    if MANIFEST.exists():
        known = json.loads(MANIFEST.read_text())
    fx = [(n, i) for n, (_, k, _) in EFFECTS.items() for i in range(k)]
    notes = [(n, l) for n, v in INSTRUMENTS.items() for l in v[1].split()]
    failed = []

    def attempt(work):
        make, job = work
        try:
            return make(job)
        except Exception as e:
            failed.append(job)
            return f"FAILED {job}: {e!r}"

    work = [(effect, j) for j in fx] + [(instrument, j) for j in notes]
    with ThreadPoolExecutor(6) as pool:
        for line in pool.map(attempt, [w for w in work if only in (None, w[1][0])]):
            print(line, flush=True)
    if failed:
        sys.exit(f"{len(failed)} failed")
    if not only:
        MANIFEST.write_text(json.dumps(dict(sorted(used.items())), indent=1) + "\n")
    files = list(OUT.rglob("*.ogg"))
    print(f"{len(files)} files, {sum(f.stat().st_size for f in files) / 1e6:.2f} MB")


if __name__ == "__main__":
    main()
