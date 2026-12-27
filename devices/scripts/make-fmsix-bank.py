#!/usr/bin/env python3
"""Writes the Rust FM Six's factory bank, `resources/presets/fmsix.rust.json`.

The bank is built from the instrument's own techniques, never from anyone's patch data: each family
is a recipe (an algorithm, a set of ratios, envelopes and a few moves) with variants that change the
ratios, the brightness, the times and the effects. It is generated once and then judged by ear; the
JSON is what ships. `balance_bank` in `crates/zonus-devices/tests/bank.rs` sets every preset's OUTPUT so
they play at one loudness into `fmsix-outputs.json`; run this script, then the balance, then this
script again (the balance's path must be absolute: the test runs in the crate's folder).

    devices/scripts/make-fmsix-bank.py            # writes the bank, keeping the legacy 32 as they are
    ZONUS_BALANCE_OUT=$PWD/devices/scripts/fmsix-outputs.json cargo test --release -p zonus-devices --test devices balance_bank -- --ignored
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
RES = os.path.join(HERE, "..", "resources", "presets")

TYPES = ["piano", "bell", "pluck", "bass", "pad", "strings", "lead", "organ", "percussion", "fx", "vocal", "arp"]

OP_DEFAULT = dict(coarse=1, fine=0, detune=7, rs=0, vs=0, bp=60, ld=0, rd=0, lc=0, rc=0)
EG_DEFAULT_R = (99, 99, 99, 99)
EG_DEFAULT_L = (99, 99, 99, 0)


class Patch:
    """One preset: a name, its tags and the parameters that differ from the defaults."""

    def __init__(self, name, typ, chars, algo, fb=0, mode=0, porta=0):
        assert typ in TYPES, typ
        self.name, self.typ, self.chars = name, typ, list(chars)
        self.p = {"algo": algo}
        if fb:
            self.p["feedback"] = fb
        if mode:
            self.p["mode"] = mode
        if porta:
            self.p["porta"] = porta
        self.ops = {}

    def op(self, n, level, coarse=1, fine=0, detune=7, r=EG_DEFAULT_R, l=EG_DEFAULT_L, vs=0, rs=0, bp=60, ld=0, rd=0, lc=0, rc=0, wave=0, fixed=None, ams=0, wavex=0, pan=0.0, own_fb=0):
        p = self.p
        k = f"op{n}"
        level = max(0, min(99, level))
        r = tuple(max(0, min(99, x)) for x in r)
        l = tuple(max(0, min(99, x)) for x in l)
        if level != (99 if n == 1 else 0):
            p[k + "level"] = level
        for key, val in (("coarse", coarse), ("fine", fine), ("detune", detune), ("rs", rs), ("vs", vs), ("bp", bp), ("ld", ld), ("rd", rd), ("lc", lc), ("rc", rc)):
            if val != OP_DEFAULT[key]:
                p[k + key] = val
        for i in range(4):
            if r[i] != EG_DEFAULT_R[i]:
                p[f"{k}r{i + 1}"] = r[i]
            if l[i] != EG_DEFAULT_L[i]:
                p[f"{k}l{i + 1}"] = l[i]
        if wave:
            p[k + "wave"] = wave
        if fixed:
            p[k + "fixed"] = 1
            p[k + "fixhz"] = fixed
        if ams:
            p[k + "ams"] = ams
        if wavex:
            p[k + "wavex"] = wavex
        if pan:
            p[k + "pan"] = pan
        if own_fb:
            p[k + "fb"] = own_fb
        self.ops[n] = True
        return self

    def set(self, **kw):
        self.p.update(kw)
        return self

    def pitch(self, rates=(99, 99, 99, 99), levels=(50, 50, 50, 50)):
        for i in range(4):
            if rates[i] != 99:
                self.p[f"pr{i + 1}"] = rates[i]
            if levels[i] != 50:
                self.p[f"pl{i + 1}"] = levels[i]
        return self

    def fx(self, chorus=None, delay=None, reverb=None):
        """chorus (mix, rate, depth, width); delay (mix, ms, feedback, ping-pong 0/1, high cut);
        reverb (mix, size, decay s, damping Hz)."""
        p = self.p
        if chorus:
            p.update(chorusmix=chorus[0], chorusrate=chorus[1], chorusdepth=chorus[2], choruswidth=chorus[3])
        if delay:
            p.update(delaymix=delay[0], delaytime=delay[1], delayfb=delay[2], delaymode=delay[3], delayhc=delay[4])
        if reverb:
            p.update(reverbmix=reverb[0], reverbsize=reverb[1], reverbdecay=reverb[2], reverbdamp=reverb[3])
        return self

    def unison(self, voices, detune=12, spread=0.7):
        self.p.update(unison=voices, unidetune=detune, unispread=spread)
        return self

    def filt(self, mode, cutoff, res=0.1, key=0.0, env=0.0, atk=0.01, dec=0.3, sus=1.0, rel=0.2, vel=0.0, wheel=0.0):
        self.p.update(fltmode=mode, fltcut=cutoff)
        for k, v, d in (("fltres", res, 0.1), ("fltkey", key, 0.0), ("fltenv", env, 0.0), ("fltatk", atk, 0.01), ("fltdec", dec, 0.3), ("fltsus", sus, 1.0), ("fltrel", rel, 0.2), ("fltvel", vel, 0.0), ("fltwheel", wheel, 0.0)):
            if v != d:
                self.p[k] = v
        return self

    def lfo(self, n, wave=0, rate=5.0, fade=0.0, key=0, pitch=0.0, amp=0.0, cut=0.0, bright=0):
        self.p.update({f"lfo{n}wave": wave, f"lfo{n}rate": rate})
        for k, v in (("fade", fade), ("key", key), ("pitch", pitch), ("amp", amp), ("cut", cut), ("bright", bright)):
            if v:
                self.p[f"lfo{n}{k}"] = v
        return self

    def play(self, **kw):
        self.p.update(kw)
        return self

    def done(self):
        # Every operator not given is silent; operator 1 needs saying because its default is loud.
        out = dict(self.p)
        for n in range(1, 7):
            if n not in self.ops and n == 1:
                out["op1level"] = 0
        tags = [self.typ] + self.chars
        return {"name": self.name, "tags": tags, "params": out}


def sustained(rel=60, atk=99):
    return (atk, 99, 99, rel), (99, 99, 99, 0)


def decaying(r2, l2=75, l3=0, rel=60, atk=99):
    return (atk, r2, max(0, r2 - 12), rel), (99, l2, l3, 0)


# ---------------------------------------------------------------------------------------------
# 1. Piano / Keys
# ---------------------------------------------------------------------------------------------
def pianos():
    out = []

    def epiano(name, mod_c, mod_l, decay, vs, fb, chars, fx=None, mod_fine=0, car_detune=8, second_mod=62):
        p = Patch(name, "piano", chars, 5, fb)
        p.op(1, 99, r=(99, decay, decay - 10, 55), l=(99, 82, 58, 0), vs=vs, rs=2)
        p.op(2, mod_l, coarse=mod_c, fine=mod_fine, r=(99, decay + 8, 30, 60), l=(99, 52, 0, 0), vs=min(7, vs + 1), rs=2)
        p.op(3, 90, detune=car_detune, r=(99, decay - 6, decay - 14, 55), l=(99, 78, 52, 0), vs=vs, rs=2)
        p.op(4, second_mod, r=(99, decay, 25, 60), l=(99, 70, 38, 0), vs=vs)
        if fx:
            p.fx(**fx)
        return p.done()

    rows = [
        ("Tine Electric Piano", 14, 78, 38, 4, 3, ["warm", "vintage"], dict(chorus=(0.3, 0.6, 0.5, 0.6))),
        ("Soft Tine", 7, 60, 34, 3, 2, ["warm", "subtle"], dict(reverb=(0.15, 1.0, 1.5, 6000))),
        ("Bright Tine", 14, 90, 42, 5, 4, ["bright", "clean"], dict(chorus=(0.25, 0.7, 0.4, 0.7))),
        ("Wurly Bite", 3, 82, 40, 6, 5, ["aggressive", "vintage"], None),
        ("Glass Electric Piano", 21, 72, 36, 4, 3, ["bright", "modern"], dict(reverb=(0.2, 1.2, 2.0, 8000))),
        ("Mellow Rhodes", 1, 70, 32, 3, 2, ["warm", "lush"], dict(chorus=(0.4, 0.5, 0.6, 0.8), reverb=(0.18, 1.2, 1.8, 5000))),
        ("Stage Electric Piano", 14, 84, 40, 5, 3, ["clean", "tight"], dict(delay=(0.12, 280, 0.25, 0, 8000))),
        ("Dyno Tone", 5, 76, 37, 4, 4, ["vintage", "warm"], dict(chorus=(0.35, 0.8, 0.5, 0.5))),
    ]
    for r in rows:
        name, mc, ml, dec, vs, fb, chars, fx = r
        out.append(epiano(name, mc, ml, dec, vs, fb, chars, fx))

    def clav(name, ratio, bright, chars, fx=None):
        p = Patch(name, "piano", chars, 3, 3)
        p.op(1, 99, r=(99, 62, 55, 80), l=(99, 70, 40, 0), vs=4, rs=3)
        p.op(2, bright, coarse=ratio, r=(99, 75, 50, 85), l=(99, 40, 15, 0), vs=5)
        p.op(3, 85, coarse=2, r=(99, 70, 52, 85), l=(99, 60, 30, 0), vs=3)
        p.op(4, bright - 18, coarse=1, r=(99, 70, 40, 85), l=(99, 50, 0, 0))
        if fx:
            p.fx(**fx)
        out.append(p.done())

    clav("Funk Clav", 3, 80, ["tight", "aggressive"], dict(delay=(0.1, 190, 0.2, 0, 6000)))
    clav("Soft Clav", 2, 62, ["warm", "subtle"])
    clav("Bright Clav", 5, 88, ["bright", "aggressive"])

    def harpsi(name, bright, chars, fx=None):
        p = Patch(name, "piano", chars, 5, 5)
        for car, mod in ((1, 2), (3, 4), (5, 6)):
            c = {1: 1, 3: 2, 5: 4}[car]
            p.op(car, 99 if car == 1 else 84, coarse=c, r=(99, 56, 48, 88), l=(99, 72, 40, 0), vs=3, rs=3)
            p.op(mod, bright - (0 if car == 1 else 12), coarse=1 if car != 5 else 2, r=(99, 80, 60, 90), l=(99, 35, 8, 0))
        if fx:
            p.fx(**fx)
        out.append(p.done())

    harpsi("Harpsichord Pair", 70, ["bright", "vintage"], dict(reverb=(0.2, 1.3, 2.2, 7000)))
    harpsi("Spinet", 56, ["tight", "vintage"])

    def honky(name, spread, chars):
        p = Patch(name, "piano", chars, 5, 4)
        p.op(1, 99, r=(99, 40, 30, 55), l=(99, 80, 55, 0), vs=4, rs=2)
        p.op(2, 70, coarse=2, r=(99, 52, 28, 60), l=(99, 45, 5, 0), vs=5)
        p.op(3, 96, detune=7 + spread, r=(99, 42, 30, 55), l=(99, 78, 54, 0), vs=4, rs=2)
        p.op(4, 66, coarse=2, r=(99, 52, 28, 60), l=(99, 40, 5, 0), vs=5)
        p.fx(chorus=(0.2, 0.5, 0.4, 0.5), reverb=(0.12, 1.0, 1.2, 6000))
        out.append(p.done())

    honky("Upright Piano", 2, ["warm", "clean"])
    honky("Honky Tonk", 6, ["vintage", "aggressive"])

    p = Patch("Toy Piano", "piano", ["bright", "lofi"], 5, 0)
    p.op(1, 99, coarse=2, r=(99, 56, 46, 90), l=(99, 82, 36, 0), vs=2)
    p.op(2, 62, coarse=7, fine=40, r=(99, 85, 60, 90), l=(99, 40, 0, 0))
    p.op(3, 80, coarse=4, r=(99, 78, 60, 90), l=(99, 50, 10, 0))
    p.op(4, 50, coarse=11, r=(99, 88, 60, 90), l=(99, 30, 0, 0))
    out.append(p.done())
    p = Patch("Felt Piano", "piano", ["warm", "subtle"], 5, 2)
    p.op(1, 99, r=(80, 36, 28, 50), l=(99, 78, 52, 0), vs=5, rs=1)
    p.op(2, 50, coarse=1, r=(90, 44, 25, 55), l=(99, 40, 0, 0), vs=6)
    p.op(3, 84, detune=9, r=(80, 36, 28, 50), l=(99, 72, 48, 0), vs=5)
    p.op(4, 44, coarse=1, r=(90, 44, 25, 55), l=(99, 36, 0, 0), vs=6)
    p.fx(reverb=(0.25, 1.3, 2.4, 4500))
    out.append(p.done())
    p = Patch("Pianet", "piano", ["clean", "vintage"], 5, 3)
    p.op(1, 99, r=(99, 58, 48, 70), l=(99, 70, 44, 0), vs=4, rs=3)
    p.op(2, 74, coarse=4, r=(99, 70, 45, 72), l=(99, 38, 0, 0), vs=5)
    p.op(3, 86, coarse=2, r=(99, 60, 46, 72), l=(99, 64, 34, 0), vs=3)
    p.op(4, 58, coarse=3, r=(99, 72, 45, 75), l=(99, 34, 0, 0))
    p.fx(chorus=(0.2, 1.0, 0.3, 0.5))
    out.append(p.done())
    return out


# ---------------------------------------------------------------------------------------------
# 2. Bell / Mallet  (inharmonic ratios: a coarse and a fine that are not whole)
# ---------------------------------------------------------------------------------------------
def bells():
    out = []

    def bell(name, ratios, decay, chars, fb=0, fx=None, vs=3, bright=76):
        p = Patch(name, "bell", chars, 5, fb)
        (c1, f1), (c2, f2), (c3, f3) = ratios
        # three carriers (1, 3, 5), each with a modulator that gives it its inharmonic edge.
        p.op(1, 99, coarse=c1, fine=f1, r=(99, decay, decay - 8, 40), l=(99, 80, 60, 0), vs=vs, rs=2)
        p.op(2, bright, coarse=c2, fine=f2, r=(99, decay + 6, 40, 50), l=(99, 55, 10, 0), vs=vs + 1)
        p.op(3, 78, coarse=c2, fine=f1, r=(99, decay - 4, decay - 12, 40), l=(99, 70, 40, 0), vs=vs)
        p.op(4, bright - 14, coarse=c3, fine=f3, r=(99, decay + 4, 30, 50), l=(99, 40, 0, 0))
        p.op(5, 62, coarse=c3, fine=f2, r=(99, decay - 8, decay - 16, 40), l=(99, 60, 30, 0), vs=vs)
        p.op(6, 45, coarse=c1, fine=f3, r=(99, decay + 10, 40, 60), l=(99, 36, 0, 0))
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Glass Bell Chime", ((1, 0), (3, 50), (7, 0)), 24, ["bright", "clean"], 3, dict(reverb=(0.3, 1.5, 3.5, 9000))),
        ("Tubular Hall", ((1, 0), (3, 56), (5, 14)), 20, ["lush", "warm"], 2, dict(reverb=(0.35, 1.8, 4.5, 6500))),
        ("Church Bell", ((1, 0), (2, 40), (6, 0)), 18, ["dark", "lush"], 4, dict(reverb=(0.4, 2.0, 5.0, 5000))),
        ("Crystal Drop", ((2, 0), (5, 10), (9, 0)), 28, ["bright", "subtle"], 1, dict(delay=(0.2, 330, 0.4, 1, 9000), reverb=(0.25, 1.4, 3.0, 9000))),
        ("Music Box Comb", ((4, 0), (7, 0), (11, 0)), 40, ["bright", "tight"], 0, dict(reverb=(0.18, 1.0, 1.8, 8000))),
        ("Handbell", ((3, 0), (4, 50), (8, 0)), 30, ["clean", "bright"], 2, None),
        ("Gamelan Gong", ((1, 0), (2, 70), (3, 0)), 14, ["dark", "lush"], 5, dict(reverb=(0.3, 1.8, 4.0, 4500))),
        ("Wind Chime", ((6, 0), (9, 50), (13, 0)), 26, ["bright", "wide"], 0, dict(chorus=(0.4, 0.3, 0.7, 1.0), reverb=(0.35, 1.6, 4.0, 10000))),
        ("Celesta", ((4, 0), (1, 0), (7, 0)), 44, ["clean", "subtle"], 0, dict(reverb=(0.2, 1.2, 2.2, 8000))),
        ("Cowbell", ((2, 0), (1, 50), (4, 0)), 60, ["tight", "aggressive"], 3, None),
        ("Steel Pan Bell", ((1, 0), (2, 0), (4, 0)), 36, ["warm", "vintage"], 2, dict(chorus=(0.25, 0.4, 0.5, 0.5))),
        ("Bowl Strike", ((2, 40), (3, 0), (6, 10)), 16, ["dark", "subtle"], 1, dict(reverb=(0.3, 1.6, 4.5, 5500))),
    ]
    for name, ratios, dec, chars, fb, fx in spec:
        out.append(bell(name, ratios, dec, chars, fb, fx))

    def mallet(name, ratio, decay, chars, fx=None, hard=70):
        p = Patch(name, "bell", chars, 5, 0)
        p.op(1, 99, coarse=ratio[0], r=(99, decay, decay - 12, 70), l=(99, 70, 30, 0), vs=3, rs=3)
        p.op(2, hard, coarse=ratio[1], fine=ratio[2], r=(99, decay + 18, 40, 80), l=(99, 40, 0, 0), vs=5)
        p.op(3, 66, coarse=ratio[0] * 2, r=(99, decay + 8, decay - 4, 70), l=(99, 50, 10, 0), vs=2)
        p.op(4, hard - 22, coarse=ratio[1] + 3, r=(99, decay + 20, 40, 80), l=(99, 30, 0, 0))
        if fx:
            p.fx(**fx)
        out.append(p.done())

    mallet("Marimba Soft", (1, 4, 0), 52, ["warm", "tight"], dict(reverb=(0.18, 1.0, 1.4, 6000)))
    mallet("Vibraphone Motor", (1, 3, 0), 30, ["vintage", "warm"], dict(chorus=(0.5, 5.0, 0.6, 0.5), reverb=(0.2, 1.2, 2.2, 7000)))
    mallet("Xylophone Bright", (2, 6, 0), 52, ["bright", "tight"], None, 82)
    mallet("Kalimba Thumb", (2, 5, 20), 44, ["warm", "subtle"], dict(reverb=(0.18, 1.0, 1.6, 6000)))
    mallet("Glockenspiel Sparkle", (4, 9, 0), 40, ["bright", "clean"], dict(reverb=(0.22, 1.3, 2.4, 9000)), 74)
    return out


# ---------------------------------------------------------------------------------------------
# 3. Pluck
# ---------------------------------------------------------------------------------------------
def plucks():
    out = []

    def pluck(name, ratio, decay, bright, chars, algo=5, fb=2, fx=None, vs=4, mod2=0):
        p = Patch(name, "pluck", chars, algo, fb)
        p.op(1, 99, r=(99, decay, decay - 10, 66), l=(99, 62, 24, 0), vs=vs, rs=3)
        p.op(2, bright, coarse=ratio, r=(99, decay + 14, 45, 78), l=(99, 36, 0, 0), vs=min(7, vs + 2))
        p.op(3, 74, coarse=2, r=(99, decay + 2, decay - 8, 70), l=(99, 50, 14, 0), vs=vs)
        p.op(4, bright - 20 if bright > 30 else 0, coarse=3 if not mod2 else mod2, r=(99, decay + 16, 40, 80), l=(99, 30, 0, 0))
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Nylon Guitar", 1, 44, 66, ["warm", "subtle"], dict(reverb=(0.18, 1.0, 1.4, 6000))),
        ("Steel String", 2, 40, 74, ["bright", "clean"], dict(reverb=(0.2, 1.1, 1.6, 7500))),
        ("Koto Pluck", 4, 50, 78, ["clean", "tight"], dict(reverb=(0.22, 1.2, 2.0, 7000))),
        ("Harp Run", 1, 46, 58, ["lush", "clean"], dict(chorus=(0.2, 0.5, 0.4, 0.8), reverb=(0.3, 1.5, 3.0, 8000))),
        ("Pizzicato", 1, 66, 52, ["tight", "clean"], None),
        ("Banjo Pick", 3, 52, 80, ["bright", "aggressive"], None),
        ("Mandolin Tremolo", 2, 38, 70, ["bright", "vintage"], dict(delay=(0.14, 120, 0.3, 0, 7000))),
        ("Sitar Buzz", 5, 34, 86, ["aggressive", "vintage"], dict(reverb=(0.2, 1.1, 1.8, 6000))),
        ("Dulcimer", 3, 42, 68, ["warm", "bright"], dict(chorus=(0.25, 0.6, 0.5, 0.7), reverb=(0.2, 1.2, 2.0, 7000))),
        ("Ukulele", 1, 56, 60, ["warm", "tight"], None),
        ("Muted Guitar", 1, 62, 56, ["dark", "tight"], None),
        ("Oud", 2, 36, 72, ["warm", "vintage"], dict(reverb=(0.2, 1.2, 1.8, 5500))),
        ("Kora Shimmer", 2, 40, 62, ["bright", "wide"], dict(chorus=(0.3, 0.6, 0.6, 1.0), delay=(0.16, 240, 0.35, 1, 8000))),
        ("Hammer Dulcimer Soft", 3, 48, 58, ["subtle", "warm"], dict(reverb=(0.3, 1.3, 2.6, 5500))),
        ("Plucked Glass", 7, 46, 70, ["bright", "modern"], dict(reverb=(0.25, 1.3, 2.6, 9000))),
        ("Bouzouki", 2, 42, 76, ["bright", "vintage"], dict(delay=(0.1, 200, 0.25, 0, 7000))),
        ("Wood Block Pluck", 3, 70, 60, ["tight", "dark"], None),
    ]
    for n, r, d, b, c, fx in spec:
        out.append(pluck(n, r, d, b, c, fx=fx))
    return out


# ---------------------------------------------------------------------------------------------
# 4. Bass
# ---------------------------------------------------------------------------------------------
def basses():
    out = []

    def bass(name, mod_c, mod_l, decay, sustain, chars, algo=1, fb=4, vs=4, fx=None, glide=0, mode=0, flt=None, car_c=1, sub=0):
        p = Patch(name, "bass", chars, algo, fb, mode, glide)
        p.op(1, 99, coarse=car_c, r=(99, decay, decay - 6, 62), l=(99, 85, sustain, 0), vs=vs, rs=1)
        p.op(2, mod_l, coarse=mod_c, r=(99, decay + 10, 40, 70), l=(99, 40, 4 if sustain else 0, 0), vs=min(7, vs + 2))
        if sub:
            p.op(3, sub, coarse=0, r=(99, 99, 99, 62), l=(99, 99, 99, 0))
        p.op(4, 60, coarse=1, r=(99, decay + 12, 40, 70), l=(99, 36, 0, 0))
        p.op(5, 55, coarse=1, r=(99, decay + 10, 40, 70), l=(99, 40, 0, 0))
        p.op(6, 0)
        if flt:
            p.filt(*flt[0], **flt[1])
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Slap Fingered", 3, 82, 56, 20, ["tight", "aggressive"], dict(), {}),
        ("Deep Sine Sub", 1, 20, 90, 90, ["dark", "clean"], dict(sub=80, vs=2), {}),
        ("Fretless Hum", 1, 60, 80, 66, ["warm", "vintage"], dict(fb=3, glide=10, mode=1), {}),
        ("Synth Bass Classic", 2, 78, 66, 40, ["modern", "tight"], dict(), {}),
        ("Rubber Bass", 4, 70, 58, 30, ["tight", "vintage"], dict(fb=5), {}),
        ("Growl Bass", 5, 88, 84, 70, ["aggressive", "dark"], dict(fb=6), dict(fx=dict(chorus=(0.15, 0.4, 0.4, 0.3)))),
        ("Pick Bass", 3, 76, 50, 10, ["bright", "tight"], dict(), {}),
        ("Wobble Sub", 1, 70, 92, 80, ["modern", "aggressive"], dict(fb=5, sub=70), {}),
        ("Upright Thump", 1, 54, 60, 12, ["warm", "subtle"], dict(vs=5), dict(fx=dict(reverb=(0.1, 0.8, 0.9, 4500)))),
        ("Electric Bass Warm", 2, 66, 70, 55, ["warm", "clean"], dict(), {}),
        ("Digital Bass", 7, 84, 62, 22, ["modern", "bright"], dict(fb=4), {}),
        ("Acid Squelch", 3, 90, 92, 84, ["aggressive", "modern"], dict(mode=1, glide=18, fb=6), {}),
        ("Reese Detune", 1, 66, 92, 86, ["dark", "wide"], dict(fb=3, sub=60), dict(fx=dict(chorus=(0.4, 0.3, 0.7, 1.0)))),
        ("Moog-ish Round", 1, 60, 88, 76, ["warm", "vintage"], dict(fb=2), {}),
        ("Plucked Sub", 1, 42, 66, 8, ["dark", "tight"], dict(), {}),
        ("Octave Bass", 2, 60, 80, 70, ["bright", "clean"], dict(car_c=2, sub=70), {}),
        ("Dirty Square", 6, 80, 90, 84, ["aggressive", "lofi"], dict(fb=7), {}),
    ]
    for name, mc, ml, dec, sus, chars, kw, extra in spec:
        kw = dict(kw)
        kw.update(extra)
        out.append(bass(name, mc, ml, dec, sus, chars, **kw))
    return out


# ---------------------------------------------------------------------------------------------
# 5. Pad
# ---------------------------------------------------------------------------------------------
def pads():
    out = []

    def pad(name, ratios, atk, rel, bright, chars, uni=3, fx=None, lfo=None, fb=3, flt=None):
        p = Patch(name, "pad", chars, 5, fb)
        (c1, c3, c5) = ratios
        for car, mod, c, d in ((1, 2, c1, 7), (3, 4, c3, 8), (5, 6, c5, 6)):
            p.op(car, 90, coarse=c, detune=d, r=(atk, 70, 95, rel), l=(99, 99, 96, 0), vs=2)
            p.op(mod, bright, coarse=1, r=(max(0, atk - 8), 60, 90, rel), l=(99, 90, 70, 0))
        p.unison(uni, 10, 0.8)
        if lfo:
            p.lfo(1, **lfo)
        if flt:
            p.filt(*flt[0], **flt[1])
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Slow Glass Pad", (1, 2, 1), 26, 30, 40, ["bright", "lush"], dict(chorus=(0.4, 0.4, 0.6, 1.0), reverb=(0.35, 1.8, 5.0, 8000))),
        ("Warm Strata", (1, 1, 2), 34, 34, 28, ["warm", "lush"], dict(chorus=(0.45, 0.35, 0.7, 1.0), reverb=(0.3, 1.6, 4.0, 5000))),
        ("Dark Drift", (1, 1, 1), 30, 28, 22, ["dark", "subtle"], dict(reverb=(0.4, 2.0, 6.0, 3500))),
        ("Choir Air", (1, 2, 3), 36, 36, 34, ["lush", "wide"], dict(chorus=(0.4, 0.3, 0.8, 1.0), reverb=(0.4, 2.0, 5.0, 6500))),
        ("Shimmer Bed", (2, 1, 4), 28, 26, 50, ["bright", "wide"], dict(chorus=(0.35, 0.5, 0.6, 1.0), delay=(0.2, 420, 0.5, 1, 9000), reverb=(0.4, 2.0, 6.0, 9000))),
        ("Analog-ish Pad", (1, 1, 1), 40, 40, 20, ["vintage", "warm"], dict(chorus=(0.5, 0.5, 0.5, 0.8))),
        ("Ocean Swell", (1, 2, 1), 22, 24, 36, ["lush", "subtle"], dict(reverb=(0.45, 2.2, 7.0, 6000))),
        ("Cold Space", (1, 3, 2), 32, 30, 44, ["dark", "modern"], dict(delay=(0.2, 500, 0.45, 1, 7000), reverb=(0.4, 2.2, 7.0, 7000))),
        ("Velvet Morning", (1, 1, 2), 38, 38, 26, ["warm", "subtle"], dict(chorus=(0.35, 0.3, 0.6, 0.9), reverb=(0.3, 1.5, 3.5, 5000))),
        ("Pulse Bed", (1, 2, 1), 40, 44, 32, ["modern", "tight"], dict(chorus=(0.3, 0.6, 0.5, 0.8), reverb=(0.25, 1.4, 3.0, 6000))),
        ("Cathedral Pad", (1, 2, 3), 30, 30, 30, ["lush", "dark"], dict(reverb=(0.5, 2.4, 9.0, 5000))),
        ("Evolving Pad", (1, 2, 1), 30, 32, 38, ["modern", "wide"], dict(chorus=(0.4, 0.4, 0.6, 1.0), reverb=(0.35, 1.8, 5.0, 7000))),
        ("Sweet Pad", (1, 1, 2), 36, 34, 24, ["warm", "lush"], dict(chorus=(0.4, 0.45, 0.6, 1.0), reverb=(0.28, 1.5, 3.5, 6000))),
        ("Bowed Glass", (2, 1, 3), 34, 34, 42, ["bright", "subtle"], dict(reverb=(0.35, 1.8, 5.0, 8000))),
        ("Night Flight", (1, 1, 1), 30, 30, 30, ["dark", "wide"], dict(chorus=(0.3, 0.3, 0.7, 1.0), delay=(0.18, 380, 0.4, 1, 6000), reverb=(0.4, 2.0, 6.0, 5000))),
        ("Hollow Pad", (1, 3, 1), 36, 36, 18, ["subtle", "vintage"], dict(chorus=(0.3, 0.5, 0.5, 0.8))),
        ("Breath Pad", (1, 2, 1), 28, 28, 30, ["subtle", "warm"], dict(reverb=(0.3, 1.5, 3.5, 5000))),
    ]
    for n, r, a, rel, b, c, fx in spec:
        out.append(pad(n, r, a, rel, b, c, fx=fx))
    return out


# ---------------------------------------------------------------------------------------------
# 6. Strings / Brass
# ---------------------------------------------------------------------------------------------
def strings_brass():
    out = []

    def strings(name, atk, rel, bright, chars, uni=3, fx=None):
        p = Patch(name, "strings", chars, 5, 3)
        for car, mod, c, d in ((1, 2, 1, 7), (3, 4, 1, 9), (5, 6, 2, 5)):
            p.op(car, 92, coarse=c, detune=d, r=(atk, 80, 95, rel), l=(99, 99, 97, 0), vs=2, rs=2)
            p.op(mod, bright, coarse=1, fine=0, r=(atk - 6, 70, 92, rel), l=(99, 95, 80, 0), vs=3)
        p.unison(uni, 9, 0.9)
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Ensemble Strings", 48, 50, 30, ["warm", "lush"], dict(chorus=(0.4, 0.5, 0.5, 1.0), reverb=(0.25, 1.5, 3.0, 6000))),
        ("Soft Strings", 40, 48, 22, ["warm", "subtle"], dict(reverb=(0.3, 1.5, 3.0, 5500))),
        ("Bright Strings", 56, 52, 40, ["bright", "clean"], dict(chorus=(0.3, 0.5, 0.4, 0.8), reverb=(0.2, 1.4, 2.4, 8000))),
        ("Slow Bowed", 34, 44, 26, ["lush", "dark"], dict(reverb=(0.3, 1.6, 3.5, 5000))),
        ("Cello Ensemble", 52, 54, 28, ["warm", "dark"], dict(reverb=(0.25, 1.4, 2.6, 4500))),
    ]
    for n, a, rel, b, c, fx in spec:
        out.append(strings(n, a, rel, b, c, fx=fx))

    def brass(name, atk, bright, chars, algo=22, fb=5, vs=5, fx=None, uni=1, fltm=None):
        p = Patch(name, "strings", chars, algo, fb)
        p.op(1, 98, r=(atk, 90, 95, 70), l=(99, 99, 92, 0), vs=vs, rs=2)
        p.op(2, bright, coarse=1, r=(atk - 12, 80, 90, 70), l=(99, 86, 60, 0), vs=min(7, vs + 1))
        p.op(3, 94, detune=8, r=(atk, 90, 95, 70), l=(99, 99, 92, 0), vs=vs)
        p.op(4, 90, detune=6, r=(atk, 90, 95, 70), l=(99, 99, 90, 0), vs=vs)
        p.op(5, 0)
        p.op(6, bright - 6, coarse=1, r=(atk - 14, 80, 88, 70), l=(99, 86, 56, 0), vs=min(7, vs + 1))
        if uni > 1:
            p.unison(uni, 8, 0.7)
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Big Brass Section", 80, 78, ["bright", "aggressive"], dict(reverb=(0.2, 1.2, 2.0, 7000)), 2),
        ("Swelling Horns", 62, 70, ["lush", "warm"], dict(reverb=(0.25, 1.4, 2.6, 6000)), 2),
        ("Soft Horns", 70, 56, ["warm", "subtle"], dict(reverb=(0.25, 1.3, 2.2, 5000)), 1),
        ("Tight Stabs", 99, 86, ["tight", "aggressive"], dict(delay=(0.1, 200, 0.2, 0, 7000)), 1),
        ("Horn Solo", 66, 52, ["warm", "dark"], dict(reverb=(0.3, 1.5, 3.0, 4500)), 1),
        ("Trombone Pair", 74, 66, ["warm", "vintage"], dict(reverb=(0.2, 1.2, 2.0, 5500)), 2),
        ("Flugel Lead Line", 72, 60, ["bright", "subtle"], None, 1),
        ("Analog Brass", 58, 74, ["vintage", "lush"], dict(chorus=(0.3, 0.5, 0.5, 0.8), reverb=(0.2, 1.3, 2.2, 6000)), 3),
        ("Fanfare", 90, 82, ["bright", "clean"], dict(reverb=(0.3, 1.5, 3.0, 7500)), 2),
        ("Muted Trumpet", 84, 50, ["tight", "vintage"], None, 1),
        ("Low Brass", 60, 64, ["dark", "warm"], dict(reverb=(0.2, 1.3, 2.2, 4500)), 2),
        ("Horn Pad", 50, 58, ["lush", "warm"], dict(chorus=(0.3, 0.4, 0.5, 0.9), reverb=(0.3, 1.6, 3.5, 5500)), 3),
    ]
    for n, a, b, c, fx, u in spec:
        out.append(brass(n, a, b, c, fx=fx, uni=u))
    return out


# ---------------------------------------------------------------------------------------------
# 7. Lead
# ---------------------------------------------------------------------------------------------
def leads():
    out = []

    def lead(name, mod_c, mod_l, chars, mode=1, glide=14, fb=5, vib=0.25, fx=None, algo=1, flt=None, fade=0.4):
        p = Patch(name, "lead", chars, algo, fb, mode, glide)
        p.op(1, 99, r=(96, 90, 95, 72), l=(99, 99, 94, 0), vs=3, rs=1)
        p.op(2, mod_l, coarse=mod_c, r=(96, 80, 90, 72), l=(99, 88, 62, 0), vs=4)
        p.op(3, 60, coarse=1, r=(96, 90, 95, 72), l=(99, 99, 90, 0))
        p.op(4, 0)
        p.op(5, 66, coarse=1, r=(96, 80, 90, 72), l=(99, 90, 60, 0))
        p.op(6, 0)
        p.lfo(1, wave=0, rate=5.2, fade=fade, pitch=vib)
        p.set(mwvibrato=1.2)
        if flt:
            p.filt(*flt[0], **flt[1])
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Sine Lead", 1, 62, ["clean", "subtle"], 1, 14, 3, 0.2, dict(delay=(0.14, 360, 0.35, 0, 7000), reverb=(0.18, 1.2, 2.0, 7000))),
        ("Saw-ish Lead", 1, 84, ["bright", "aggressive"], 1, 12, 7, 0.25, dict(delay=(0.12, 300, 0.3, 0, 7000))),
        ("Square-ish Lead", 2, 78, ["aggressive", "modern"], 1, 10, 6, 0.2, dict(reverb=(0.15, 1.0, 1.6, 7000))),
        ("Soft Flute Lead", 1, 40, ["warm", "subtle"], 2, 24, 2, 0.35, dict(reverb=(0.25, 1.4, 2.4, 6000))),
        ("Bright Pluck Lead", 3, 80, ["bright", "tight"], 1, 6, 5, 0.1, dict(delay=(0.2, 340, 0.4, 1, 8000))),
        ("Whistle Lead", 1, 30, ["clean", "bright"], 2, 30, 1, 0.5, dict(reverb=(0.2, 1.3, 2.2, 8000))),
        ("Sync-ish Lead", 4, 86, ["aggressive", "modern"], 1, 8, 7, 0.1, dict(delay=(0.12, 280, 0.3, 0, 7000))),
        ("Vintage Mono", 1, 70, ["vintage", "warm"], 1, 18, 4, 0.25, dict(chorus=(0.2, 0.5, 0.4, 0.5))),
        ("Singing Lead", 1, 56, ["lush", "warm"], 2, 26, 3, 0.4, dict(delay=(0.16, 380, 0.4, 1, 6500), reverb=(0.25, 1.5, 3.0, 6000))),
        ("Glass Lead", 2, 60, ["bright", "clean"], 1, 12, 4, 0.2, dict(reverb=(0.2, 1.3, 2.4, 9000))),
        ("Reed Lead", 3, 70, ["vintage", "aggressive"], 1, 10, 5, 0.3, None),
        ("Portamento Sweep", 1, 70, ["modern", "lush"], 2, 40, 4, 0.2, dict(delay=(0.14, 330, 0.3, 0, 7000))),
        ("Octave Lead", 2, 66, ["bright", "clean"], 1, 12, 3, 0.2, dict(reverb=(0.15, 1.1, 1.8, 7000))),
        ("Hollow Lead", 3, 46, ["dark", "subtle"], 1, 14, 2, 0.2, dict(reverb=(0.2, 1.2, 2.0, 5000))),
        ("Fuzz Lead", 1, 90, ["aggressive", "lofi"], 1, 10, 7, 0.15, None),
        ("Space Lead", 1, 72, ["modern", "wide"], 2, 28, 4, 0.3, dict(chorus=(0.3, 0.4, 0.6, 1.0), delay=(0.22, 420, 0.5, 1, 7500), reverb=(0.3, 1.8, 4.0, 7000))),
        ("Mellow Mono", 1, 48, ["warm", "subtle"], 2, 18, 2, 0.3, dict(reverb=(0.18, 1.2, 2.0, 5500))),
    ]
    for n, mc, ml, c, mode, gl, fb, vib, fx in spec:
        out.append(lead(n, mc, ml, c, mode, gl, fb, vib, fx))
    return out


# ---------------------------------------------------------------------------------------------
# 8. Organ (additive: algorithm 32, drawbar levels by ratio)
# ---------------------------------------------------------------------------------------------
def organs():
    out = []
    # drawbar footages as ratios: 16' 5-1/3' 8' 4' 2-2/3' 2' (0.5, 1.5->coarse 1 fine 50, 1, 2, 3, 4)
    BARS = [(0, 0), (1, 50), (1, 0), (2, 0), (3, 0), (4, 0)]

    def organ(name, levels, chars, perc=0, fb=0, fx=None, rot=0.0, gate=(99, 99, 99, 80)):
        p = Patch(name, "organ", chars, 32, fb)
        for i, (lv, (c, f)) in enumerate(zip(levels, BARS)):
            p.op(i + 1, lv, coarse=c, fine=f, r=gate, l=(99, 99, 99, 0), rs=0)
        if perc:
            # a percussive attack on the 2nd harmonic: a quick decaying boost
            p.op(4, levels[3], coarse=2, r=(99, 70, 99, 80), l=(99, 99, 99, 0))
        if rot:
            p.lfo(1, wave=0, rate=rot, pitch=0.04, amp=0.0)
        if fx:
            p.fx(**fx)
        return p.done()

    spec = [
        ("Full Drawbars", (99, 80, 99, 90, 70, 60), ["warm", "vintage"], dict(chorus=(0.3, 6.0, 0.4, 0.8), reverb=(0.15, 1.0, 1.4, 5500))),
        ("Jazz Organ 888", (99, 99, 99, 0, 0, 0), ["warm", "clean"], dict(chorus=(0.25, 5.5, 0.4, 0.8))),
        ("Percussive Organ", (0, 0, 99, 80, 80, 0), ["tight", "bright"], dict()),
        ("Rock Organ", (99, 70, 99, 99, 80, 99), ["aggressive", "vintage"], dict(chorus=(0.35, 6.5, 0.5, 0.8), delay=(0.1, 180, 0.2, 0, 6000))),
        ("Soft Flute Organ", (0, 0, 90, 0, 60, 0), ["subtle", "warm"], dict(reverb=(0.2, 1.2, 2.0, 5000))),
        ("Church Pipes", (99, 0, 99, 99, 0, 80), ["lush", "dark"], dict(reverb=(0.4, 2.2, 6.0, 4500))),
        ("Reed Organ", (70, 0, 99, 60, 0, 90), ["vintage", "warm"], dict(reverb=(0.2, 1.3, 2.2, 4500))),
        ("Gospel Swell", (99, 60, 99, 99, 60, 60), ["lush", "warm"], dict(chorus=(0.4, 6.0, 0.5, 0.9), reverb=(0.25, 1.4, 2.6, 5500))),
        ("Theatre Tibia", (90, 0, 99, 0, 0, 70), ["vintage", "lush"], dict(chorus=(0.3, 5.0, 0.5, 0.8), reverb=(0.3, 1.5, 3.0, 5000))),
        ("Bright Combo", (0, 60, 99, 99, 99, 99), ["bright", "tight"], dict(chorus=(0.25, 6.0, 0.3, 0.7))),
        ("Hollow Drawbars", (99, 0, 0, 0, 0, 0), ["dark", "subtle"], dict()),
        ("Pipe Mixture", (80, 0, 99, 80, 80, 99), ["bright", "clean"], dict(reverb=(0.35, 1.8, 4.0, 6500))),
        ("Garage Organ", (70, 50, 99, 80, 0, 99), ["lofi", "aggressive"], dict(delay=(0.12, 160, 0.25, 0, 5000))),
        ("Harmonium", (80, 0, 99, 70, 0, 0), ["warm", "vintage"], dict(reverb=(0.15, 1.0, 1.4, 4500))),
        ("Bell Organ", (0, 0, 70, 0, 99, 99), ["bright", "subtle"], dict(reverb=(0.2, 1.2, 2.0, 7500))),
        ("Slow Rotary", (99, 80, 99, 90, 70, 60), ["lush", "wide"], dict(chorus=(0.5, 1.2, 0.8, 1.0), reverb=(0.2, 1.2, 2.0, 5500))),
        ("Fast Rotary", (99, 80, 99, 90, 70, 60), ["vintage", "wide"], dict(chorus=(0.5, 6.5, 0.8, 1.0), reverb=(0.2, 1.2, 2.0, 5500))),
    ]
    for i, (n, lv, c, fx) in enumerate(spec):
        out.append(organ(n, lv, c, perc=1 if n in ("Percussive Organ", "Bright Combo", "Garage Organ") else 0, fx=fx or None))
    return out


# ---------------------------------------------------------------------------------------------
# 9. Percussion (pitch envelopes and inharmonic, fast-dying operators)
# ---------------------------------------------------------------------------------------------
def percussion():
    out = []

    def kick(name, sweep, decay, chars, click=40, fx=None):
        p = Patch(name, "percussion", chars, 1, 3)
        p.op(1, 99, coarse=0, r=(99, decay, decay - 8, 70), l=(99, 70, 0, 0))
        p.op(2, click, coarse=3, r=(99, 94, 60, 90), l=(99, 20, 0, 0))
        p.pitch(rates=(99, sweep, 99, 99), levels=(78, 50, 50, 50))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(kick("Kick Deep", 70, 46, ["dark", "tight"]))
    out.append(kick("Kick Punch", 80, 54, ["tight", "aggressive"], click=62))
    out.append(kick("Kick Soft", 62, 40, ["warm", "subtle"], click=20, fx=dict(reverb=(0.1, 0.8, 0.8, 4000))))

    def tom(name, c, decay, chars, fx=None):
        p = Patch(name, "percussion", chars, 5, 2)
        p.op(1, 99, coarse=c, r=(99, decay, decay - 6, 66), l=(99, 70, 0, 0))
        p.op(2, 60, coarse=2, r=(99, decay + 14, 50, 80), l=(99, 30, 0, 0))
        p.op(3, 70, coarse=c, detune=9, r=(99, decay + 2, decay - 8, 66), l=(99, 60, 0, 0))
        p.op(4, 40, coarse=3, r=(99, decay + 16, 50, 80), l=(99, 20, 0, 0))
        p.pitch(rates=(99, 74, 99, 99), levels=(64, 50, 50, 50))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(tom("Tom Low", 0, 56, ["dark", "tight"], dict(reverb=(0.15, 1.0, 1.2, 5000))))
    out.append(tom("Tom Mid", 1, 58, ["warm", "tight"], dict(reverb=(0.15, 1.0, 1.2, 5000))))
    out.append(tom("Tom High", 2, 60, ["bright", "tight"], dict(reverb=(0.15, 1.0, 1.2, 6000))))

    def metallic(name, ratios, decay, chars, fx=None, level=70):
        p = Patch(name, "percussion", chars, 32, 5)
        for i, (c, f) in enumerate(ratios):
            p.op(i + 1, min(99, level + 25 - 3 * i), coarse=c, fine=f, r=(99, decay + 3 * i, decay - 10, 80), l=(99, 72, 0, 0))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(metallic("Hi-Hat Closed", ((9, 0), (13, 30), (17, 55), (22, 10), (27, 40), (31, 0)), 42, ["bright", "tight"]))
    out.append(metallic("Hi-Hat Open", ((9, 0), (13, 30), (17, 55), (22, 10), (27, 40), (31, 0)), 46, ["bright", "wide"], dict(reverb=(0.15, 1.0, 1.4, 9000))))
    out.append(metallic("Ride Bell", ((5, 0), (7, 50), (11, 20), (14, 0), (19, 30), (23, 0)), 38, ["bright", "clean"], dict(reverb=(0.2, 1.2, 2.0, 9000)), 74))
    out.append(metallic("Cymbal Crash", ((7, 0), (11, 40), (15, 10), (19, 60), (25, 20), (29, 0)), 38, ["bright", "wide"], dict(reverb=(0.25, 1.4, 2.6, 9000)), 74))
    out.append(metallic("Clap Metal", ((6, 20), (10, 0), (13, 50), (18, 10), (24, 0), (28, 30)), 50, ["tight", "aggressive"], dict(reverb=(0.2, 1.0, 1.2, 7000))))
    out.append(metallic("Rim Click", ((3, 0), (6, 40), (9, 0), (12, 20), (15, 0), (21, 50)), 42, ["tight", "bright"]))

    def snare(name, decay, chars, fx=None):
        p = Patch(name, "percussion", chars, 5, 7)
        p.op(1, 99, coarse=1, fine=40, r=(99, decay - 8, decay - 14, 70), l=(99, 80, 0, 0))
        p.op(2, 80, coarse=7, r=(99, decay + 8, 50, 80), l=(99, 40, 0, 0))
        p.op(3, 84, coarse=3, fine=70, r=(99, decay - 4, decay - 10, 70), l=(99, 50, 0, 0))
        p.op(4, 82, coarse=11, r=(99, decay + 6, 50, 80), l=(99, 40, 0, 0))
        p.op(5, 70, coarse=15, fine=20, r=(99, decay + 4, 60, 80), l=(99, 30, 0, 0))
        p.op(6, 66, coarse=19, r=(99, decay + 8, 60, 80), l=(99, 30, 0, 0))
        p.pitch(rates=(99, 80, 99, 99), levels=(60, 50, 50, 50))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(snare("Snare Tight", 58, ["tight", "aggressive"]))
    out.append(snare("Snare Room", 62, ["lush", "wide"], dict(reverb=(0.3, 1.5, 2.2, 8000))))

    def tuned(name, c, decay, chars, fx=None):
        p = Patch(name, "percussion", chars, 5, 0)
        p.op(1, 99, coarse=c, r=(99, decay, decay - 6, 66), l=(99, 72, 12, 0), vs=2)
        p.op(2, 70, coarse=c + 2, fine=30, r=(99, decay + 12, 50, 80), l=(99, 36, 0, 0))
        p.op(3, 70, coarse=c * 2, r=(99, decay + 6, decay - 10, 66), l=(99, 56, 4, 0))
        p.op(4, 50, coarse=c + 5, r=(99, decay + 16, 50, 80), l=(99, 26, 0, 0))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(tuned("Log Drum Tuned", 1, 50, ["warm", "tight"], dict(reverb=(0.18, 1.0, 1.4, 5500))))
    out.append(tuned("Steel Drum Tuned", 2, 46, ["bright", "warm"], dict(chorus=(0.2, 0.5, 0.4, 0.6), reverb=(0.2, 1.1, 1.6, 7000))))
    return out


# ---------------------------------------------------------------------------------------------
# 10. FX
# ---------------------------------------------------------------------------------------------
def effects():
    out = []

    def riser(name, rate, atk, chars, fx=None, ratio=1, fb=4):
        p = Patch(name, "fx", chars, 5, fb)
        p.op(1, 99, coarse=ratio, r=(atk, 99, 99, 60), l=(99, 99, 99, 0), vs=0)
        p.op(2, 80, coarse=1, r=(atk - 6, 99, 99, 60), l=(99, 99, 99, 0))
        p.op(3, 70, coarse=ratio * 2, r=(atk, 99, 99, 60), l=(99, 99, 99, 0))
        p.op(4, 60, coarse=3, r=(atk - 8, 99, 99, 60), l=(99, 99, 99, 0))
        p.pitch(rates=(rate, 99, 99, 99), levels=(30, 50, 50, 50))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(riser("Slow Riser", 22, 30, ["modern", "wide"], dict(reverb=(0.4, 2.0, 5.0, 7000))))
    out.append(riser("Tension Rise", 30, 38, ["dark", "aggressive"], dict(delay=(0.2, 300, 0.45, 1, 6000), reverb=(0.3, 1.6, 3.5, 6000))))
    out.append(riser("Whoosh Up", 40, 50, ["bright", "wide"], dict(reverb=(0.3, 1.5, 3.0, 9000))))

    def zap(name, rate, level, chars, fx=None, ratio=1, fb=6):
        p = Patch(name, "fx", chars, 1, fb)
        p.op(1, 99, coarse=ratio, r=(99, 62, 50, 70), l=(99, 85, 0, 0))
        p.op(2, 84, coarse=2, r=(99, 66, 50, 70), l=(99, 60, 0, 0))
        p.pitch(rates=(rate, 99, 99, 99), levels=(level, 50, 50, 50))
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(zap("Laser Zap", 80, 99, ["bright", "aggressive"], dict(delay=(0.2, 200, 0.4, 1, 8000))))
    out.append(zap("Down Zap", 78, 2, ["dark", "aggressive"]))
    out.append(zap("Pew Pew", 86, 90, ["bright", "tight"], dict(delay=(0.25, 140, 0.5, 1, 9000))))

    def alien(name, ratio, lfo_rate, chars, fx=None, mode="sh"):
        p = Patch(name, "fx", chars, 5, 6)
        p.op(1, 99, coarse=ratio, fine=37, r=(70, 99, 95, 50), l=(99, 99, 90, 0))
        p.op(2, 84, coarse=3, fine=61, r=(70, 99, 95, 50), l=(99, 99, 80, 0))
        p.op(3, 76, coarse=2, fine=13, r=(70, 99, 95, 50), l=(99, 99, 90, 0))
        p.op(4, 72, coarse=7, fine=44, r=(70, 99, 95, 50), l=(99, 99, 70, 0))
        p.lfo(1, wave=4 if mode == "sh" else 0, rate=lfo_rate, pitch=7.0 if mode == "sh" else 3.0, bright=40, key=1)
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(alien("Alien Chatter", 1, 6.0, ["modern", "aggressive"], dict(delay=(0.2, 210, 0.5, 1, 7000), reverb=(0.3, 1.6, 3.0, 8000))))
    out.append(alien("Sample Hold Swarm", 2, 11.0, ["modern", "wide"], dict(chorus=(0.4, 0.5, 0.7, 1.0), reverb=(0.3, 1.5, 3.0, 8000))))
    out.append(alien("Wobble Drone", 1, 3.5, ["dark", "lofi"], dict(reverb=(0.3, 1.6, 3.5, 5000)), "sine"))

    def wind(name, cutoff, res, chars, fx=None):
        p = Patch(name, "fx", chars, 32, 7)
        for i, (c, f) in enumerate(((1, 7), (2, 41), (3, 83), (5, 17), (7, 61), (11, 5))):
            p.op(i + 1, 70, coarse=c, fine=f, r=(50, 99, 95, 40), l=(99, 99, 90, 0))
        p.filt(3, cutoff, res, env=2.0, atk=1.2, dec=1.5, sus=0.5, rel=1.0)
        p.lfo(1, wave=4, rate=0.5, cut=1.0, key=1)
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(wind("Wind Over Water", 700, 0.55, ["subtle", "wide"], dict(reverb=(0.4, 2.0, 6.0, 6000))))
    out.append(wind("Breath Air", 1500, 0.3, ["subtle", "lofi"], dict(reverb=(0.3, 1.6, 3.0, 7000))))
    out.append(wind("Ghost Tone", 400, 0.7, ["dark", "wide"], dict(reverb=(0.4, 2.0, 6.0, 4000), delay=(0.2, 500, 0.5, 1, 5000))))

    def machine(name, ratio, fine, rate, chars, fx=None):
        p = Patch(name, "fx", chars, 4, 5)
        p.op(1, 99, coarse=ratio, fine=fine, r=(90, 99, 99, 60), l=(99, 99, 99, 0))
        p.op(2, 80, coarse=1, r=(90, 99, 99, 60), l=(99, 99, 99, 0))
        p.op(3, 80, coarse=ratio + 2, fine=fine, r=(90, 99, 99, 60), l=(99, 99, 99, 0))
        p.op(4, 74, coarse=3, r=(90, 99, 99, 60), l=(99, 99, 99, 0))
        p.lfo(1, wave=3, rate=rate, amp=0.9, pitch=0.5)
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(machine("Engine Idle", 1, 20, 7.0, ["dark", "lofi"]))
    out.append(machine("Alarm Pulse", 3, 0, 3.0, ["bright", "aggressive"], dict(reverb=(0.15, 1.0, 1.4, 7000))))
    out.append(machine("Scanner", 2, 50, 12.0, ["modern", "tight"], dict(delay=(0.15, 160, 0.4, 1, 7000))))

    p = Patch("Bubble Pop", "fx", ["subtle", "bright"], 5, 0)
    p.op(1, 99, coarse=1, r=(99, 62, 50, 80), l=(99, 70, 0, 0))
    p.op(2, 70, coarse=2, r=(99, 80, 60, 90), l=(99, 30, 0, 0))
    p.pitch(rates=(86, 99, 99, 99), levels=(20, 50, 50, 50))
    p.fx(reverb=(0.25, 1.2, 1.8, 8000))
    out.append(p.done())
    p = Patch("Film Hit Sweep", "fx", ["dark", "wide"], 5, 5)
    p.op(1, 99, coarse=0, r=(99, 44, 30, 40), l=(99, 70, 0, 0))
    p.op(2, 70, coarse=1, r=(99, 50, 30, 40), l=(99, 50, 0, 0))
    p.op(3, 90, coarse=1, fine=50, r=(99, 40, 30, 40), l=(99, 60, 0, 0))
    p.op(4, 80, coarse=7, r=(99, 60, 30, 40), l=(99, 40, 0, 0))
    p.fx(reverb=(0.5, 2.4, 8.0, 4500), delay=(0.15, 400, 0.5, 1, 5000))
    out.append(p.done())
    return out


# ---------------------------------------------------------------------------------------------
# 11. Vocal / Choir (formant bands by bandpass and a breathy, slow body)
# ---------------------------------------------------------------------------------------------
def vocals():
    out = []

    def choir(name, vowel_hz, res, atk, chars, uni=4, fx=None, bright=36):
        p = Patch(name, "vocal", chars, 5, 3)
        for car, mod, c, d in ((1, 2, 1, 7), (3, 4, 1, 9), (5, 6, 2, 5)):
            p.op(car, 92, coarse=c, detune=d, r=(atk, 80, 95, 40), l=(99, 99, 96, 0), vs=2)
            p.op(mod, bright, coarse=1, r=(atk - 6, 70, 90, 40), l=(99, 90, 70, 0))
        p.unison(uni, 12, 1.0)
        p.filt(1, vowel_hz, res, key=0.5)
        p.lfo(1, wave=0, rate=5.4, fade=0.9, pitch=0.18)
        if fx:
            p.fx(**fx)
        return p.done()

    vowels = [("Ah", 1400, 0.45), ("Oh", 850, 0.5), ("Oo", 520, 0.5), ("Eh", 1900, 0.4), ("Ee", 2600, 0.4)]
    for i, (v, hz, res) in enumerate(vowels):
        out.append(choir(f"Choir {v}", hz, res, 38, ["lush", "warm"] if i % 2 == 0 else ["lush", "bright"], fx=dict(chorus=(0.3, 0.4, 0.5, 1.0), reverb=(0.35, 1.8, 4.0, 6500))))
    out.append(choir("Soft Choir Pad", 1100, 0.35, 30, ["subtle", "warm"], 3, dict(reverb=(0.4, 2.0, 5.0, 5500)), 26))
    out.append(choir("Boys Choir", 2200, 0.35, 42, ["bright", "clean"], 3, dict(reverb=(0.4, 2.0, 5.0, 8000)), 34))
    out.append(choir("Dark Voices", 600, 0.5, 34, ["dark", "lush"], 4, dict(reverb=(0.45, 2.2, 6.0, 4000)), 30))
    out.append(choir("Gregorian Hum", 700, 0.45, 40, ["dark", "subtle"], 3, dict(reverb=(0.5, 2.4, 8.0, 4000)), 24))

    def vox(name, hz1, hz2, chars, fx=None, vib=0.3):
        p = Patch(name, "vocal", chars, 24, 2)
        # three fixed-frequency carriers at vowel formants, a source operator giving them body
        p.op(1, 99, r=(80, 99, 95, 50), l=(99, 99, 90, 0), fixed=float(hz1))
        p.op(2, 0)
        p.op(3, 92, r=(80, 99, 95, 50), l=(99, 99, 90, 0), fixed=float(hz2))
        p.op(4, 60, coarse=1, r=(80, 99, 95, 50), l=(99, 99, 90, 0))
        p.op(5, 60, coarse=1, detune=9, r=(80, 99, 95, 50), l=(99, 99, 90, 0))
        p.op(6, 50, coarse=2, r=(80, 99, 95, 50), l=(99, 99, 90, 0))
        p.lfo(1, wave=0, rate=5.6, fade=0.6, pitch=vib)
        if fx:
            p.fx(**fx)
        return p.done()

    out.append(vox("Formant Ah", 700, 1200, ["modern", "subtle"], dict(reverb=(0.3, 1.5, 3.0, 6500))))
    out.append(vox("Formant Oo", 350, 800, ["warm", "dark"], dict(reverb=(0.3, 1.5, 3.0, 5000))))
    out.append(vox("Formant Ee", 270, 2300, ["bright", "clean"], dict(reverb=(0.3, 1.5, 3.0, 8000))))
    out.append(vox("Vocal Synth Wobble", 500, 1500, ["modern", "wide"], dict(chorus=(0.4, 0.5, 0.6, 1.0), reverb=(0.3, 1.5, 3.0, 7000)), 0.6))
    out.append(vox("Robot Choir", 600, 1700, ["modern", "aggressive"], dict(delay=(0.2, 220, 0.4, 1, 7000)), 0.1))
    return out


# ---------------------------------------------------------------------------------------------
# 12. Arp / Sequence (plucky, rhythmic, with an echo)
# ---------------------------------------------------------------------------------------------
def arps():
    out = []

    def arp(name, mod_c, mod_l, decay, chars, echo=(0.3, 375, 0.4, 1, 8000), algo=5, fb=3, vs=4, reverb=None, lfo=None, uni=1):
        p = Patch(name, "arp", chars, algo, fb)
        p.op(1, 99, r=(99, decay - 8, decay - 16, 70), l=(99, 82, 20, 0), vs=vs, rs=3)
        p.op(2, mod_l, coarse=mod_c, r=(99, decay + 4, 40, 80), l=(99, 50, 0, 0), vs=min(7, vs + 2))
        p.op(3, 85, coarse=2, r=(99, decay - 4, decay - 14, 70), l=(99, 70, 14, 0), vs=vs)
        p.op(4, mod_l - 14, coarse=mod_c + 1, r=(99, decay + 14, 40, 80), l=(99, 34, 0, 0))
        p.op(5, 60, coarse=4, r=(99, decay + 8, decay - 8, 70), l=(99, 40, 0, 0))
        p.op(6, 0)
        if lfo:
            p.lfo(1, **lfo)
        if uni > 1:
            p.unison(uni, 10, 0.8)
        p.fx(delay=echo, reverb=reverb)
        return p.done()

    spec = [
        ("Sequence Pluck", 3, 76, 52, ["bright", "tight"]),
        ("Glass Arp", 7, 70, 46, ["bright", "clean"]),
        ("Warm Arp", 2, 62, 50, ["warm", "subtle"]),
        ("Bell Sequence", 5, 74, 42, ["bright", "modern"]),
        ("Tight Pulse", 3, 82, 58, ["tight", "aggressive"]),
        ("Soft Marimba Arp", 4, 58, 54, ["warm", "tight"]),
        ("Dream Arp", 2, 64, 44, ["lush", "wide"]),
        ("Analog Arp", 1, 72, 58, ["vintage", "warm"]),
        ("Digital Run", 6, 78, 56, ["modern", "bright"]),
        ("Mallet Pattern", 4, 66, 58, ["clean", "tight"]),
        ("Pizzicato Pattern", 1, 60, 62, ["tight", "subtle"]),
        ("Neon Arp", 3, 80, 50, ["modern", "aggressive"]),
        ("Crystal Steps", 9, 68, 46, ["bright", "subtle"]),
        ("Rubber Seq", 2, 84, 60, ["tight", "lofi"]),
        ("Harp Pattern", 1, 56, 46, ["clean", "lush"]),
        ("Shimmer Pulse", 5, 72, 48, ["wide", "bright"]),
        ("Cold Sequence", 7, 74, 54, ["dark", "modern"]),
    ]
    for i, (n, mc, ml, d, c) in enumerate(spec):
        rev = (0.22, 1.2, 2.2, 8000) if i % 2 == 0 else (0.3, 1.5, 3.0, 6000)
        out.append(arp(n, mc, ml, d, c, reverb=rev))
    return out


# ---------------------------------------------------------------------------------------------
# 13. The extended waves (FM Six 2): saw, square, triangle, the quarter and double sines, noise.
# Filed under the type they sound as; most stack the waves additively (algorithm 32), as an
# analogue oscillator bank would, a few modulate them.
# ---------------------------------------------------------------------------------------------
HALF2, ABS2, QTR, QTR2, SAW, SQR, TRI, NOISE = range(1, 9)


def waveshapes():
    out = []
    held = sustained(rel=62)
    slow = sustained(rel=50, atk=44)

    def bass(name, chars, ops, cutoff, env, algo=32, glide=6):
        p = Patch(name, "bass", chars, algo, 0, 1, glide)
        for n, lvl, kw in ops:
            p.op(n, lvl, r=held[0], l=held[1], vs=3, **kw)
        p.filt(2, cutoff, 0.2, env=env, dec=0.25, sus=0.25, rel=0.15)
        return p.done()

    out += [
        bass("Saw Sub Bass", ["warm", "modern"], [(1, 92, dict(wavex=SAW)), (3, 86, dict(wavex=TRI, coarse=0))], 380, 2.5),
        bass("Square Pulse Bass", ["tight", "vintage"], [(1, 88, dict(wavex=SQR)), (3, 84, dict(coarse=0))], 320, 3.0),
        bass("Triangle Sub", ["dark", "clean"], [(1, 96, dict(wavex=TRI)), (3, 72, dict(coarse=0))], 700, 1.0),
        bass("FM Saw Growl", ["aggressive", "dark"], [(1, 92, dict(wavex=SAW)), (2, 58, dict()), (3, 82, dict(wavex=TRI, coarse=0))], 450, 2.0, algo=1),
    ]

    def lead(name, chars, ops, cutoff, fx, algo=32, fb=0):
        p = Patch(name, "lead", chars, algo, fb, 1, 12)
        for n, lvl, kw in ops:
            kw = dict(kw)
            r, l = kw.pop("env", held)
            p.op(n, lvl, r=r, l=l, vs=3, **kw)
        p.lfo(1, wave=0, rate=5.3, fade=0.5, pitch=0.22)
        p.set(mwvibrato=1.2)
        p.filt(1, cutoff, 0.2, key=0.5)
        p.fx(**fx)
        return p.done()

    puff = ((99, 70, 60, 70), (99, 0, 0, 0))
    out += [
        lead("Analog Saw Lead", ["bright", "vintage"], [(1, 92, dict(wavex=SAW, pan=-0.3)), (3, 90, dict(wavex=SAW, detune=10, pan=0.3)), (5, 62, dict(wavex=SQR, coarse=2))], 4200, dict(delay=(0.14, 330, 0.35, 1, 7000))),
        lead("Square Wave Lead", ["clean", "modern"], [(1, 94, dict(wavex=SQR)), (3, 80, dict(wavex=SQR, detune=4))], 3200, dict(reverb=(0.16, 1.1, 1.8, 7000))),
        lead("Triangle Flute", ["warm", "subtle"], [(1, 96, dict(wavex=TRI)), (5, 50, dict(wavex=NOISE, env=puff))], 5000, dict(reverb=(0.24, 1.4, 2.4, 6000))),
        lead("Quarter Sync Lead", ["aggressive", "lofi"], [(1, 94, dict(wavex=QTR2)), (2, 56, dict(wavex=SAW, coarse=2))], 6000, dict(delay=(0.12, 280, 0.3, 0, 7000)), algo=1, fb=3),
    ]

    def pad(name, chars, ops, cutoff, fx, uni=3, typ="pad", env=slow, flt_mode=1, res=0.15, lfo_cut=0.0):
        p = Patch(name, typ, chars, 32)
        for n, lvl, kw in ops:
            p.op(n, lvl, r=env[0], l=env[1], **kw)
        if uni > 1:
            p.unison(uni, 14, 0.8)
        p.filt(flt_mode, cutoff, res, key=0.3)
        if lfo_cut:
            p.lfo(2, wave=1, rate=0.15, cut=lfo_cut)
        p.fx(**fx)
        return p.done()

    lush = dict(chorus=(0.3, 0.35, 0.6, 1.0), reverb=(0.32, 1.7, 4.0, 6500))
    out += [
        pad("Warm Saw Pad", ["warm", "lush"], [(1, 90, dict(wavex=SAW)), (3, 86, dict(wavex=SAW, detune=3)), (5, 80, dict(wavex=SAW, detune=11))], 1800, lush),
        pad("Hollow Square Pad", ["dark", "wide"], [(1, 90, dict(wavex=SQR)), (3, 76, dict(wavex=TRI, coarse=2))], 2200, lush),
        pad("Noise Wind Pad", ["subtle", "wide"], [(1, 92, dict(wavex=NOISE)), (3, 62, dict(wavex=TRI))], 900, dict(reverb=(0.4, 1.9, 5.0, 6000)), uni=1, flt_mode=4, res=0.6, lfo_cut=1.5),
        pad("Abs Glass Pad", ["bright", "clean"], [(1, 90, dict(wavex=ABS2)), (3, 74, dict(wavex=HALF2, coarse=2))], 5000, dict(reverb=(0.35, 1.8, 4.5, 8000))),
        pad("Saw Strings", ["lush", "warm"], [(1, 90, dict(wavex=SAW, pan=-0.4)), (3, 88, dict(wavex=SAW, detune=10, pan=0.4)), (5, 70, dict(wavex=SAW, coarse=2, detune=4))], 3500, lush, uni=2, typ="strings", env=sustained(rel=55, atk=60)),
        pad("Square Brass", ["bright", "vintage"], [(1, 92, dict(wavex=SQR)), (3, 86, dict(wavex=SAW, detune=9))], 1400, dict(reverb=(0.2, 1.3, 2.2, 7000)), uni=1, typ="strings", env=sustained(rel=60, atk=72)),
        pad("Square Combo Organ", ["vintage", "bright"], [(1, 86, dict(wavex=SQR)), (3, 72, dict(wavex=SQR, coarse=2)), (5, 62, dict(wavex=TRI, coarse=4))], 6000, {}, uni=1, typ="organ", env=sustained(rel=70)),
        pad("Quarter Organ", ["warm", "lofi"], [(1, 90, dict(wavex=QTR)), (3, 78, dict(wavex=QTR2, coarse=2)), (5, 56, dict(coarse=3))], 7000, {}, uni=1, typ="organ", env=sustained(rel=70)),
    ]

    def struck(name, typ, chars, ops, cutoff, env, algo=32, fx=None, mode=1):
        p = Patch(name, typ, chars, algo)
        for n, lvl, kw in ops:
            kw = dict(kw)
            r, l = kw.pop("env")
            p.op(n, lvl, r=r, l=l, vs=4, **kw)
        p.filt(mode, cutoff, 0.15, env=env, dec=0.2, sus=0.0, rel=0.2)
        if fx:
            p.fx(**fx)
        return p.done()

    pluck = decaying(52, l2=60)
    drum = ((99, 38, 34, 60), (99, 0, 0, 0))
    tick = ((99, 50, 50, 70), (99, 0, 0, 0))
    room = dict(reverb=(0.14, 0.8, 1.0, 6000))
    out += [
        struck("Saw Pluck", "pluck", ["bright", "tight"], [(1, 94, dict(wavex=SAW, env=pluck)), (3, 92, dict(wavex=SAW, detune=10, env=pluck))], 1800, 3.0, fx=dict(delay=(0.18, 375, 0.35, 1, 7000))),
        struck("Square Pluck", "pluck", ["vintage", "tight"], [(1, 94, dict(wavex=SQR, env=pluck)), (3, 90, dict(wavex=SQR, detune=10, env=pluck))], 2000, 3.0, fx=room),
        struck("Triangle Keys", "piano", ["warm", "clean"], [(1, 94, dict(wavex=TRI, env=decaying(40, l2=70))), (3, 70, dict(wavex=QTR, coarse=2, env=decaying(50, l2=60))), (5, 88, dict(wavex=TRI, detune=11, env=decaying(40, l2=70)))], 3000, 1.0, fx=room),
        struck("Triangle Bell", "bell", ["bright", "clean"], [(1, 94, dict(wavex=TRI, env=decaying(30, l2=70))), (2, 60, dict(coarse=7, env=decaying(40, l2=50))), (3, 80, dict(wavex=TRI, coarse=2, env=decaying(36, l2=60)))], 9000, 0.0, algo=5, fx=dict(reverb=(0.3, 1.6, 3.5, 8000))),
        struck("Noise Snare", "percussion", ["tight", "bright"], [(1, 94, dict(wavex=NOISE, env=drum)), (3, 90, dict(wavex=TRI, fixed=180.0, env=drum)), (5, 86, dict(wavex=NOISE, env=tick)), (6, 88, dict(wavex=TRI, fixed=330.0, env=tick))], 6000, 0.0, fx=room),
        struck("Noise Hat", "percussion", ["bright", "tight"], [(1, 96, dict(wavex=NOISE, env=tick)), (3, 92, dict(wavex=NOISE, env=tick)), (5, 92, dict(wavex=NOISE, env=tick))], 3500, 0.0, mode=3),
        struck("Triangle Tom", "percussion", ["warm", "tight"], [(1, 96, dict(wavex=TRI, fixed=110.0, env=drum)), (3, 92, dict(wavex=TRI, fixed=165.0, env=drum)), (5, 56, dict(wavex=NOISE, env=tick))], 4000, 0.0, fx=room),
    ]

    p = Patch("Noise Sweep", "fx", ["wide", "modern"], 32)
    p.op(1, 94, wavex=NOISE, r=slow[0], l=slow[1])
    p.op(3, 92, wavex=NOISE, r=slow[0], l=slow[1])
    p.filt(4, 1200, 0.45)
    p.lfo(1, wave=0, rate=0.2, cut=2.0)
    p.fx(reverb=(0.4, 1.9, 5.0, 7000))
    out.append(p.done())
    p = Patch("Bit Square FX", "fx", ["lofi", "aggressive"], 32)
    p.op(1, 92, wavex=SQR, r=held[0], l=held[1])
    p.op(3, 70, wavex=QTR2, coarse=3, r=held[0], l=held[1])
    p.lfo(1, wave=4, rate=8.0, pitch=7.0, key=1)
    p.fx(delay=(0.25, 250, 0.45, 1, 6000))
    out.append(p.done())
    return out


def legacy():
    """The 32 original factory presets, filed under a type."""
    with open(os.path.join(RES, "fmsix-seed.json")) as f:
        bank = json.load(f)
    filing = {
        "Default": "piano", "Tine Piano": "piano", "Bright Tines": "piano", "Glass Bell": "bell", "Tubular": "bell",
        "Slap Bass": "bass", "Deep Sub Bass": "bass", "Swell Brass": "strings", "Marimba": "bell", "Wood Pluck": "pluck",
        "Glass Pad": "pad", "Drawbar Organ": "organ", "Lead Line": "lead", "Clav": "piano", "Music Box": "bell",
        "Metal Stab": "strings", "Strings": "strings", "Orchestra Pad": "pad", "Harpsichord": "piano", "Vibraphone": "bell",
        "Koto": "pluck", "Steel Drum": "percussion", "Timpani": "percussion", "Brass Section": "strings", "French Horn": "strings",
        "Synth Bass": "bass", "Fretless Bass": "bass", "Pipe Organ": "organ", "Voices": "vocal", "Sine Whistle": "lead",
        "Crystal Pad": "pad", "Log Drum": "percussion",
    }
    out = []
    for pr in bank["presets"]:
        tags = [t for t in pr.get("tags", []) if t != "keys"]
        out.append({"name": pr["name"], "tags": [filing[pr["name"]]] + (tags or ["clean"]), "params": pr["params"]})
    return out


# ---------------------------------------------------------------------------------------------
# FM Six 2 (phases B-D): the macros, the effects rack and the arpeggiator, laid over the recipes.
# ---------------------------------------------------------------------------------------------
# The matrix's indices (`MOD_SOURCES`, `MOD_DESTS` in params_ext.rs).
SRC_MACRO1, DST_BRIGHT, DST_ENV_TIME, DST_CHORUS, DST_REVERB = 10, 15, 22, 24, 29

# The four macros every new preset carries, in the last four routes: what the editor's relative macros
# did before they were parameters (Bright, Time, Spread, Space).
MACROS = [
    (SRC_MACRO1, DST_BRIGHT, 0.5),
    (SRC_MACRO1 + 1, DST_ENV_TIME, 1.0 / 3.0),
    (SRC_MACRO1 + 2, DST_CHORUS, 0.5),
    (SRC_MACRO1 + 3, DST_REVERB, 0.4),
]

ARP_STYLES = [0, 2, 6, 9, 13, 4, 11, 15, 1, 7, 12, 3, 5, 10, 8, 16, 0]
# Lanes: (kind 0 on / 1 rest / 2 tie, level, ratchet, octave) per step.
ACCENTS = [(0, 1.0, 1, 0), (0, 0.55, 1, 0), (0, 0.7, 1, 0), (0, 0.55, 1, 0)]
GALLOP = [(0, 1.0, 1, 0), (0, 0.6, 2, 0), (1, 0.8, 1, 0), (0, 0.8, 1, 1)]
TIED = [(0, 0.9, 1, 0), (2, 0.8, 1, 0), (0, 0.7, 1, 0), (0, 0.6, 1, -1)]


def dress(pr, i):
    """The effects and the arpeggiator a family's preset gets, by its type and its place in the
    family; then the macros. Deterministic, so the bank regenerates the same."""
    p, kind = pr["params"], pr["tags"][0]
    if kind == "piano" and i % 3 == 1:
        p.update(trmdepth=0.2, trmrate=4.5, trmstereo=1.0)
    if kind == "organ":
        # The rotary's speed list is Stop, Slow, Fast (1, 2); a name that says which wins over the
        # alternation by place in the family.
        name = pr["name"]
        speed = 1 if "Slow" in name else 2 if "Fast" in name else 1 if i % 2 == 0 else 2
        p.update(rotmix=1.0, rotspeed=speed)
    if kind == "bass":
        p.update(compmix=1.0, compthr=-22.0, compratio=4.0, compmakeup=8.0)
        if i % 2 == 0:
            p.update(drvmix=0.35, drvdrive=10.0, drvmode=0)
    if kind == "lead" and i % 2 == 0:
        p.update(drvmix=0.5, drvdrive=14.0, drvmode=1)
    if kind in ("pad", "strings") and p.get("chorusmix", 0) > 0:
        p["chorusmode"] = 1
    if kind == "pad" and i % 2 == 1:
        p["reverbtype"] = 1
    if kind == "bell" and i % 3 == 2 and p.get("reverbmix", 0) > 0:
        p.update(reverbtype=3, reverbshift=12.0, reverbfb=0.5)
    if kind == "fx":
        if i % 3 == 1:
            p.update(phsmix=0.35, phsrate=0.3, phsdepth=0.8)
        elif i % 3 == 2:
            p.update(flgmix=0.35, flgrate=0.2, flgfb=0.4)
    if kind == "arp":
        p.update(arpon=1, arpstyle=ARP_STYLES[i % len(ARP_STYLES)], arpdiv=4 if i % 2 == 0 else 3,
                 arpoct=1 + i % 3, arpgate=0.45 + 0.05 * (i % 4))
        lane = [ACCENTS, GALLOP, TIED, None][i % 4]
        if lane:
            p["arplane"] = len(lane)
            for n, (kd, lv, rt, oc) in enumerate(lane, start=1):
                p.update({f"arpst{n}kind": kd, f"arpst{n}level": lv, f"arpst{n}ratchet": rt, f"arpst{n}oct": oc})
    for slot, (src, dst, amt) in enumerate(MACROS, start=9):
        p.update({f"mm{slot}src": src, f"mm{slot}dst": dst, f"mm{slot}amt": round(amt, 4)})
    return pr


def main():
    bank = []
    for fam in (pianos, bells, plucks, basses, pads, strings_brass, leads, organs, percussion, effects, vocals, arps, waveshapes):
        bank.extend(dress(pr, i) for i, pr in enumerate(fam()))
    names = [b["name"] for b in bank]
    assert len(names) == len(set(names)), "duplicate names: " + ", ".join(sorted({n for n in names if names.count(n) > 1}))
    old = legacy()
    clash = {b["name"] for b in old} & set(names)
    assert not clash, f"clash with the legacy names: {clash}"
    # The loudness balance (`balance_bank`) is kept beside this script so the bank is reproducible.
    outputs_file = os.path.join(HERE, "fmsix-outputs.json")
    if os.path.exists(outputs_file):
        with open(outputs_file) as f:
            outputs = json.load(f)
        for pr in bank:
            if pr["name"] in outputs:
                pr["params"]["output"] = outputs[pr["name"]]
    allp = old + bank
    out = {
        "device": "fmsix",
        "_comment": [
            "The Rust FM Six's factory bank. Generated by devices/scripts/make-fmsix-bank.py from the",
            "instrument's own techniques (never from anyone's patch data), the first 32 being the C++ bank's",
            "presets as they are. Every OUTPUT is set by balance_bank in crates/zonus-devices/tests/bank.rs so that",
            "they play at one loudness. Judged by ear in batches.",
            "FM Six 2 (phase G) lays the macros, the effects rack and the arpeggiator over the new ones;",
            "the first 32 stay as they are.",
        ],
        "presets": allp,
    }
    dest = os.path.join(RES, "fmsix.rust.json")
    with open(dest, "w") as f:
        json.dump(out, f, indent=1, ensure_ascii=False)
        f.write("\n")
    by_type = {}
    for pr in allp:
        by_type[pr["tags"][0]] = by_type.get(pr["tags"][0], 0) + 1
    print(f"{len(allp)} presets: " + ", ".join(f"{k} {v}" for k, v in sorted(by_type.items())))


if __name__ == "__main__":
    sys.exit(main())
