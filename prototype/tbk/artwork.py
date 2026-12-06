"""Raster logo -> laser paths in millimetres.

The logo is traced with sub-pixel contours (marching squares on a smoothed,
upsampled luminance image), then filled with even-odd scanline hatching.
Everything comes back centred on (0, 0) in mm, +Y up.
"""
import numpy as np
from PIL import Image, ImageFilter
from skimage import measure


def load_mask_field(path, upscale=8, blur=0.6):
    """-> 2-D float array, 1.0 where the artwork is, 0.0 for background.

    Background is taken as the corner colour; 'ink' is anything that differs
    from it, so a light logo on a dark plate and a dark logo on white both work.
    """
    im = Image.open(path).convert("RGB")
    a = np.asarray(im).astype(float)
    bg = np.median(np.concatenate([a[:3, :3], a[:3, -3:], a[-3:, :3], a[-3:, -3:]]).reshape(-1, 3), axis=0)
    diff = np.abs(a - bg).max(axis=2)            # distance from background colour
    diff = diff / max(diff.max(), 1)
    big = Image.fromarray((diff * 255).astype(np.uint8)).resize(
        (im.width * upscale, im.height * upscale), Image.BICUBIC)
    if blur:
        big = big.filter(ImageFilter.GaussianBlur(blur * upscale / 2))
    return np.asarray(big).astype(float) / 255.0, upscale


def trace(path, width_mm, level=0.22, upscale=8, min_area_px=4):
    """-> list of closed polygons (N x 2 arrays, mm, centred, +Y up)."""
    f, up = load_mask_field(path, upscale)
    ink = f > level
    ys, xs = np.nonzero(ink)
    x0, x1, y0, y1 = xs.min(), xs.max(), ys.min(), ys.max()
    pad = 2
    f = np.pad(f, pad)                           # close contours at the border
    contours = measure.find_contours(f, level)
    scale = width_mm / (x1 - x0)
    cx, cy = (x0 + x1) / 2 + pad, (y0 + y1) / 2 + pad
    polys = []
    for c in contours:
        if len(c) < 4:
            continue
        area = 0.5 * abs(np.dot(c[:, 0], np.roll(c[:, 1], 1)) - np.dot(c[:, 1], np.roll(c[:, 0], 1)))
        if area < min_area_px * up * up:
            continue
        xy = np.column_stack([(c[:, 1] - cx) * scale, -(c[:, 0] - cy) * scale])
        polys.append(simplify(xy, tol=0.005))
    return polys


def simplify(pts, tol):
    """Ramer-Douglas-Peucker on a closed ring; keeps the ring closed."""
    def rdp(p):
        if len(p) < 3:
            return p
        a, b = p[0], p[-1]
        ab = b - a
        n = np.hypot(*ab)
        if n == 0:
            d = np.hypot(*(p - a).T)
        else:
            d = np.abs(ab[0] * (p[:, 1] - a[1]) - ab[1] * (p[:, 0] - a[0])) / n
        i = int(np.argmax(d))
        if d[i] > tol:
            return np.vstack([rdp(p[: i + 1])[:-1], rdp(p[i:])])
        return np.vstack([a, b])
    out = rdp(pts)
    if not np.allclose(out[0], out[-1]):
        out = np.vstack([out, out[:1]])
    return out


def hatch(polys, pitch_mm=0.05, angle_deg=0.0, serpentine=True):
    """Even-odd scanline fill. -> list of ((x0, y0), (x1, y1)) segments in mm."""
    th = np.radians(angle_deg)
    rot = np.array([[np.cos(th), -np.sin(th)], [np.sin(th), np.cos(th)]])
    rp = [p @ rot for p in polys]                # rotate so hatch lines are horizontal
    edges = np.vstack([np.hstack([p[:-1], p[1:]]) for p in rp])
    ymin, ymax = edges[:, [1, 3]].min(), edges[:, [1, 3]].max()
    segs = []
    flip = False
    for y in np.arange(ymin + pitch_mm / 2, ymax, pitch_mm):
        e = edges[(np.minimum(edges[:, 1], edges[:, 3]) <= y) & (np.maximum(edges[:, 1], edges[:, 3]) > y)]
        if not len(e):
            continue
        t = (y - e[:, 1]) / (e[:, 3] - e[:, 1])
        xs = np.sort(e[:, 0] + t * (e[:, 2] - e[:, 0]))
        row = [((xs[i], y), (xs[i + 1], y)) for i in range(0, len(xs) - 1, 2) if xs[i + 1] - xs[i] > 1e-4]
        if serpentine and flip:
            row = [(b, a) for a, b in reversed(row)]
        flip = not flip
        segs.extend(row)
    inv = rot.T
    return [(tuple(np.array(a) @ inv), tuple(np.array(b) @ inv)) for a, b in segs]


def bbox(polys):
    allp = np.vstack(polys)
    return allp[:, 0].min(), allp[:, 1].min(), allp[:, 0].max(), allp[:, 1].max()


def preview(polys, segs, out_png, title="", tag_diameter_mm=None, px_per_mm=40):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    x0, y0, x1, y1 = bbox(polys)
    r = tag_diameter_mm / 2 if tag_diameter_mm else None
    lim = max(abs(x0), abs(x1), abs(y0), abs(y1), r or 0) + 1
    fig, ax = plt.subplots(figsize=(2 * lim * px_per_mm / 100, 2 * lim * px_per_mm / 100 * 0.6 + 0.5), dpi=100)
    ax.set_facecolor("white")
    if r:
        ax.add_patch(plt.Circle((0, 0), r, fill=False, ec="#999", lw=1, ls="--"))
    for a, b in segs:
        ax.plot([a[0], b[0]], [a[1], b[1]], color="#5a3b1c", lw=0.6)
    for p in polys:
        ax.plot(p[:, 0], p[:, 1], color="#2b1a08", lw=0.5)
    ax.set_aspect("equal")
    ax.set_xlim(-lim, lim)
    ax.set_ylim(-lim * 0.6, lim * 0.6)
    ax.set_title(title, fontsize=9)
    ax.grid(True, lw=0.2)
    fig.tight_layout()
    fig.savefig(out_png)
    plt.close(fig)
