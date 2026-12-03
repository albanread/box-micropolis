#!/usr/bin/env python3
"""The moving things drawn again at 64 pixels a tile: train, helicopter,
airplane, ship, monster, tornado, explosion and bus.

    sprites.py              writes ../content/images/sprites_hd64.png (about 2 minutes)
    sprites.py --preview F  and a sheet of every frame over the fine tiles, beside
                            the classic frame, to F

Every frame the engine has (content/images/sprite_TYPE_FRAME.png, the 2008
GPL release) is drawn again by code, four times the size, in the style of
the fine tiles (STYLE.md): ramps of shades, one light from the north west,
soft shadows to the south east.  The classic frames are used only for where
each thing sits in its frame, which way it faces and roughly how big it is;
nothing is traced from them.

Each frame is drawn in a square of 320 pixels: the classic frame (32 or 48
pixels, so 128 or 192 here) with 64 pixels of room on every side for what
the fine drawing adds (shadows, wake, smoke).  It is then cut to what it
covers and packed into one picture of 2048 x 1024, the size of the tile
map's sprite picture (rosgd/include/rosgd/tiles.h), so the engine copies it
whole.  The PNG's text chunk "Micropolis sprites" says where each frame
went, a line a frame:

    TYPE FRAME X Y W H DX DY

X Y W H its place in the picture, DX DY where its top left corner is from
the classic frame's, in fine pixels (4 to a classic one).  The engine
places each by that corner, so the simulation's positions and hit boxes
are unchanged.  A frame that draws nothing (the train in a tunnel) has no
line.

Vehicles are modelled from above in their own frame (forward, starboard),
turned to their heading, and lit from a height field; aircraft cast a
shadow on the ground as far off as they are high.
"""
import math
import os
import sys

import numpy as np
from PIL import Image
from PIL.PngImagePlugin import PngInfo
from scipy import ndimage

from hdlib import PAL, hx, sd_box, sd_circle, sd_segment, smoothstep, pnoise

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, '..', 'content', 'images', 'sprites_hd64.png')

K = 4               # fine pixels to a classic pixel (64-pixel tiles over 16)
SS = 4              # supersampling: the drawing is made at K*SS pixels to a classic pixel
N = K * SS
MARGIN = 16         # classic pixels of room round the classic frame
CELL = (48 + 2 * MARGIN) * K        # 320: a frame's room as it is drawn
ATLAS_W, ATLAS_H = 2048, 1024      # the engine's sprite picture (rosgd/include/rosgd/tiles.h)
TABLE_KEY = 'Micropolis sprites'

# the light: from the upper left (north west), high (STYLE.md)
LIGHT = np.array([-0.52, -0.46, 0.72])
LIGHT = LIGHT / np.linalg.norm(LIGHT)
SHADOW_DIR = np.array([0.80, 0.42])

# type: (classic frame size, frames)
TYPES = {1: (32, 5), 2: (32, 8), 3: (48, 11), 4: (48, 8), 5: (48, 16), 6: (48, 3), 7: (48, 6), 8: (32, 4)}

# headings (degrees from north, clockwise) of the eight-way frames
DIR8 = [0, 45, 90, 135, 180, 225, 270, 315]


def rgb(h):
    return hx(h)


# ---------------------------------------------------------------- the frame
class Frame:
    """One frame, drawn at N pixels a classic pixel; X, Y in classic pixels
    from the classic frame's top left corner (so -MARGIN .. size+MARGIN)."""

    def __init__(self, size):
        self.size = size
        self.W = (size + 2 * MARGIN) * N
        u = (np.arange(self.W) + 0.5) / N - MARGIN
        self.X, self.Y = np.meshgrid(u, u)
        z = np.zeros((self.W, self.W))
        self.alb = np.zeros((self.W, self.W, 3))
        self.h = z.copy()
        self.a = z.copy()
        self.gloss = z.copy()
        self.emit = z.copy()
        self.under = []         # (rgb, alpha) below the body, bottom first
        self.over = []          # (rgb, alpha) above it
        self.cx = self.cy = 0.0
        self.scale = 1.0
        self.fx, self.fy = 0.0, -1.0

    # the model's own frame: u forward, v to starboard, in classic pixels
    def place(self, cx, cy, heading, scale=1.0):
        self.cx, self.cy = cx, cy
        t = math.radians(heading)
        self.fx, self.fy = math.sin(t), -math.cos(t)
        dx, dy = self.X - cx, self.Y - cy
        self.U = (dx * self.fx + dy * self.fy) / scale
        self.V = (dx * -self.fy + dy * self.fx) / scale
        self.scale = scale

    def to_xy(self, u, v):
        s = self.scale
        return (self.cx + (u * self.fx - v * self.fy) * s, self.cy + (u * self.fy + v * self.fx) * s)

    def cov(self, sd, soft=1.0):
        """coverage from a signed distance in model units"""
        return np.clip(0.5 - sd * self.scale * N / (soft * SS * 0.9), 0, 1)

    def part(self, sd, col, z=0.0, bulge=0.0, r=1.0, gloss=0.0, emit=0.0, alpha=1.0, decal=False, soft=1.0):
        """a solid piece: coverage from sd, its colour, a height z with a
        rounded rise of `bulge` over `r` from its edge; a decal only paints"""
        a = self.cov(sd, soft) * alpha
        col = np.asarray(col, float)
        if col.ndim == 1:
            col = col[None, None, :]
        a3 = a[..., None]
        self.alb = self.alb * (1 - a3) + col * a3
        if not decal:
            hp = z + bulge * np.sqrt(np.clip(-sd / r, 0, 1))
            self.h = self.h * (1 - a) + hp * a
            self.a = self.a + a * (1 - self.a)
        self.gloss = self.gloss * (1 - a) + gloss * a
        self.emit = self.emit * (1 - a) + emit * a
        return a

    def lit(self):
        h = ndimage.gaussian_filter(self.h, 0.25 * N)
        gy, gx = np.gradient(h, 1.0 / N)
        nx, ny, nz = -gx, -gy, np.ones_like(h)
        ln = np.sqrt(nx * nx + ny * ny + nz * nz)
        ndl = (nx * LIGHT[0] + ny * LIGHT[1] + nz * LIGHT[2]) / ln
        diff = np.clip(ndl, 0, 1) / LIGHT[2]
        shade = 0.30 + 0.70 * diff
        # a little light from the sky on everything that faces up
        hv = np.array([LIGHT[0], LIGHT[1], LIGHT[2] + 1.0])
        hv /= np.linalg.norm(hv)
        ndh = np.clip((nx * hv[0] + ny * hv[1] + nz * hv[2]) / ln, 0, 1)
        spec = self.gloss * ndh ** 40 * 0.7
        col = self.alb * shade[..., None] + spec[..., None]
        e = self.emit[..., None]
        col = col * (1 - e) + self.alb * e
        return np.clip(col, 0, 1)

    def shadow(self, dx, dy, strength=0.42, blur=0.6, mask=None):
        """the body's shadow on the ground, (dx, dy) classic pixels away"""
        m = self.a if mask is None else mask
        s = ndimage.shift(m, (dy * N, dx * N), order=1, mode='constant')
        s = ndimage.gaussian_filter(s, blur * N)
        self.under.append((rgb('#0e1024'), s * strength))

    def outline(self, width=0.30, strength=0.55, col='#1a1418'):
        """a dark rim round the silhouette, so that it reads on any ground"""
        r = int(width * N)
        yy, xx = np.mgrid[-r:r + 1, -r:r + 1]
        disk = (xx * xx + yy * yy) <= r * r
        d = ndimage.grey_dilation(self.a, footprint=disk)
        return rgb(col), np.clip(d - self.a * 0.0, 0, 1) * strength

    def compose(self, rim=True):
        """the layers into premultiplied RGBA at N to a classic pixel"""
        col = np.zeros((self.W, self.W, 3))
        alpha = np.zeros((self.W, self.W))

        def over(c, a):
            nonlocal col, alpha
            c = np.asarray(c, float)
            if c.ndim == 1:
                c = c[None, None, :]
            a = np.clip(a, 0, 1)
            col = c * a[..., None] + col * (1 - a[..., None])
            alpha = a + alpha * (1 - a)

        for c, a in self.under:
            over(c, a)
        if rim:
            over(*self.outline())
        over(self.lit(), self.a)
        for c, a in self.over:
            over(c, a)
        return col, alpha


def downsample(col, alpha):
    """N to a classic pixel -> K (box filter, premultiplied)"""
    W = col.shape[0] // SS
    c = col.reshape(W, SS, W, SS, 3).mean(axis=(1, 3))
    a = alpha.reshape(W, SS, W, SS).mean(axis=(1, 3))
    return c, a


def sd_poly(X, Y, pts):
    """signed distance to a polygon (negative inside)"""
    pts = np.asarray(pts, float)
    d = np.full(X.shape, np.inf)
    s = np.ones(X.shape)
    n = len(pts)
    for i in range(n):
        ax, ay = pts[i - 1]
        bx, by = pts[i]
        ex, ey = bx - ax, by - ay
        wx, wy = X - ax, Y - ay
        t = np.clip((wx * ex + wy * ey) / (ex * ex + ey * ey), 0, 1)
        d = np.minimum(d, np.hypot(wx - ex * t, wy - ey * t))
        c1 = Y >= ay
        c2 = Y < by
        c3 = ex * wy > ey * wx
        flip = (c1 & c2 & c3) | (~c1 & ~c2 & ~c3)
        s = np.where(flip, -s, s)
    return s * d


def sd_ellipse(X, Y, cx, cy, rx, ry):
    """an approximate signed distance to an ellipse"""
    k = np.hypot((X - cx) / rx, (Y - cy) / ry)
    return (k - 1) * min(rx, ry)


def sd_capsule(X, Y, ax, ay, bx, by, r):
    return sd_segment(X, Y, ax, ay, bx, by) - r


def sd_taper(X, Y, ax, ay, bx, by, ra, rb):
    """a segment whose radius runs from ra at a to rb at b"""
    px, py = X - ax, Y - ay
    dx, dy = bx - ax, by - ay
    L2 = dx * dx + dy * dy
    h = np.clip((px * dx + py * dy) / L2, 0, 1)
    return np.hypot(px - dx * h, py - dy * h) - (ra + (rb - ra) * h)


def tex(fr, period, seed, lo=0.0, hi=1.0):
    """gentle noise over the frame (fine detail for paint, scales, dust)"""
    rng = np.random.default_rng(seed)
    g = rng.random((64, 64))
    u = (fr.X + MARGIN) / period
    v = (fr.Y + MARGIN) / period
    i0, j0 = np.floor(u).astype(int), np.floor(v).astype(int)
    fu, fv = u - i0, v - j0
    fu, fv = fu * fu * (3 - 2 * fu), fv * fv * (3 - 2 * fv)
    a = g[j0 % 64, i0 % 64]
    b = g[j0 % 64, (i0 + 1) % 64]
    c = g[(j0 + 1) % 64, i0 % 64]
    d = g[(j0 + 1) % 64, (i0 + 1) % 64]
    n = (a * (1 - fu) + b * fu) * (1 - fv) + (c * (1 - fu) + d * fu) * fv
    return lo + (hi - lo) * n


# ---------------------------------------------------------------- train and bus
def railcar(fr):
    """a two-ended diesel railcar, 25 x 9 classic pixels"""
    U, V = fr.U, fr.V
    L, Wd = 12.6, 4.4
    body = sd_box(U, V, -L, -Wd, L, Wd, 1.6)
    fr.shadow(1.3, 0.75, 0.40, 0.45, mask=fr.cov(body))
    # bogies show a little past the body
    for u0 in (-8.0, 8.0):
        fr.part(sd_box(U, V, u0 - 2.4, -Wd - 0.5, u0 + 2.4, Wd + 0.5, 0.6), PAL['steel'][1], z=0.5, bulge=0.3, r=0.4)
    fr.part(body, PAL['concrete'](0.80), z=2.0, bulge=1.6, r=2.2, gloss=0.5)
    # the roof: a raised spine, two cooling units, a fan grille
    fr.part(sd_box(U, V, -9.5, -2.2, 9.5, 2.2, 1.0), PAL['concrete'](0.62), z=3.6, bulge=0.3, r=0.6, gloss=0.3)
    for u0 in (-5.2, 5.2):
        fr.part(sd_box(U, V, u0 - 2.4, -1.7, u0 + 2.4, 1.7, 0.5), PAL['steel'](0.55), z=4.2, bulge=0.4, r=0.5, gloss=0.4)
        grille = (np.abs(((U - u0) * 1.6) % 1 - 0.5) < 0.22) & (np.abs(U - u0) < 2.0) & (np.abs(V) < 1.3)
        fr.part(np.where(grille, -1.0, 1.0), PAL['steel'][1], decal=True, soft=3.0)
    fr.part(sd_circle(U, V, 0.0, 0.0, 1.2), PAL['steel'][1], z=3.8, bulge=-0.3, r=0.6)
    # a red band round the sides, and both cab ends red with dark windscreens
    side = np.abs(np.abs(V) - (Wd - 0.55)) < 0.45
    fr.part(np.where(side & (np.abs(U) < L - 2.6), -1.0, 1.0), PAL['brick'](0.62), decal=True, soft=2.0)
    for s in (-1, 1):
        nose = sd_box(U * s, V, L - 2.8, -Wd, L, Wd, 1.6)
        fr.part(np.maximum(body, nose), PAL['roof_red'](0.62), decal=True, gloss=0.6)
        fr.part(sd_box(U * s, V, L - 2.6, -Wd + 0.9, L - 1.4, Wd - 0.9, 0.4), PAL['glass'](0.32), decal=True, gloss=1.0)
        for v0 in (-Wd + 0.9, Wd - 0.9):
            fr.part(sd_circle(U * s, V, L - 0.45, v0, 0.42), rgb('#fff6d0'), decal=True, emit=1.0)


def bus(fr):
    """a city bus, 20 x 8 classic pixels, cream with a red band"""
    U, V = fr.U, fr.V
    L, Wd = 10.2, 3.9
    body = sd_box(U, V, -L, -Wd, L, Wd, 1.1)
    fr.shadow(1.2, 0.7, 0.40, 0.45, mask=fr.cov(body))
    fr.part(body, rgb('#efe6cf'), z=2.2, bulge=1.3, r=1.6, gloss=0.4)
    # windows down both sides
    win = (np.abs(np.abs(V) - (Wd - 0.55)) < 0.42) & (np.abs(U) < L - 1.4) & (np.abs(((U + 0.7) / 2.2) % 1 - 0.5) < 0.40)
    fr.part(np.where(win, -1.0, 1.0), PAL['glass'](0.35), decal=True, gloss=1.0, soft=2.0)
    band = (np.abs(np.abs(V) - (Wd - 0.05)) < 0.35)
    fr.part(np.where(band, -1.0, 1.0), PAL['brick'](0.6), decal=True, soft=2.0)
    # the roof: an air unit and two hatches
    fr.part(sd_box(U, V, -7.6, -2.1, -3.0, 2.1, 0.6), PAL['concrete'](0.74), z=3.9, bulge=0.4, r=0.5, gloss=0.3)
    for u0 in (1.5, 5.5):
        fr.part(sd_box(U, V, u0 - 0.9, -1.2, u0 + 0.9, 1.2, 0.3), PAL['concrete'](0.55), decal=True)
    for s in (-1, 1):
        fr.part(sd_box(U * s, V, L - 1.0, -Wd + 0.6, L - 0.2, Wd - 0.6, 0.3), PAL['glass'](0.3), decal=True, gloss=1.0)
        for v0 in (-Wd + 0.6, Wd - 0.6):
            fr.part(sd_circle(U * s, V, L - 0.3, v0, 0.38), rgb('#fff6d0'), decal=True, emit=1.0)


TRAIN_HEAD = [0, 90, 135, 45]       # frames 0-3: north-south, east-west, the two diagonals


def train(f):
    fr = Frame(32)
    if f == 4:
        return fr                   # hidden (in a tunnel): nothing
    c = [(17.5, 15.5), (16.5, 15.5), (16.0, 16.0), (15.5, 16.0)][f]
    fr.place(c[0], c[1], TRAIN_HEAD[f])
    railcar(fr)
    return fr


def bus_frame(f):
    fr = Frame(32)
    c = [(17.5, 15.5), (16.5, 15.5), (16.0, 16.0), (15.5, 16.0)][f]
    fr.place(c[0], c[1], TRAIN_HEAD[f])
    bus(fr)
    return fr


# ---------------------------------------------------------------- helicopter
COPTER_HUB = [(16, 12), (18, 14), (20, 16), (19, 18), (18, 20), (16, 18), (12, 16), (17, 14)]


def helicopter(f):
    fr = Frame(32)
    cx, cy = COPTER_HUB[f]
    fr.place(cx, cy, DIR8[f])
    U, V = fr.U, fr.V
    body = sd_ellipse(U, V, 1.2, 0, 5.6, 3.0)
    boom = sd_taper(U, V, -3.0, 0, -17.5, 0, 1.3, 0.55)
    fin = sd_box(U, V, -19.0, -0.5, -16.0, 0.5, 0.3)
    tailplane = sd_box(U, V, -15.2, -2.6, -14.0, 2.6, 0.3)
    hull = np.minimum(np.minimum(body, boom), np.minimum(fin, tailplane))
    # skids under the cabin
    for s in (-1, 1):
        fr.part(sd_capsule(U, V, -3.2, 2.9 * s, 4.2, 2.9 * s, 0.32), PAL['steel'][1], z=0.4, bulge=0.2, r=0.3)
    fr.part(hull, PAL['concrete'](0.78), z=1.6, bulge=1.8, r=2.4, gloss=0.6)
    fr.part(boom, PAL['concrete'](0.70), z=1.5, bulge=0.7, r=1.0, gloss=0.5)
    # a red band and the tail, the canopy at the nose
    fr.part(np.maximum(hull, np.abs(U + 6.5) - 1.0), PAL['brick'](0.62), decal=True)
    fr.part(fin, PAL['brick'](0.55), z=2.6, bulge=0.4, r=0.4)
    canopy = np.maximum(sd_ellipse(U, V, 3.6, 0, 3.4, 2.5), -(U - 2.2))
    fr.part(canopy, PAL['glass'](0.30), z=2.6, bulge=1.2, r=1.6, gloss=1.0)
    fr.part(sd_box(U, V, -2.4, -1.4, 0.2, 1.4, 0.6), PAL['steel'](0.45), z=3.8, bulge=0.4, r=0.5)
    # the rotors, turning: a pale disc, two blades caught by the light, a red tip ring
    rotor = sd_circle(fr.X, fr.Y, cx, cy, 11.6)
    disc = fr.cov(rotor, 2.0)
    fr.shadow(5.4, 2.8, 0.40, 0.8)
    fr.under.append((rgb('#0e1024'), ndimage.gaussian_filter(ndimage.shift(disc, (2.8 * N, 5.4 * N), order=1), 1.0 * N) * 0.12))
    ring = np.abs(rotor + 0.35) - 0.35
    over_col = np.zeros(fr.X.shape + (3,)) + PAL['concrete'](0.85)
    over_a = disc * 0.2
    ang = math.radians(DIR8[f] + 25)
    blades = np.full(fr.X.shape, np.inf)
    for k in range(2):
        a = ang + k * math.pi / 2
        ex, ey = math.cos(a) * 11.2, math.sin(a) * 11.2
        blades = np.minimum(blades, sd_capsule(fr.X, fr.Y, cx - ex, cy - ey, cx + ex, cy + ey, 0.38))
    ba = fr.cov(blades, 1.5) * 0.55
    over_col = over_col * (1 - ba[..., None]) + PAL['steel'][1] * ba[..., None]
    over_a = over_a + ba * (1 - over_a)
    ra = fr.cov(ring, 1.5) * 0.9
    over_col = over_col * (1 - ra[..., None]) + PAL['fire'](0.22) * ra[..., None]
    over_a = over_a + ra * (1 - over_a)
    hub = fr.cov(sd_circle(fr.X, fr.Y, cx, cy, 0.9))
    over_col = over_col * (1 - hub[..., None]) + PAL['steel'][2] * hub[..., None]
    over_a = over_a + hub * (1 - over_a)
    fr.over.append((over_col, over_a))
    # the tail rotor, a yellow blur on the fin's side
    tx, ty = fr.to_xy(-17.6, 1.1)
    tr = fr.cov(sd_circle(fr.X, fr.Y, tx, ty, 2.3), 1.5)
    fr.over.append((PAL['ind'](0.7), tr * 0.55))
    return fr


# ---------------------------------------------------------------- airplane
PLANE_C = [(23.5, 24.5), (24.0, 23.0), (23.5, 25.5), (26.0, 24.0), (25.5, 23.5), (22.0, 24.0), (25.5, 24.5),
           (25.0, 22.0), (22.5, 22.5), (25.5, 21.5), (22.5, 21.0)]


def jet(fr):
    """a twin-engined airliner, 45 long, 31 across the wings"""
    U, V = fr.U, fr.V
    fus = np.maximum(sd_box(U, V, -21.0, -2.2, 19.0, 2.2, 2.0), -(22.0 - U))
    nose = sd_ellipse(U, V, 18.0, 0, 4.4, 2.2)
    tailcone = sd_taper(U, V, -16.0, 0, -22.4, 0, 2.2, 0.7)
    fus = np.minimum(np.minimum(np.maximum(fus, U - 18.0), nose), tailcone)
    tail = sd_poly(U, V, [(-15.0, 0), (-19.8, 7.4), (-21.8, 7.4), (-21.0, 0), (-21.8, -7.4), (-19.8, -7.4)])
    for s in (-1, 1):
        fr.part(sd_poly(U, V * s, [(7.5, 0), (-1.8, 15.6), (-4.6, 15.6), (-5.6, 0)]) - 0.1, PAL['concrete'](0.74),
                z=1.0, bulge=0.5, r=1.6, gloss=0.6)
    fr.part(tail, PAL['concrete'](0.74), z=1.4, bulge=0.4, r=1.2, gloss=0.6)
    for s in (-1, 1):
        fr.part(sd_capsule(U, V, 0.6, 6.6 * s, 6.0, 6.6 * s, 1.05), PAL['steel'](0.5), z=1.6, bulge=0.9, r=1.0, gloss=0.8)
        fr.part(sd_circle(U, V, 6.2, 6.6 * s, 0.7), PAL['steel'][0], decal=True)
    fr.part(fus, PAL['concrete'](0.95), z=2.6, bulge=2.0, r=2.2, gloss=0.8)
    # windows down both sides, the flight deck, a red and blue cheat line, the fin
    win = (np.abs(np.abs(V) - 1.55) < 0.30) & (U > -14.0) & (U < 14.0) & (np.abs((U / 1.1) % 1 - 0.5) < 0.28)
    fr.part(np.where(win, -1.0, 1.0), PAL['glass'](0.25), decal=True, soft=2.0)
    fr.part(np.maximum(sd_ellipse(U, V, 18.4, 0, 1.5, 1.75), -(U - 17.6)), PAL['glass'](0.22), decal=True, gloss=1.0)
    stripe = (np.abs(np.abs(V) - 2.0) < 0.22) & (U > -18.0) & (U < 16.0)
    fr.part(np.where(stripe, -1.0, 1.0), PAL['com'](0.35), decal=True, soft=2.0)
    fin = sd_taper(U, V, -14.6, 0, -22.2, 0, 0.75, 0.45)
    fr.part(fin, PAL['roof_red'](0.66), z=6.0, bulge=0.6, r=0.6, gloss=0.6)
    # navigation lights: red to port, green to starboard
    fr.part(sd_circle(U, V, -3.4, -15.3, 0.6), rgb('#ff3a2a'), decal=True, emit=1.0)
    fr.part(sd_circle(U, V, -3.4, 15.3, 0.6), rgb('#3aff6a'), decal=True, emit=1.0)


def airplane(f):
    fr = Frame(48)
    cx, cy = PLANE_C[f]
    if f < 8:
        head, scale, alt = DIR8[f], 1.0, 1.0
    else:
        # taking off, eastward: on the ground at frame 10, climbing to 8
        head, scale, alt = 90, [0.91, 0.82, 0.62][f - 8], [0.55, 0.25, 0.04][f - 8]
    fr.place(cx, cy, head, scale)
    jet(fr)
    sx, sy = 10.0 * alt + 0.8, 5.2 * alt + 0.5
    fr.shadow(sx, sy, 0.46 - 0.08 * alt, 0.35 + 0.5 * alt)
    fr.under.insert(0, fr.under.pop())
    return fr


# ---------------------------------------------------------------- ship
SHIP_C = [(26, 24), (28, 20.5), (27, 23), (29, 27.5), (26, 27), (21, 27.5), (23, 23), (22, 20.5)]


def ship(f):
    fr = Frame(48)
    cx, cy = SHIP_C[f]
    fr.place(cx, cy, DIR8[f])
    U, V = fr.U, fr.V
    L, Wd = 19.5, 5.2
    hull = sd_poly(U, V, [(L, 0), (L - 6, Wd), (-L + 2.5, Wd), (-L, Wd - 1.6), (-L, -Wd + 1.6), (-L + 2.5, -Wd), (L - 6, -Wd)])
    hull = hull - 0.4
    # the wake: two arms of foam from the stern and a bow wave, on the water
    wake = np.zeros(U.shape)
    back = np.clip(-(U + L - 1.0), 0, None)          # distance astern
    for s in (-1, 1):
        arm = np.abs(V * s - (Wd - 0.5) - back * 0.42)
        wake = np.maximum(wake, np.exp(-(arm / (0.7 + back * 0.06)) ** 2) * np.exp(-back / 9.0) * (back > 0))
    trail = np.exp(-(V / (2.0 + back * 0.12)) ** 2) * np.exp(-back / 6.0) * (back > 0)
    wake = np.maximum(wake, trail * (0.55 + 0.45 * tex(fr, 1.3, 7)))
    sidewash = np.exp(-(np.maximum(hull, 0) / 0.9) ** 2) * (hull > 0) * smoothstep(-L, L, U) * 0.8
    wake = np.maximum(wake, sidewash)
    wake *= 0.65 + 0.35 * tex(fr, 0.9, 11)
    fr.under.append((PAL['water'][2], fr.cov(hull - 0.8, 3.0) * 0.30))
    fr.under.append((PAL["water"][8], np.clip(wake * 1.15, 0, 1) * 0.9))
    # the hull: dark steel sides, a red line where it meets the water, a deck
    fr.part(hull, PAL['brick'](0.48), z=0.6, bulge=0.4, r=0.6, gloss=0.3)
    fr.part(hull + 0.55, PAL['steel'](0.18), z=1.6, bulge=0.6, r=0.8, gloss=0.5)
    deck = hull + 1.2
    fr.part(deck, PAL['timber'](0.72), z=2.2, bulge=0.1, r=0.5)
    planks = np.abs(((V + 10) / 0.9) % 1 - 0.5) < 0.08
    fr.part(np.where(planks & (deck < 0), -1.0, 1.0), PAL['timber'](0.45), decal=True, soft=2.0, alpha=0.6)
    # forward: two cargo hatches
    for u0 in (7.0, 11.2):
        fr.part(sd_box(U, V, u0 - 1.6, -2.4, u0 + 1.6, 2.4, 0.3), PAL['steel'](0.45), z=2.9, bulge=0.3, r=0.4, gloss=0.3)
        ribs = np.abs((((U - u0) / 0.8) % 1) - 0.5) < 0.12
        fr.part(np.where(ribs & (np.abs(U - u0) < 1.5) & (np.abs(V) < 2.3), -1.0, 1.0), PAL['steel'](0.3), decal=True, soft=2.0)
    # aft: the white superstructure, its bridge windows, two orange funnels
    fr.part(sd_box(U, V, -12.6, -3.2, 2.6, 3.2, 0.8), PAL['concrete'](0.92), z=4.2, bulge=0.8, r=0.8, gloss=0.4)
    fr.part(sd_box(U, V, -1.0, -3.6, 2.8, 3.6, 0.6), PAL['concrete'](0.98), z=5.6, bulge=0.6, r=0.6, gloss=0.4)
    fr.part(sd_box(U, V, 2.0, -3.0, 2.7, 3.0, 0.2), PAL['glass'](0.3), decal=True, gloss=1.0)
    for u0 in (-8.6, -3.8):
        fr.part(sd_ellipse(U, V, u0, 0, 1.9, 1.5), PAL['fire'](0.46), z=7.5, bulge=0.6, r=0.6, gloss=0.4)
        fr.part(sd_ellipse(U, V, u0 - 0.2, 0, 1.2, 0.9), PAL['steel'][0], z=7.0, decal=False)
    fr.shadow(2.2, 1.15, 0.30, 0.6, mask=fr.cov(sd_box(U, V, -12.6, -3.6, 2.8, 3.6, 0.8)))
    return fr


# ---------------------------------------------------------------- monster
MON_C = [(24.5, 25.5), (25.0, 26.0), (23.5, 26.5), (22.0, 24.5), (24.0, 24.0), (24.5, 23.5), (23.5, 23.0),
         (24.0, 23.0), (26.0, 23.5), (24.0, 25.5), (24.0, 25.0), (24.0, 22.5), (25.0, 24.5), (24.0, 24.0),
         (24.5, 24.5), (24.0, 25.0)]
MON_HEAD = [45, 135, 225, 315]
STAND_HEAD = [0, 90, 180, 270]


def creature(fr, step, rearing=False):
    """a great orange lizard, seen from above, 40 classic pixels head to
    tail; step -1, 0, 1 is where it is in its stride"""
    U, V = fr.U, fr.V
    skin = PAL['fire'](0.44 + 0.12 * tex(fr, 0.9, 3))
    dark = PAL['brick'](0.42)
    sway = 2.2 * step
    # the tail, swinging against the stride
    pts = [(-6.0, 0.0), (-11.0, -0.6 * sway), (-16.0, -1.4 * sway), (-20.5, -0.8 * sway + 1.0), (-23.5, 0.6 * sway + 2.4)]
    tail = np.full(U.shape, np.inf)
    rr = [3.6, 2.8, 1.9, 1.1, 0.5]
    for i in range(len(pts) - 1):
        (au, av), (bu, bv) = pts[i], pts[i + 1]
        tail = np.minimum(tail, sd_taper(U, V, au, av, bu, bv, rr[i], rr[i + 1]))
    # four legs, the diagonal pairs together
    legs = []
    for (hu, hv, ph) in [(6.0, 4.4, 1), (6.0, -4.4, -1), (-4.0, 4.6, -1), (-4.0, -4.6, 1)]:
        s = 1 if hv > 0 else -1
        fu = hu + 2.6 * step * ph + (3.5 if rearing and hu > 0 else 0)
        fv = hv + 3.6 * s
        knee = (hu + fu) / 2 - 0.4 * (1 if hu > 0 else -1), hv + 2.6 * s
        leg = np.minimum(sd_taper(U, V, hu, hv, knee[0], knee[1], 2.0, 1.4), sd_taper(U, V, knee[0], knee[1], fu, fv, 1.4, 1.1))
        foot = sd_ellipse(U, V, fu + 0.6, fv, 1.6, 1.3)
        legs.append((leg, foot, fu, fv, s))
    for leg, foot, fu, fv, s in legs:
        fr.part(np.minimum(leg, foot), skin * 0.92, z=2.0, bulge=1.6, r=1.6, gloss=0.25)
        for k in (-1, 0, 1):                # claws
            fr.part(sd_capsule(U, V, fu + 1.6, fv + 0.7 * k, fu + 2.6, fv + 1.0 * k, 0.28), rgb('#f4ead0'), z=2.4, bulge=0.2, r=0.3)
    fr.part(tail, skin, z=2.0, bulge=2.2, r=2.6, gloss=0.25)
    body = sd_ellipse(U, V, 2.0, 0, 9.4, 5.6)
    fr.part(body, skin, z=3.0, bulge=3.6, r=4.5, gloss=0.25)
    hu0 = 13.5 + (1.5 if rearing else 0)
    neck = sd_taper(U, V, 8.0, 0, hu0, 0, 3.4, 2.6)
    head = sd_ellipse(U, V, hu0 + 1.6, 0, 3.6, 2.8)
    fr.part(np.minimum(neck, head), skin, z=4.0 + (2.0 if rearing else 0), bulge=2.2, r=2.6, gloss=0.3)
    snout = sd_ellipse(U, V, hu0 + 4.2, 0, 1.8, 1.9)
    fr.part(snout, skin * 1.05, z=4.5 + (2.0 if rearing else 0), bulge=1.2, r=1.4, gloss=0.3)
    if rearing:                             # the jaws open
        fr.part(sd_ellipse(U, V, hu0 + 5.0, 0, 1.5, 1.0), PAL['brick'](0.25), decal=True)
        for k in (-1, 1):
            fr.part(sd_circle(U, V, hu0 + 4.8, 0.9 * k, 0.28), rgb('#fff8e8'), decal=True)
    # eyes, yellow and bright; nostrils
    for k in (-1, 1):
        fr.part(sd_ellipse(U, V, hu0 + 2.2, 1.7 * k, 0.75, 0.55), PAL['ind'](0.75), z=6.5, bulge=0.3, r=0.4, emit=0.6, gloss=1.0)
        fr.part(sd_circle(U, V, hu0 + 2.4, 1.7 * k, 0.24), rgb('#1a0a04'), decal=True)
        fr.part(sd_circle(U, V, hu0 + 5.3, 0.6 * k, 0.22), dark, decal=True)
    # the scales: a darker mottle, and plates down the spine, red to gold
    mott = tex(fr, 0.75, 21)
    spot = np.where((mott > 0.62) & ((body < 0) | (tail < 0)), -1.0, 1.0)
    fr.part(spot, dark, decal=True, alpha=0.30, soft=3.0)
    spine = [(10.0, 0), (7.0, 0), (4.0, 0), (1.0, 0), (-2.0, 0), (-5.0, 0)] + [(u, v) for u, v in pts[1:4]]
    for i, (u0, v0) in enumerate(spine):
        r = 1.3 - 0.07 * i
        pl = sd_poly(U, V, [(u0 + r * 1.3, v0), (u0, v0 + r * 0.7), (u0 - r * 1.1, v0), (u0, v0 - r * 0.7)])
        fr.part(pl, PAL['fire'](0.20), z=7.2 - 0.25 * i, bulge=1.4, r=0.6, gloss=0.5)
        fr.part(pl + r * 0.35, PAL['fire'](0.62), decal=True)
    fr.shadow(2.4, 1.3, 0.42, 0.7)


def monster(f):
    fr = Frame(48)
    cx, cy = MON_C[f]
    if f < 12:
        fr.place(cx, cy, MON_HEAD[f // 3], 1.3)
        creature(fr, [-1, 0, 1][f % 3])
    else:
        fr.place(cx, cy, STAND_HEAD[f - 12], 1.3)
        creature(fr, 0, rearing=True)
    return fr


# ---------------------------------------------------------------- tornado
def tornado(f):
    fr = Frame(48)
    X, Y = fr.X, fr.Y
    bx = [21.0, 22.5, 22.0][f]              # where it touches the ground
    sway = [-1.0, 0.0, 1.0][f]
    ph = [0.0, 0.33, 0.66][f]
    top, base = 4.0, 46.5
    t = np.clip((base - Y) / (base - top), 0, 1)           # 0 at the ground, 1 at the cloud
    # an S-shaped spine, bending to and fro from frame to frame
    spine = bx + 4.5 * np.sin(t * math.pi * 0.9) - 7.0 * t + sway * 2.2 * np.sin(t * math.pi * 1.6)
    half = 1.3 + 15.0 * t ** 1.8
    s = (X - spine) / half                                 # across the funnel, -1 .. 1
    inside = np.clip((1 - np.abs(s)) * half * 1.2, 0, 1) * (Y > top - 2) * (Y < base + 0.3)
    edge = smoothstep(0.0, 0.25, 1 - np.abs(s))
    band = 0.5 + 0.5 * np.sin(Y * 1.3 + np.arcsin(np.clip(s, -1, 1)) * 4.0 + ph * 2 * math.pi)
    streak = tex(fr, 0.6, 5 + f)
    # lit from the west: the left of the funnel pale, the right dark
    shade = 0.12 + 0.34 * (0.5 - 0.5 * s) + 0.20 * band + 0.10 * streak + 0.08 * t
    col = PAL['steel'](np.clip(shade, 0, 1))
    a = inside * edge * (0.86 + 0.12 * band) * smoothstep(0.0, 0.06, t + 0.01)
    # the cloud it hangs from: dark, lumpy, lit on its upper left
    cloud = np.zeros(X.shape)
    lit = np.zeros(X.shape)
    rng = np.random.default_rng(40 + f)
    ctop = bx - 7.0 + 4.5 * math.sin(math.pi * 0.9)
    for k in range(26):
        px = ctop + rng.uniform(-16, 16)
        py = top + rng.uniform(-2.0, 3.5) + abs(px - ctop) * 0.08
        r = rng.uniform(2.6, 4.6)
        c = fr.cov(sd_circle(X, Y, px, py, r), 12.0)
        l = np.clip(1 - np.hypot(X - (px - r * 0.45), Y - (py - r * 0.45)) / r, 0, 1)
        lit = np.where(c > cloud, l, lit)
        cloud = np.maximum(cloud, c)
    ccol = PAL['roof_slate'](np.clip(0.30 + 0.45 * lit + 0.20 * tex(fr, 1.0, 9), 0, 1))
    # dust and wreckage thrown up round the foot
    dust = np.zeros(X.shape)
    for k in range(18):
        ang = rng.uniform(0, 2 * math.pi)
        d = rng.uniform(0.5, 7.0)
        px, py = bx + math.cos(ang) * d * 1.3, base - 1.2 + math.sin(ang) * d * 0.4 - rng.uniform(0, 4.5)
        dust = np.maximum(dust, fr.cov(sd_circle(X, Y, px, py, rng.uniform(1.8, 3.4)), 8.0) * 0.9)
    dust *= (Y < base + 2.0)
    dcol = PAL['dirt'](0.30 + 0.35 * tex(fr, 0.8, 13 + f))
    bits = (tex(fr, 0.35, 17 + f) > 0.80) & (dust > 0.25)
    whirl = (tex(fr, 0.3, 23 + f) > 0.86) & (np.abs(s) > 0.95) & (np.abs(s) < 1.7) & (t < 0.45) & (t > 0.02)
    fr.under.append((rgb('#0e1024'), fr.cov(sd_ellipse(X, Y, bx + 3.0, base, 9.0, 2.4), 8.0) * 0.35))
    fr.over.append((dcol, dust * 0.9))
    fr.over.append((col, a))
    fr.over.append((PAL['timber'][1], (bits | whirl) * 0.9))
    fr.over.append((ccol, cloud * 0.97))
    return fr


# ---------------------------------------------------------------- explosion
def explosion(f):
    fr = Frame(48)
    X, Y = fr.X, fr.Y
    cx, cy = 24.0, 24.0
    rng = np.random.default_rng(70 + f)
    d = np.hypot(X - cx, Y - cy)
    ang = np.arctan2(Y - cy, X - cx)
    lump = tex(fr, 1.4, 31 + f) - 0.5
    R = [7.0, 12.0, 16.5, 19.5, 21.5, 22.5][f]
    heat = [1.0, 0.95, 0.8, 0.55, 0.3, 0.12][f]
    smoke_amt = [0.0, 0.0, 0.25, 0.6, 0.85, 0.6][f]
    # the smoke, round the outside and drifting
    smoke = np.zeros(X.shape)
    if smoke_amt:
        for k in range(18):
            a = rng.uniform(0, 2 * math.pi)
            r = rng.uniform(0.35, 0.85) * R
            px, py = cx + math.cos(a) * r + 1.0, cy + math.sin(a) * r * 0.9 - 1.0
            smoke = np.maximum(smoke, fr.cov(sd_circle(X, Y, px, py, rng.uniform(2.5, 5.0) * (0.6 + 0.4 * R / 22)), 7.0))
        smoke *= smoke_amt * (0.7 + 0.3 * tex(fr, 0.9, 41 + f))
    scol = PAL['roof_slate'](0.18 + 0.45 * tex(fr, 1.2, 43 + f))
    # the fireball: white at the heart, through yellow and orange to red
    fire_r = R * (0.95 - 0.55 * (1 - heat))
    fb = np.clip(1 - d / (fire_r * (1 + 0.45 * lump)), 0, 1)
    fire_a = smoothstep(0.0, 0.25, fb) * (heat ** 0.5) * (1.0 if f < 4 else 0.8)
    fcol = PAL['fire'](np.clip(0.25 + fb * 0.85 * heat + 0.1 * lump, 0, 1))
    # tongues of flame flung out (frames 1-3), embers and sparks (later)
    rays = np.zeros(X.shape)
    if 1 <= f <= 3:
        for k in range(14 if f > 1 else 9):
            a = rng.uniform(0, 2 * math.pi)
            l0, l1 = R * 0.35, R * rng.uniform(0.85, 1.12)
            ex, ey = math.cos(a), math.sin(a)
            bend = rng.uniform(-0.25, 0.25)
            p0 = (cx + ex * l0, cy + ey * l0)
            p1 = (cx + (ex - ey * bend) * l1, cy + (ey + ex * bend) * l1)
            rays = np.maximum(rays, fr.cov(sd_taper(X, Y, p0[0], p0[1], p1[0], p1[1], 1.1, 0.25), 1.5))
    rcol = PAL['fire'](0.72 if f < 3 else 0.5)
    sparks = np.zeros(X.shape)
    if f >= 2:
        for k in range([0, 0, 18, 26, 30, 22][f]):
            a = rng.uniform(0, 2 * math.pi)
            r = rng.uniform(0.3, 1.05) * (R + 1)
            px, py = cx + math.cos(a) * r, cy + math.sin(a) * r
            sparks = np.maximum(sparks, fr.cov(sd_circle(X, Y, px, py, rng.uniform(0.35, 0.75)), 1.2))
    kcol = PAL['fire'](0.55 if f < 4 else 0.35)
    glow = np.exp(-(d / (R * 1.1)) ** 2) * 0.35 * heat
    fr.under.append((PAL['fire'](0.6), glow))
    fr.over.append((scol, smoke))
    fr.over.append((rcol, rays * (0.95 if f < 3 else 0.7)))
    fr.over.append((fcol, fire_a))
    fr.over.append((kcol, sparks))
    if f >= 3:                              # wreckage falling through it
        deb = (tex(fr, 0.32, 57 + f) > 0.86) & (d < R * 0.9)
        fr.over.append((PAL['steel'][0], deb * 0.8))
    return fr


# ---------------------------------------------------------------- the sheet
MAKERS = {1: train, 2: helicopter, 3: airplane, 4: ship, 5: monster, 6: tornado, 7: explosion, 8: bus_frame}


def render(t, f):
    """a frame as a premultiplied RGBA cell, CELL x CELL, uint8"""
    fr = MAKERS[t](f)
    if t in (6, 7):
        col, a = fr.compose(rim=False)
    elif t == 1 and f == 4:
        col, a = np.zeros((fr.W, fr.W, 3)), np.zeros((fr.W, fr.W))
    else:
        col, a = fr.compose()
    col, a = downsample(col, a)
    w = col.shape[0]
    # whatever is faint at the edge of the drawing fades out before it (the
    # wake, smoke), and the faintest fringe goes, so that each frame is cut
    # to what can be seen
    e = np.minimum(np.arange(w), np.arange(w)[::-1])
    win = smoothstep(0, 12, e)
    win = win[:, None] * win[None, :]
    col, a = col * win[..., None], a * win
    gone = a < 4 / 255
    col[gone], a[gone] = 0, 0
    out = np.zeros((CELL, CELL, 4), np.uint8)
    out[:w, :w, :3] = np.clip(col * 255 + 0.5, 0, 255)
    out[:w, :w, 3] = np.clip(a * 255 + 0.5, 0, 255)
    return out


def unpremultiply(cell):
    c = cell.astype(float)
    a = c[..., 3:4] / 255.0
    rgb_ = np.where(a > 0, c[..., :3] / np.maximum(a, 1e-6), 0)
    return np.concatenate([np.clip(rgb_ + 0.5, 0, 255), c[..., 3:4]], axis=2).astype(np.uint8)


def maxrects(sizes, W, H):
    """places for (w, h) rectangles in W x H (best short side fit), or None"""
    free = [(0, 0, W, H)]
    out = [None] * len(sizes)
    for i in sorted(range(len(sizes)), key=lambda i: (-max(sizes[i]), -min(sizes[i]))):
        w, h = sizes[i]
        best = None
        for fx, fy, fw, fh in free:
            if w <= fw and h <= fh:
                key = (min(fw - w, fh - h), max(fw - w, fh - h), fy, fx)
                if best is None or key < best[0]:
                    best = (key, fx, fy)
        if best is None:
            return None
        _, x, y = best
        out[i] = (x, y)
        nf = []
        for r in free:
            fx, fy, fw, fh = r
            if x >= fx + fw or x + w <= fx or y >= fy + fh or y + h <= fy:
                nf.append(r)
                continue
            if x > fx:
                nf.append((fx, fy, x - fx, fh))
            if x + w < fx + fw:
                nf.append((x + w, fy, fx + fw - x - w, fh))
            if y > fy:
                nf.append((fx, fy, fw, y - fy))
            if y + h < fy + fh:
                nf.append((fx, y + h, fw, fy + fh - y - h))
        nf = list(dict.fromkeys(nf))
        free = [r for r in nf if not any(r != o and o[0] <= r[0] and o[1] <= r[1] and r[0] + r[2] <= o[0] + o[2]
                                         and r[1] + r[3] <= o[1] + o[3] for o in nf)]
    return out


def build():
    """every frame drawn, then cut to what it covers and packed into the
    engine's sprite picture (ATLAS_W x ATLAS_H); the table of where each
    frame is goes in the PNG as text"""
    cols = max(n for _, n in TYPES.values())
    sheet = np.zeros((8 * CELL, cols * CELL, 4), np.uint8)
    pieces = []
    for t, (_, n) in TYPES.items():
        for f in range(n):
            cell = render(t, f)
            sheet[(t - 1) * CELL:t * CELL, f * CELL:(f + 1) * CELL] = unpremultiply(cell)
            ys, xs = np.nonzero(cell[..., 3])
            if len(xs):
                x0, y0, x1, y1 = xs.min(), ys.min(), xs.max() + 1, ys.max() + 1
                pieces.append((t, f, x0, y0, cell[y0:y1, x0:x1]))
        print('sprites: type', t, n, 'frames', flush=True)
    places = maxrects([(p[4].shape[1], p[4].shape[0]) for p in pieces], ATLAS_W, ATLAS_H)
    assert places, 'the frames do not fit the sprite picture'
    atlas = np.zeros((ATLAS_H, ATLAS_W, 4), np.uint8)
    table = []
    for (t, f, x0, y0, px), (ax, ay) in zip(pieces, places):
        h, w = px.shape[:2]
        atlas[ay:ay + h, ax:ax + w] = unpremultiply(px)
        table.append('%d %d %d %d %d %d %d %d' % (t, f, ax, ay, w, h, x0 - MARGIN * K, y0 - MARGIN * K))
    info = PngInfo()
    info.add_text(TABLE_KEY, '\n'.join(table))
    Image.fromarray(atlas, 'RGBA').save(OUT, optimize=True, pnginfo=info)
    print(OUT, os.path.getsize(OUT), 'bytes,', len(table), 'frames')
    return Image.fromarray(sheet, 'RGBA')


def preview(sheet, path):
    """every frame over fine tiles (water for the ship, dirt for the rest),
    beside the classic frame at the same scale"""
    tiles = Image.open(os.path.join(HERE, '..', 'content', 'images', 'tiles_hd64.png')).convert('RGBA')

    def tile(n):
        return tiles.crop(((n % 16) * 64, (n // 16) * 64, (n % 16) * 64 + 64, (n // 16) * 64 + 64))

    ground = {1: 0, 2: 0, 3: 0, 4: 2, 5: 0, 6: 0, 7: 0, 8: 0}
    cols = max(n for _, n in TYPES.values())
    P = CELL
    out = Image.new('RGBA', (cols * P, 16 * P), (0, 0, 0, 255))
    for t, (size, n) in TYPES.items():
        for f in range(n):
            for k in range(2):
                x0, y0 = f * P, ((t - 1) * 2 + k) * P
                for j in range(5):
                    for i in range(5):
                        out.paste(tile(ground[t]), (x0 + i * 64, y0 + j * 64))
                if k == 0:
                    cell = sheet.crop((f * P, (t - 1) * P, f * P + P, t * P))
                    out.alpha_composite(cell, (x0, y0))
                else:
                    c = Image.open(os.path.join(HERE, '..', 'content', 'images', f'sprite_{t}_{f}.png')).convert('RGBA')
                    c = c.resize((c.size[0] * K, c.size[1] * K), Image.NEAREST)
                    out.alpha_composite(c, (x0 + MARGIN * K, y0 + MARGIN * K))
    out.convert('RGB').save(path)
    print(path)


if __name__ == '__main__':
    if len(sys.argv) >= 3 and sys.argv[1] == '--only':
        t, f = int(sys.argv[2]), int(sys.argv[3])
        Image.fromarray(unpremultiply(render(t, f)), 'RGBA').save(sys.argv[4])
        sys.exit(0)
    img = build()
    if len(sys.argv) >= 3 and sys.argv[1] == '--preview':
        preview(img, sys.argv[2])
