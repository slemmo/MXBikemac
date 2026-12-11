#!/usr/bin/env python3
"""Generates the built-in sample tracks (original designs) into assets/tracks/.

Each track is a height field sampled every 0.5 m. Run from the repo root:
    python3 tools/gen_tracks.py
"""
import json, math, os, random

SP = 0.5

def smooth(t):
    t = max(0.0, min(1.0, t))
    return t * t * (3 - 2 * t)

class Builder:
    def __init__(self, length):
        self.n = int(length / SP)
        self.h = [0.0] * self.n

    def xs(self):
        return [i * SP for i in range(self.n)]

    def add(self, f):
        for i in range(self.n):
            self.h[i] += f(i * SP)

    def bump(self, x0, up, top, down, height):
        """Trapezoid feature: ramp up over `up` m, flat `top` m, down over `down` m."""
        def f(x):
            if x < x0 or x > x0 + up + top + down:
                return 0.0
            if x < x0 + up:
                return height * smooth((x - x0) / up)
            if x < x0 + up + top:
                return height
            return height * (1 - smooth((x - x0 - up - top) / down))
        self.add(f)

    def kicker(self, x0, up, height, down):
        """Sharper lip: linear-ish ramp then quick drop."""
        def f(x):
            if x < x0 or x > x0 + up + down:
                return 0.0
            if x < x0 + up:
                t = (x - x0) / up
                return height * (0.6 * t + 0.4 * t * t)
            return height * (1 - smooth((x - x0 - up) / down))
        self.add(f)

    def whoops(self, x0, count, period, height):
        def f(x):
            if x < x0 or x > x0 + count * period:
                return 0.0
            return height * 0.5 * (1 - math.cos(2 * math.pi * (x - x0) / period))
        self.add(f)

    def step(self, x0, run, dh):
        """Smooth change of level by dh over `run` m, holding afterwards."""
        self.add(lambda x: dh * smooth((x - x0) / run))

    def close(self, blend):
        k = int(blend / SP)
        off = self.h[0] - self.h[-1]
        for j in range(k):
            i = self.n - k + j
            t = (j + 1) / k
            self.h[i] += off * smooth(t)

    def flatten(self, x0, x1):
        a, b = int(x0 / SP), int(x1 / SP)
        base = self.h[a]
        for i in range(a, min(b, self.n)):
            self.h[i] = base

def track(name, desc, laps, remount, looped, b):
    return {
        "name": name,
        "description": desc,
        "laps": laps,
        "allow_remount": remount,
        "looped": looped,
        "spacing": SP,
        "heights": [round(v, 3) for v in b.h],
    }

def meadow():
    b = Builder(520)
    b.add(lambda x: 1.6 * math.sin(2 * math.pi * x / 130) * smooth((x - 25) / 30) * smooth((495 - x) / 30))
    b.add(lambda x: 0.5 * math.sin(2 * math.pi * x / 37 + 1.0) * smooth((x - 40) / 20) * smooth((480 - x) / 20))
    b.bump(150, 8, 6, 8, 1.2)
    b.bump(330, 10, 2, 10, 1.6)
    b.close(25)
    return track("Meadow Loop", "Easy rolling hills to learn the throttle. Three laps, get back on if you fall.", 3, True, True, b)

def tabletop():
    b = Builder(700)
    b.bump(60, 10, 16, 9, 2.4)
    b.kicker(120, 9, 2.0, 3)
    b.bump(138, 3, 2, 12, 2.2)          # landing ramp
    b.whoops(200, 6, 5, 0.5)
    b.step(260, 15, 3.0)                 # climb to a plateau
    b.kicker(320, 8, 1.6, 2)
    b.step(331, 14, -3.0)               # drop back down
    b.bump(400, 12, 22, 12, 3.0)
    b.kicker(470, 10, 2.6, 2.5)
    b.bump(495, 4, 3, 14, 2.4)
    b.add(lambda x: 0.4 * math.sin(2 * math.pi * x / 23) * smooth((x - 540) / 10) * smooth((680 - x) / 10))
    b.close(25)
    return track("Tabletop Valley", "Tables, doubles and a plateau. Hit the lips with speed and land on the downslopes.", 3, True, True, b)

def quarry():
    b = Builder(320)
    def f(x):
        if x < 30:
            return 0.0
        t = (x - 30) / 260
        return 42 * (t ** 1.35)
    b.add(f)
    for x0 in (90, 150, 200, 245):
        b.step(x0, 2.5, 1.0)
        b.add(lambda x, x0=x0: -1.0 * smooth((x - x0 - 2.5) / 6) if x > x0 else 0.0)
    b.add(lambda x: 0.25 * math.sin(2 * math.pi * x / 7) * smooth((x - 40) / 10))
    b.flatten(296, 320)
    return track("Quarry Climb", "A hill climb up a terraced quarry face. One shot: no getting back on.", 1, False, False, b)

def whoop_alley():
    b = Builder(620)
    b.whoops(40, 10, 4.5, 0.55)
    b.kicker(110, 10, 2.2, 3)
    b.bump(130, 3, 4, 10, 1.8)
    b.whoops(190, 14, 4.0, 0.45)
    b.add(lambda x: 2.5 * math.sin(2 * math.pi * (x - 270) / 160) if 270 < x < 430 else 0.0)
    b.whoops(450, 12, 5.0, 0.7)
    b.close(30)
    return track("Whoop Alley", "Long whoop sections that punish soft suspension and stiff rebound.", 2, True, True, b)

def cliffs():
    b = Builder(820)
    b.step(40, 18, 6.0)
    b.kicker(95, 7, 1.2, 2)
    b.step(103, 3, -4.5)
    b.bump(150, 14, 10, 6, 4.0)
    b.step(230, 25, 8.0)
    b.kicker(300, 10, 2.2, 3)
    b.step(312, 5, -9.0)
    b.whoops(360, 8, 6, 0.6)
    b.step(430, 10, 3.5)
    b.kicker(470, 10, 2.5, 3)
    b.step(482, 4, -6.0)
    b.bump(540, 18, 30, 18, 5.0)
    b.add(lambda x: 0.35 * math.sin(2 * math.pi * x / 17) * smooth((x - 640) / 10) * smooth((800 - x) / 10))
    b.close(40)
    return track("Cliffhanger", "Big drops and step-ups. Use throttle in the air to keep the nose level.", 2, True, True, b)

def drag():
    b = Builder(460)
    b.add(lambda x: 0.05 * math.sin(2 * math.pi * x / 11))
    b.flatten(0, 25)
    return track("Quarter Mile", "Flat out drag strip. Short-shift, keep the front down, and tuck in.", 1, False, False, b)

def main():
    out = os.path.join(os.path.dirname(__file__), "..", "assets", "tracks")
    os.makedirs(out, exist_ok=True)
    for i, t in enumerate([meadow(), tabletop(), whoop_alley(), cliffs(), quarry(), drag()]):
        fn = os.path.join(out, f"{i+1:02d}_{t['name'].lower().replace(' ', '_')}.json")
        with open(fn, "w") as f:
            json.dump(t, f, separators=(",", ":"))
        print(fn, len(t["heights"]), "samples, range", min(t["heights"]), max(t["heights"]))

main()
