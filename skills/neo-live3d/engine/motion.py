"""Performance clips authored in body axes and solved onto any skeleton.

Axes: +X the character's left, -Y forward, +Z up. Positive rotations: X leans
forward, Y leans to the character's left, Z turns to the character's left.
Feet are solved with two-bone IK, so weight shifts never slide a planted foot.
"""
import math

import numpy as np
from mathutils import Quaternion, Vector

from skin import plan

FPS = 30
TAU = 2 * math.pi
sin, cos = math.sin, math.cos


def ease(t):
    t = min(1.0, max(0.0, t))
    return t * t * t * (t * (6 * t - 15) + 10)


def env(t, *keys):
    """Eased envelope through (time, value) keys."""
    if t <= keys[0][0]:
        return keys[0][1]
    for (a, x), (b, y) in zip(keys, keys[1:]):
        if t <= b:
            return x + (y - x) * ease((t - a) / (b - a))
    return keys[-1][1]


def rot(x=0.0, y=0.0, z=0.0):
    r = math.radians
    return Quaternion((0, 0, 1), r(z)) @ Quaternion((0, 1, 0), r(y)) @ Quaternion((1, 0, 0), r(x))


def scaled(q, k):
    """Any fraction of a rotation: beyond 1 overshoots, below 0 winds up."""
    axis, angle = q.to_axis_angle()
    if angle > math.pi:
        angle -= TAU
    return Quaternion(axis, angle * k)


def pulse(t, at, width):
    u = (t - at) / width
    return sin(math.pi * u) ** 2 if 0 < u < 1 else 0.0


def blinks(t, *times):
    """Fast close, slower open: the asymmetry reads as alive."""
    best = 0.0
    for at in times:
        u = t - at
        if 0 <= u < 0.27:
            best = max(best, ease(u / 0.08) if u < 0.08 else 1 - ease((u - 0.10) / 0.17) if u > 0.10 else 1.0)
    return best


class Pose:
    def __init__(self):
        self.turn = {}      # bone -> Quaternion in body axes, relative to parent
        self.aim = {}       # limb bone -> (direction, amount), in chest axes
        self.hips = Vector((0, 0, 0))
        self.lift = 0.0     # whole body leaves the ground
        self.feet = {"L": (0.0, 0.0, 0.0, 0.0), "R": (0.0, 0.0, 0.0, 0.0)}  # dx, dy, dz, pitch
        self.squash = 1.0
        self.sit = 0.0      # 1 sits on the ground with the legs out
        self.face = {}

    def add(self, bone, x=0.0, y=0.0, z=0.0):
        self.turn[bone] = self.turn.get(bone, Quaternion()) @ rot(x, y, z)

    def look(self, x=0.0, y=0.0, z=0.0):
        """Heads turn with the neck, never as a bobble on a stick."""
        self.add("neck", 0.35 * x, 0.35 * y, 0.35 * z)
        self.add("head", 0.65 * x, 0.65 * y, 0.65 * z)

    def show(self, **shapes):
        for k, v in shapes.items():
            for name in ((k + "Left", k + "Right") if k in PAIRS else (k,)):
                self.face[name] = max(0.0, min(1.0, self.face.get(name, 0) + v))

    def gaze(self, x=0.0, z=0.0):
        """x: towards the character's left, z: up; both -1..1."""
        for name, v in (("eyeLookOutLeft", x), ("eyeLookInRight", x), ("eyeLookInLeft", -x), ("eyeLookOutRight", -x),
                        ("eyeLookUpLeft", z), ("eyeLookUpRight", z), ("eyeLookDownLeft", -z), ("eyeLookDownRight", -z)):
            if v > 0:
                self.face[name] = min(1.0, self.face.get(name, 0) + v)


PAIRS = {"eyeBlink", "eyeSquint", "eyeWide", "mouthSmile", "mouthFrown", "browOuterUp", "browDown", "cheekSquint"}
S = {"L": 1, "R": -1}


def breathe(p, t, period, depth=1.0):
    b = sin(TAU * t / period)
    p.add("chest", -1.6 * depth * b)
    p.add("spine", -0.6 * depth * b)
    p.look(1.3 * depth * sin(TAU * t / period - 0.5))
    p.hips.z += 0.0022 * depth * b
    for s in "LR":
        p.add(f"upper_arm.{s}", 0.8 * depth * b, -S[s] * 1.4 * depth * sin(TAU * t / period - 0.35))


def sway(p, t, period, amount=1.0):
    """Weight shift: hips lead, chest counters, head stays level."""
    a = sin(TAU * t / period)
    late = sin(TAU * t / period - 0.45)
    p.hips.x += 0.012 * amount * a
    p.add("hips", 0, 1.8 * amount * a, 1.2 * amount * late)
    p.add("spine", 0, -1.6 * amount * a)
    p.add("chest", 0, -1.4 * amount * late, -0.8 * amount * late)
    p.look(0, 1.2 * amount * late)
    for s in "LR":
        p.add(f"upper_arm.{s}", 1.2 * amount * late, -1.2 * amount * late)
        p.add(f"forearm.{s}", -2.0 * amount * sin(TAU * t / period - 0.9))


def idle(t, n):
    p = Pose()
    breathe(p, t, n / 2)
    sway(p, t, n)
    # Small, unhurried glances with holds, eyes leading the head.
    head = env(t, (0, 0), (1.5, 0), (2.1, 7), (3.5, 7), (4.2, -5), (5.4, -5), (6.2, 0), (n, 0))
    eyes = env(t, (0, 0), (1.35, 0), (1.55, .75), (2.3, .25), (3.4, .2), (3.6, -.7), (4.3, -.2), (5.3, -.15), (5.6, 0), (n, 0))
    p.look(0, 0.22 * head, head)
    p.gaze(eyes, 0.12 * sin(TAU * t / n))
    p.show(eyeBlink=blinks(t, 1.40, 3.45, 3.80, 6.6), mouthSmile=0.10 + 0.06 * sin(TAU * t / n))
    return p


def talk(t, n):
    p = Pose()
    breathe(p, t, n / 2, 0.8)
    sway(p, t, n, 0.9)
    beat = lambda *at: sum(pulse(t, a, 0.62) for a in at)
    p.look(5.0 * beat(0.35, 1.75, 3.05, 4.45) - 2.0 * beat(1.0, 3.7),
           3.5 * sin(TAU * t / n + 0.6), 5.5 * sin(TAU * t / n))
    right = env(t, (0, 0), (0.45, 1), (1.5, .85), (2.2, 0), (4.0, 0), (4.5, .7), (5.3, .6), (n, 0))
    left = env(t, (0, 0), (1.7, 0), (2.3, 1), (3.5, .85), (4.2, .5), (5.2, .5), (n, 0))
    for s, amount, phase in (("R", right, 0.0), ("L", left, 1.4)):
        flick = 0.16 * sin(TAU * 1.05 * t + phase)
        p.aim[f"upper_arm.{s}"] = ((S[s] * .60, -.42, -.68), 0.80 * amount)
        p.aim[f"forearm.{s}"] = ((S[s] * (.42 + flick), -.84, .30 + flick), 0.88 * amount)
        p.add(f"hand.{s}", -14 * amount * sin(TAU * 1.05 * t + phase - 0.7))
    p.add("chest", 0, 0, 3.0 * (left - right))
    p.show(browInnerUp=0.55 * beat(0.35, 3.05), browOuterUp=0.35 * beat(1.75, 4.45), mouthSmile=0.14,
           eyeBlink=blinks(t, 0.95, 2.6, 4.2))
    p.gaze(0.22 * sin(TAU * t / n + 0.4), 0)
    return p


def listen(t, n):
    p = Pose()
    breathe(p, t, n / 2, 0.8)
    sway(p, t, n, 0.6)
    nod = pulse(t, 1.5, 0.55) + 0.7 * pulse(t, 2.05, 0.5)
    p.add("spine", 2.5)
    p.add("chest", 2.0)
    p.look(-3 + 8 * nod, 8 + 1.5 * sin(TAU * t / n), 4)
    p.show(browInnerUp=0.28 + 0.3 * nod, eyeWide=0.18, mouthSmile=0.12 + 0.2 * nod, eyeBlink=blinks(t, 1.15, 3.7))
    return p


def think(t, n):
    p = Pose()
    breathe(p, t, n / 2, 0.8)
    sway(p, t, n, 0.7)
    p.look(-7 + 1.5 * sin(TAU * t / n), -9, -11 + 2.5 * sin(TAU * t / n))
    p.aim["upper_arm.R"] = ((-.42, -.60, -.68), 0.9)
    p.aim["forearm.R"] = ((.52, -.70, .48), 0.9)
    p.add("hand.R", 8 * sin(TAU * t / (n / 4)))
    p.aim["upper_arm.L"] = ((.45, -.40, -.80), 0.7)
    p.aim["forearm.L"] = ((-.70, -.70, -.12), 0.7)
    p.gaze(-0.65 + 0.2 * sin(TAU * t / n), 0.7)
    p.show(browOuterUpLeft=0.55, browDownRight=0.35, mouthPucker=0.32 + 0.1 * sin(TAU * t / (n / 2)), eyeBlink=blinks(t, 1.7, 4.1))
    return p


def wave(t, n):
    p = Pose()
    up = env(t, (0, 0), (0.12, -0.10), (0.55, 1.05), (0.72, 1), (2.15, 1), (2.75, 0), (n, 0))
    breathe(p, t, n)
    swing = sin(TAU * 1.9 * (t - 0.62)) * env(t, (0.5, 0), (0.75, 1), (1.95, 1), (2.25, 0))
    late = sin(TAU * 1.9 * (t - 0.62) - 0.8) * env(t, (0.5, 0), (0.8, 1), (2.0, 1), (2.35, 0))
    p.aim["upper_arm.R"] = ((-.93, -.26, .10 + .05 * swing), up)
    p.aim["forearm.R"] = ((-.50 - .36 * swing, -.30, .80), up)
    p.add("hand.R", 0, -20 * late)
    p.aim["upper_arm.L"] = ((.55, .10, -.83), 0.35 * up)
    p.hips.x += 0.012 * up
    p.add("hips", 0, 2.2 * up)
    p.add("chest", -1.5 * up, 2.5 * up + 0.8 * swing, -5 * up)
    p.look(-3 * up, 7 * up - 1.4 * late, -3 * up)
    p.show(mouthSmile=0.10 + 0.75 * max(0, up), jawOpen=0.22 * max(0, up), cheekSquint=0.6 * max(0, up),
           browOuterUp=0.45 * max(0, up), eyeSquint=0.35 * max(0, up), eyeBlink=blinks(t, 0.18, 2.4))
    return p


def nod(t, n):
    p = Pose()
    a = 15 * pulse(t, 0.12, 0.55) + 11 * pulse(t, 0.62, 0.52) - 3 * pulse(t, 0.0, 0.2)
    p.look(a)
    p.add("chest", 0.18 * a)
    p.show(mouthSmile=0.10 + 0.35 * pulse(t, 0, n), eyeBlink=blinks(t, 0.24), browInnerUp=0.3 * pulse(t, 0, 0.5))
    return p


def shake(t, n):
    p = Pose()
    e = env(t, (0, 0), (0.25, 1), (0.95, 0.8), (n, 0))
    a = sin(TAU * 1.75 * t) * e
    late = sin(TAU * 1.75 * t - 0.6) * e
    p.look(2 * e, 2 * late, 17 * a)
    p.gaze(-0.5 * a, 0)
    p.add("chest", 0, 0, -2.6 * late)
    p.show(browInnerUp=0.45 * e, browDown=0.15 * e, mouthFrown=0.45 * e, eyeBlink=blinks(t, 0.05, 1.1))
    return p


def hop(t, n):
    p = Pose()
    crouch = env(t, (0, 0), (0.26, 1), (0.38, 0), (0.80, 0), (0.92, 0.85), (1.22, -0.06), (n, 0))
    u = (t - 0.38) / 0.42
    air = 4 * u * (1 - u) if 0 < u < 1 else 0.0
    p.hips.z -= 0.055 * crouch
    p.lift = 0.13 * air
    p.squash = 1 - 0.045 * max(0, crouch) + 0.030 * (pulse(t, 0.34, 0.26))
    p.add("hips", 9 * crouch)
    p.add("spine", 6 * crouch)
    p.add("chest", 4 * crouch - 5 * air)
    p.look(-15 * crouch - 4 * air)
    fling = env(t, (0, 0), (0.26, -0.45), (0.52, 1), (0.75, 0.75), (1.0, 0.1), (n, 0))
    for s in "LR":
        p.aim[f"upper_arm.{s}"] = ((S[s] * .88, -.10, .34) if fling > 0 else (S[s] * .40, .62, -.68), abs(fling))
        p.aim[f"forearm.{s}"] = ((S[s] * .72, -.18, .66) if fling > 0 else (S[s] * .30, .40, -.86), 0.9 * abs(fling))
        p.feet[s] = (0, 0.012 * air, 0.018 * air, 24 * air)
    p.show(mouthSmile=0.10 + 0.8 * air + 0.3 * pulse(t, 0.7, 0.6), jawOpen=0.55 * air, eyeWide=0.7 * air,
           browOuterUp=0.6 * air, eyeBlink=blinks(t, 0.12, 0.86))
    return p


def cheer(t, n):
    p = Pose()
    e = env(t, (0, 0), (0.45, 1), (n - 0.55, 1), (n, 0))
    b = 0.5 - 0.5 * cos(TAU * 2.2 * t)
    late = 0.5 - 0.5 * cos(TAU * 2.2 * t - 0.9)
    p.hips.z -= 0.022 * e * (1 - b)
    p.add("hips", 3 * e * (1 - b))
    p.add("chest", -4 * e * b)
    p.look(-6 * e * late, 5 * e * sin(TAU * 1.1 * t))
    for s in "LR":
        p.aim[f"upper_arm.{s}"] = ((S[s] * .92, -.22, .18 + .16 * b), e)
        p.aim[f"forearm.{s}"] = ((S[s] * .50, -.26, .82), e)
        p.add(f"hand.{s}", 0, S[s] * 12 * late * e)
    p.show(mouthSmile=0.10 + 0.8 * e, jawOpen=e * (0.35 + 0.22 * b), cheekSquint=0.8 * e, eyeSquint=0.7 * e, browOuterUp=0.4 * e,
           eyeBlink=blinks(t, 0.1, n - 0.6))
    return p


def bow(t, n):
    p = Pose()
    e = env(t, (0, 0), (0.75, 1), (1.25, 1), (2.05, 0), (n, 0))
    late = env(t, (0.08, 0), (0.88, 1), (1.32, 1), (2.15, 0), (n, 0))
    p.hips.y += 0.030 * e
    p.add("hips", 13 * e)
    p.add("spine", 10 * e)
    p.add("chest", 9 * e)
    p.look(9 * late)
    for s in "LR":
        p.add(f"upper_arm.{s}", -17 * late)
    p.show(eyeBlink=env(t, (0.3, 0), (0.6, 1), (1.4, 1), (1.7, 0)), mouthSmile=0.10 + 0.25 * e)
    return p


def dance(t, n):
    p = Pose()
    w = TAU * t / 1.0                      # one bar step per second
    side = sin(w / 2)
    b = 0.5 - 0.5 * cos(w * 2)
    late = sin(w / 2 - 0.5)
    p.hips.x += 0.030 * side
    p.hips.z -= 0.020 * b
    p.add("hips", 0, 6 * side, 7 * late)
    p.add("spine", 0, -5 * side)
    p.add("chest", -3 * b, -5 * late, -8 * late)
    p.look(5 * b - 2, 9 * sin(w / 2 - 0.9), 5 * side)
    for s in "LR":
        up = 0.5 + 0.5 * sin(w / 2 + (0 if s == "L" else math.pi) - 0.3)
        p.aim[f"upper_arm.{s}"] = ((S[s] * .85, -.40, -.42 + .50 * up), 0.95)
        p.aim[f"forearm.{s}"] = ((S[s] * (.30 + .25 * up), -.52, .30 + .52 * up), 0.95)
        p.add(f"hand.{s}", 0, S[s] * 14 * sin(w - 0.6))
        step = max(0.0, S[s] * -side)
        p.feet[s] = (0, 0, 0.026 * step ** 1.5, 14 * step)
    p.show(mouthSmile=0.55, jawOpen=0.16 + 0.10 * b, eyeSquint=0.35, cheekSquint=0.4, browOuterUp=0.3 * b, eyeBlink=blinks(t, 0.9, 2.6))
    return p


def walk(t, n):
    p = Pose()
    w = TAU * t / n
    stride, height = 0.085, 0.040
    for s, ph in (("L", 0.0), ("R", 0.5)):
        u = (t / n + ph) % 1.0
        if u < 0.58:                      # stance: travels back at constant speed
            k = u / 0.58
            dy, dz, pitch = -stride / 2 + stride * k, 0.0, env(k, (0, -13), (0.16, 0), (0.62, 0), (1, 24))
        else:                             # swing: toe-off, knee drive, heel reach
            k = (u - 0.58) / 0.42
            dy, dz = stride / 2 - stride * ease(k), height * sin(math.pi * k) ** 1.2
            pitch = env(k, (0, 24), (0.45, 6), (1, -13))
        p.feet[s] = (-S[s] * 0.006, dy, dz, pitch)
    # Hips are lowest at contact, highest while passing.
    p.hips.z += -0.010 - 0.009 * cos(2 * w - 0.35)
    p.hips.x += 0.013 * sin(w - 0.25)
    p.add("hips", 2.5, 2.8 * sin(w - 0.25), -5.0 * cos(w))
    p.add("spine", 1.0, -1.8 * sin(w - 0.25), 2.5 * cos(w))
    p.add("chest", 0.5, -1.6 * sin(w - 0.25), 7.0 * cos(w - 0.12))
    p.look(-1.5 + 1.6 * cos(2 * w - 0.9), 1.4 * sin(w), -4.0 * cos(w - 0.12))
    for s in "LR":
        a = S[s] * cos(w - 0.15)
        p.add(f"upper_arm.{s}", 21 * a, S[s] * 4)
        p.add(f"forearm.{s}", -13 + 11 * S[s] * cos(w - 0.6))
    p.show(mouthSmile=0.18, eyeBlink=blinks(t, 0.45))
    return p


def sit(t, n):
    p = Pose()
    p.sit = 1.0
    breathe(p, t, n / 2)
    s = sin(TAU * t / n)
    p.add("spine", -3, 1.4 * s)
    p.add("chest", 2, 0, 2.0 * s)
    p.look(-2 + 1.2 * sin(TAU * t / (n / 2)), 4 * sin(TAU * t / n - 0.5), 9 * s)
    p.gaze(0.35 * s, 0.1)
    for side in "LR":
        p.aim[f"upper_arm.{side}"] = ((S[side] * .52, -.10, -.85), 0.8)
        p.aim[f"forearm.{side}"] = ((S[side] * .20, -.62, -.76), 0.8)
        swing = 7 * sin(TAU * t / (n / 3) + (0 if side == "L" else 1.9))
        p.feet[side] = (0, 0, 0, swing)
    p.show(mouthSmile=0.24 + 0.08 * s, eyeBlink=blinks(t, 1.3, 3.9))
    return p


CLIPS = {  # name: (function, seconds, loops, meaning)
    "idle": (idle, 7.0, True, "待机"), "talk": (talk, 5.8, True, "说话"), "listen": (listen, 4.4, True, "倾听"),
    "think": (think, 5.0, True, "思考"), "sit": (sit, 6.0, True, "坐下"),
    "walk": (walk, 0.9333333, True, "走路"), "dance": (dance, 4.0, True, "跳舞"),
    "wave": (wave, 3.0, False, "挥手"), "nod": (nod, 1.3, False, "点头"), "shake": (shake, 1.4, False, "摇头"),
    "hop": (hop, 1.4333333, False, "跳一下"), "cheer": (cheer, 2.7, False, "欢呼"), "bow": (bow, 2.3, False, "鞠躬"),
}


class Solver:
    """Turns Poses into local bone rotations for one measured skeleton."""

    def __init__(self, kind, joints, reach=1.0):
        self.kind, self.reach = kind, reach
        self.bones = plan(kind)
        self.rest = {b: Vector(joints[j]) for b, _, j, _ in self.bones}
        self.tip = {b: Vector(joints[e]) if e else self.rest[b] for b, _, _, e in self.bones}
        self.parent = {b: p for b, p, _, _ in self.bones}

    def translate(self, p):
        """A toy has no limbs: turn limb energy into body language."""
        energy = sum(a * (Vector(d).z + 0.7) for k, (d, a) in p.aim.items() if k.startswith("upper_arm")) / 2
        lean = sum(S[k[-1]] * a for k, (d, a) in p.aim.items() if k.startswith("upper_arm"))
        q = p.turn
        scale = scaled
        head = q.get("neck", Quaternion()) @ q.get("head", Quaternion())
        lift = max(0.0, energy)
        return {"root": Quaternion(),
                "hips": scale(q.get("hips", Quaternion()), 0.9) @ rot(0, 260 * p.hips.x * 0.5),
                "spine": scale(q.get("spine", Quaternion()), 1.3) @ rot(-2.0 * lift, 1.4 * lean),
                "chest": scale(q.get("chest", Quaternion()), 1.3) @ rot(-2.5 * lift, 1.8 * lean),
                "head": scale(head, 0.85)}

    def solve(self, p):
        """-> (rotations, hips offset, root offset, squash)"""
        if self.kind == "toy":
            z = p.lift + 0.25 * p.hips.z
            stretch = p.squash + 0.9 * p.hips.z
            return self.translate(p), Vector((0, 0, 0)), Vector((0, 0, max(0.0, z))), stretch
        world, at, local = {}, {}, {}
        p.hips.z -= 0.007           # soft knees: legs never lock straight
        if p.sit:
            # Rest on the seat: the hip joints come down to the thighs' own
            # half thickness, which the measured foot height tells well.
            low = self.rest["foot.L"].z * 2.0
            p.hips.z -= p.sit * (self.rest["thigh.L"].z - low)
        offset = Vector((0, 0, p.lift))
        for b, parent, _, _ in self.bones:
            if parent is None:
                world[b], at[b], local[b] = Quaternion(), self.rest[b] + offset, Quaternion()
                continue
            if b.startswith(("thigh", "shin", "foot")):
                continue            # legs are solved below
            base = world[parent]
            at[b] = at[parent] + base @ (self.rest[b] - self.rest[parent])
            if b == "hips":
                at[b] += p.hips
            if b in p.aim and self.reach > 0:
                (d, amount) = p.aim[b]
                now = base @ (self.tip[b] - self.rest[b])
                frame = world["chest"]
                goal = frame @ Vector(d).normalized()
                full = now.rotation_difference(goal)
                part = scaled(full, max(-0.4, min(1.12, amount)) * self.reach)
                world[b] = part @ base @ p.turn.get(b, Quaternion())
            else:
                world[b] = base @ p.turn.get(b, Quaternion())
            local[b] = base.inverted() @ world[b]
        for s in "LR":
            self.leg(p, s, world, at, local)
        self.world, self.at = world, at
        return local, p.hips, offset, p.squash

    def leg(self, p, s, world, at, local):
        thigh, shin, foot = f"thigh.{s}", f"shin.{s}", f"foot.{s}"
        dx, dy, dz, pitch = p.feet[s]
        ankle0, toe0 = self.rest[foot], self.tip[foot]
        turn = rot(pitch)
        # Pitch about the toe when pushing off, about the heel when reaching.
        if p.sit:
            return self.seated(s, pitch, world, at, local)
        pivot = toe0 if pitch > 0 else Vector((ankle0.x, ankle0.y + 0.6 * (ankle0.y - toe0.y) * 0.4, 0))
        goal = pivot + turn @ (ankle0 - pivot) + Vector((dx, dy, dz + p.lift))
        base = world["hips"]
        hip = at["hips"] + base @ (self.rest[thigh] - self.rest["hips"])
        a, b = (self.rest[shin] - self.rest[thigh]).length, (ankle0 - self.rest[shin]).length
        line = goal - hip
        far = min(max(line.length, abs(a - b) + 1e-4), (a + b) * 0.9995)
        d = line.normalized()
        along = (a * a - b * b + far * far) / (2 * far)
        out = math.sqrt(max(0.0, a * a - along * along))
        front = base @ Vector((0, -1, 0))
        pole = (front - d * front.dot(d)).normalized()
        knee = hip + d * along + pole * out
        end = hip + d * far
        world[thigh] = (self.rest[shin] - self.rest[thigh]).rotation_difference(knee - hip)
        world[shin] = (ankle0 - self.rest[shin]).rotation_difference(end - knee)
        world[foot] = turn
        at[thigh], at[shin], at[foot] = hip, knee, end
        local[thigh] = base.inverted() @ world[thigh]
        local[shin] = world[thigh].inverted() @ world[shin]
        local[foot] = world[shin].inverted() @ world[foot]

    def seated(self, s, wag, world, at, local):
        """Legs straight out in front, a little apart, toes up and idly wagging."""
        thigh, shin, foot = f"thigh.{s}", f"shin.{s}", f"foot.{s}"
        base = world["hips"]
        at[thigh] = at["hips"] + base @ (self.rest[thigh] - self.rest["hips"])
        out = rot(0, 0, S[s] * 11)
        world[thigh] = out @ rot(-84)
        at[shin] = at[thigh] + world[thigh] @ (self.rest[shin] - self.rest[thigh])
        world[shin] = out @ rot(-91)
        at[foot] = at[shin] + world[shin] @ (self.rest[foot] - self.rest[shin])
        world[foot] = out @ rot(-78 + 0.5 * wag, 0, S[s] * wag)
        local[thigh] = base.inverted() @ world[thigh]
        local[shin] = world[thigh].inverted() @ world[shin]
        local[foot] = world[shin].inverted() @ world[foot]


def comfortable_reach(joints, points, tris, weights, limit=2.45):
    """How far may the arms go before skin that is fused to the body tears?
    Tries the widest pose on the real weights and backs off until it holds."""
    edge = np.unique(np.sort(np.concatenate([tris[:, [0, 1]], tris[:, [1, 2]], tris[:, [2, 0]]]), 1), axis=0)
    size = np.linalg.norm(points[edge[:, 0]] - points[edge[:, 1]], axis=1)
    edge, size = edge[size > 0.0025], size[size > 0.0025]
    for reach in (1.0, 0.85, 0.7, 0.55, 0.42, 0.3):
        solver = Solver("biped", joints, reach)
        solver.solve(cheer(1.36, 2.7))
        out = np.zeros_like(points)
        for i, (b, _, _, _) in enumerate(solver.bones):
            r = np.array(solver.world[b].to_matrix())
            out += weights[:, i:i + 1] * ((points - np.array(solver.rest[b])) @ r.T + np.array(solver.at[b]))
        stretch = np.linalg.norm(out[edge[:, 0]] - out[edge[:, 1]], axis=1) / size
        if np.percentile(stretch, 99) <= limit:
            return reach
    return 0.22


def bake(kind, joints, shapes, reach=1.0):
    """All clips as plain arrays: rotations in body axes, offsets, morphs."""
    solver = Solver(kind, joints, reach)
    names = [b[0] for b in solver.bones]
    out = {}
    for clip, (make, seconds, loops, title) in CLIPS.items():
        frames = round(seconds * FPS)
        q = np.zeros((frames + 1, len(names), 4))
        hips, root, squash = np.zeros((frames + 1, 3)), np.zeros((frames + 1, 3)), np.ones(frames + 1)
        face = np.zeros((frames + 1, len(shapes)))
        for f in range(frames + 1):
            pose = make(0.0 if loops and f == frames else f / FPS, frames / FPS)
            local, h, r, k = solver.solve(pose)
            for i, b in enumerate(names):
                v = local.get(b, Quaternion())
                if f and v.dot(Quaternion(q[f - 1, i])) < 0:
                    v = -v
                q[f, i] = v
            hips[f], root[f], squash[f] = h, r, k
            face[f] = [pose.face.get(s, 0.0) for s in shapes]
        out[clip] = {"title": title, "loop": loops, "frames": frames, "rotation": q, "hips": hips, "root": root,
                     "squash": squash, "face": face}
    return names, out
