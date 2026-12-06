"""tbk -- drive the TBK 958M (BSL board, 5 W end-pumped DPSS source) with no vendor software.

    python tbk.py status
    python tbk.py orient   [--secs 20]                 red pointer: square + arrows, for calibration
    python tbk.py calibrate --measured 27.5            set field size from the measured square side
    python tbk.py frame    ART [--width 20] [--secs 30]   red pointer: trace the artwork's outline
    python tbk.py grid     [--powers ..] [--speeds ..] fire: power x speed test grid
    python tbk.py engrave  ART [--width 20] [--power 40] [--speed 800] ...   fire: engrave artwork

Anything that fires the laser asks for confirmation first (skip with --yes).
Ctrl-C at any time stops and silences the laser.
"""
import argparse
import json
import math
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "vendor", "CtrlBSL-py"))
os.environ.setdefault("DBK2JP_BACKEND", "libusb")

from dbk2jp import Job, FIBER, Board            # noqa: E402
from dbk2jp.field import Field                   # noqa: E402

CFG = os.path.join(HERE, "machine.json")
DEFAULTS = {
    "field_mm": 110.0,          # placeholder until `calibrate` is run
    "calibrated": False,
    "negate_x": False, "negate_y": False, "swap_xy": False,
    "offset_mm": [0.0, 0.0],
    "freq_khz": 30,
    "jump_speed_mm_s": 3000,
}
ORIENT_HALF = 0x2000            # orient square = centre +/- this many counts


# --------------------------------------------------------------------------- config
def load_cfg():
    cfg = dict(DEFAULTS)
    if os.path.exists(CFG):
        cfg.update(json.load(open(CFG)))
    return cfg


def save_cfg(cfg):
    json.dump(cfg, open(CFG, "w"), indent=2)


def field_from(cfg):
    return Field(size_mm=cfg["field_mm"], offset_mm=tuple(cfg["offset_mm"]),
                 negate=(cfg["negate_x"], cfg["negate_y"]), swap_xy=cfg["swap_xy"])


def open_job(cfg):
    j = Job(FIBER, field=field_from(cfg))
    if not j.unlocked():
        raise SystemExit("board did not unlock -- power-cycle the laser and retry")
    return j


def confirm(msg, args):
    if getattr(args, "dry", False):
        print("DRY RUN (red pointer only, laser cannot fire): " + msg)
        return
    if args.yes:
        return
    print(msg)
    if input("Type FIRE to continue: ").strip() != "FIRE":
        raise SystemExit("cancelled")


def power_byte(pct):
    return max(0, min(255, int(round(pct * 255 / 100))))


# --------------------------------------------------------------------------- red pointer
RED_PORT = 0        # this machine's guide beam hangs off output port OUT0
                    # (CtrlBSL's 0x0211 red-light flag does nothing here; found with probe_red.py)


def red_light(j, on):
    """Guide beam on/off via OUT0, plus a zero-power header (MO/PA off) so the
    engine is armed for the unlit jumps that move the dot."""
    from dbk2jp import protocol as S
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    j.out(RED_PORT, 1 if on else 0)
    blob = S.cmd(0x0211, j.laser_type << 8, 0, 0, 0, 0)
    blob += S.set_power_raw(30, 0)
    blob += S.cmd(0x0217, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0208, 0, 0, 0, 0, 0)
    j.b.write_data(blob)
    j._live = True                               # close() will run laser_off()


def trace_red(j, loops_pts_mm, secs, speed_mm_s=1500):
    """Repeatedly trace polylines (mm) with only the red pointer on."""
    red_light(j, True)
    # free_cache() is stuck at 189 on this firmware, so it cannot pace us.
    # Pace on the moves' own durations instead (what Job._emit does): one
    # loop per write, then sleep for ~90 % of the time that loop takes.
    from dbk2jp import protocol as S
    pts = []
    for loop in loops_pts_mm:
        pts.extend(j.mm(x, y, clamp=True) for x, y in loop)
    blob, loop_us, prev = b"", 0, pts[-1]
    for p in pts:
        d_mm = math.hypot(p[0] - prev[0], p[1] - prev[1]) * j.field.mm_per_count
        us = max(200, int(d_mm / speed_mm_s * 1e6))
        blob += S.cmd(0x0241, us, p[0], p[1], 0, 0)
        loop_us += us
        prev = p
    t0 = time.time()
    try:
        while time.time() - t0 < secs:
            j.b.write_data(blob)
            time.sleep(loop_us * 1e-6 * 0.9)
    finally:
        time.sleep(0.3)
        red_light(j, False)


def cmd_status(args, cfg):
    j = Job(FIBER, unlock_now=True)
    try:
        print("unlocked   ", j.unlocked())
        print("armed      ", j.armed())
        print("free cache ", j.free_cache())
        try:
            print("laser ok (SGIN)", j.sgin())
        except Exception as e:
            print("sgin       ", e)
        print("field      ", f"{cfg['field_mm']} mm", "(calibrated)" if cfg["calibrated"] else "(NOT calibrated)")
    finally:
        j.close()


def cmd_orient(args, cfg):
    """Square of +/-ORIENT_HALF counts, plus a long arm to +X and a short arm to +Y."""
    f = Field(size_mm=100.0)                     # raw counts -> nominal mm, no flips
    h = ORIENT_HALF * f.mm_per_count
    sq = [(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)]
    arms = [(0, 0), (h * 0.8, 0), (0, 0), (0, h * 0.4), (0, 0)]
    j = Job(FIBER, field=f)
    try:
        print(f"Tracing for {args.secs:.0f} s. Measure one side of the square (mm).")
        print("Long arm = board's +X, short arm = board's +Y. Note which way each points.")
        trace_red(j, [sq, arms], args.secs)
    finally:
        j.close()


def cmd_calibrate(args, cfg):
    counts = 2 * ORIENT_HALF
    cfg["field_mm"] = round(args.measured * 65536 / counts, 3)
    cfg["calibrated"] = True
    # Orientation, as seen standing at the front of the machine. We want our
    # +X = right and +Y = back (away from you), like a drawing on the bed.
    if args.x_arm and args.y_arm:
        if args.x_arm in ("right", "left"):          # board X is left/right
            cfg["swap_xy"] = False
            cfg["negate_x"] = args.x_arm == "left"
            cfg["negate_y"] = args.y_arm == "front"
        else:                                        # board X is front/back: swap
            cfg["swap_xy"] = True
            cfg["negate_x"] = args.y_arm == "left"   # our X drives board Y
            cfg["negate_y"] = args.x_arm == "front"  # our Y drives board X
    save_cfg(cfg)
    print(json.dumps(cfg, indent=2))


# --------------------------------------------------------------------------- artwork
def load_art(args):
    import artwork as A
    polys = A.trace(args.art, width_mm=args.width, level=args.level)
    polys = [p + [args.dx, args.dy] for p in polys]
    segs = A.hatch(polys, pitch_mm=args.pitch, angle_deg=args.angle)
    return A, polys, segs


def cmd_frame(args, cfg):
    A, polys, _ = load_art(args)
    x0, y0, x1, y1 = A.bbox(polys)
    box = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
    loops = [box] if not args.outline else [box] + [p.tolist() for p in polys]
    if args.card:
        cw, ch = (float(v) for v in args.card.lower().split("x"))
        loops.insert(0, [(-cw / 2, -ch / 2), (cw / 2, -ch / 2), (cw / 2, ch / 2),
                         (-cw / 2, ch / 2), (-cw / 2, -ch / 2)])
        print(f"Card outline {cw} x {ch} mm, centred on the field (long side left-right)")
    j = open_job(cfg)
    try:
        print(f"Framing {x1 - x0:.1f} x {y1 - y0:.1f} mm for {args.secs:.0f} s (Ctrl-C to stop)")
        trace_red(j, loops, args.secs)
    finally:
        j.close()


# --------------------------------------------------------------------------- laser drive
# The source is a 5 W end-pumped DPSS (GYEP-1064-005-M) on TBK's GY-016-A1
# carrier, NOT a fiber laser. Found with probe_dac / probe_power / probe_arm:
#
#   ARM   a short job under a NON-PWM laser type (fiber 0x11 or 0x00), MO on,
#         that actually runs vectors: the carrier latches the P0..P7 power byte
#         as the pump-current setpoint (0x00 = off, 0xCC = 5.6 A supply,
#         0xFF = 6.6 A; idle is ~2.6 A). A header without vectors does not latch.
#   MARK  the job itself under the UV type code 0x33 (+MO, P2 8000, 0212/0213):
#         the marking PWM is the pump-driver enable (carrier LED "LY") and the
#         pump runs at the armed setpoint, including through jumps.
#   One arm per mark job: a second PWM-type job in a row does not fire.
#   DISARM re-arm with byte 0 afterwards so the latched setpoint is zero.
PUMP_ON_CODE = 0x3300
ARM_CODE = 0x1100


def _reset(j):
    from dbk2jp import protocol as S
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))


def arm_pump(j, pbyte, park_mm):
    """Latch `pbyte` as the pump-current setpoint. Pump stays OFF during this
    (non-PWM type = no enable). Runs byte 0 first so the latch always sees a change."""
    from dbk2jp import protocol as S
    p = j.mm(*park_mm, clamp=True)
    for b in ((0x00, pbyte) if pbyte else (0x00,)):
        _reset(j)
        blob = S.cmd(0x0211, ARM_CODE, 0x0100, 0, 0, 0) + S.set_power_raw(30, b, duty_pct=50)
        blob += S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
        blob += S.cmd(0x0241, 500, p[0], p[1], 0, 500)
        blob += b"".join(S.cmd(0x0243, 20_000, p[0], p[1], 0, 0) for _ in range(10))  # 0.2 s parked
        j._live = True
        j.b.write_data(blob)
        time.sleep(0.5)
        j.laser_off()
        time.sleep(0.3)


def pump_header(j, freq, start_mm):
    """Header for the marking job: UV type code -> PWM = pump enable."""
    from dbk2jp import protocol as S
    _reset(j)
    s = j.mm(*start_mm)
    blob = S.cmd(0x0211, PUMP_ON_CODE, 0x0100, 8000, 0, 0) + S.set_power_raw(freq, 0xCC, duty_pct=50)
    blob += S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)
    blob += S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, s[0], s[1], 0, 500)
    j._live = True
    j.b.write_data(blob)


def mark(j, cfg, segs, polys, power, speed, freq, passes, dry=False):
    """Fire: hatch segments then outlines, `passes` times. Returns seconds spent.

    Real run: arm the pump at `power` %, run the job under the pump-enable code,
    then disarm (setpoint 0).
    dry=True runs the identical path with no arm, MO off and the red guide beam
    on, so you watch the path instead."""
    start = segs[0][0] if segs else tuple(polys[0][0])
    if dry:
        j.configure(freq_khz=freq, power_byte=0, mo=False)
        j.begin_mm(start, speed=500)
        j.out(RED_PORT, 1)
    else:
        arm_pump(j, power_byte(power), start)
        pump_header(j, freq, start)
    jump = int(cfg["jump_speed_mm_s"])
    total_us = 0
    t0 = time.time()
    for _ in range(passes):
        if segs:
            r = j.segments_mm(segs, mm_s=speed, delay=100,
                              jump_speed=600, jump_delay=300)
            total_us += r["us"]
        for p in polys:
            r = j.path_mm([tuple(q) for q in p], mm_s=speed, delay=100,
                          jump_speed=600, jump_delay=300)
            total_us += r["us"]
    # _emit paces at ~92 % of the job's own duration; let the queue drain.
    remaining = total_us * 1e-6 - (time.time() - t0)
    time.sleep(max(0.3, remaining + 0.3))
    if dry:
        j.out(RED_PORT, 0)
    else:
        j.laser_off()
        arm_pump(j, 0, start)                     # leave the pump setpoint at zero
    return time.time() - t0


def cmd_engrave(args, cfg):
    if not cfg["calibrated"]:
        raise SystemExit("field not calibrated yet -- run `orient` then `calibrate` first")
    A, polys, segs = load_art(args)
    if args.no_fill:
        segs = []
    if not args.outline_pass:
        polys_out = []
    else:
        polys_out = polys
    x0, y0, x1, y1 = A.bbox(polys)
    hatch_mm = sum(math.dist(a, b) for a, b in segs)
    est = (hatch_mm + sum(sum(math.dist(p[i], p[i + 1]) for i in range(len(p) - 1)) for p in polys_out)) / args.speed
    confirm(f"Engrave {os.path.basename(args.art)}: {x1 - x0:.1f} x {y1 - y0:.1f} mm at ({args.dx},{args.dy}), "
            f"power {args.power}% @ {args.freq} kHz, {args.speed} mm/s, hatch {args.pitch} mm, "
            f"{args.passes} pass(es), ~{est * args.passes:.0f} s of marking.", args)
    j = open_job(cfg)
    try:
        t = mark(j, cfg, segs, polys_out, args.power, args.speed, args.freq, args.passes, args.dry)
        print(f"done in {t:.1f} s")
    finally:
        j.close()


def cmd_grid(args, cfg):
    """Filled squares: rows = power, columns = speed. Row 0 is at the top (+Y)."""
    if not cfg["calibrated"]:
        raise SystemExit("field not calibrated yet -- run `orient` then `calibrate` first")
    import numpy as np
    import artwork as A
    powers = [float(v) for v in args.powers.split(",")]
    speeds = [float(v) for v in args.speeds.split(",")]
    c, gap = args.cell, args.cell * 0.5
    W = len(speeds) * c + (len(speeds) - 1) * gap
    H = len(powers) * c + (len(powers) - 1) * gap
    print("grid layout (top-left = first power, first speed):")
    print("          " + "".join(f"{s:>8.0f}" for s in speeds) + "  mm/s")
    for p in powers:
        print(f"  {p:5.0f} %  " + "".join(f"{'#':>8}" for _ in speeds))
    print(f"Orientation mark: a line under the bottom-left cell. Size {W:.1f} x {H:.1f} mm.")
    confirm(f"Fire {len(powers) * len(speeds)} test squares at {args.freq} kHz.", args)
    j = open_job(cfg)
    try:
        for ri, p in enumerate(powers):
            for ci, s in enumerate(speeds):
                x = -W / 2 + ci * (c + gap) + args.dx
                y = H / 2 - ri * (c + gap) - c + args.dy
                sq = np.array([(x, y), (x + c, y), (x + c, y + c), (x, y + c), (x, y)])
                segs = A.hatch([sq], pitch_mm=args.pitch)
                print(f"  power {p:3.0f} %  speed {s:5.0f} mm/s", flush=True)
                mark(j, cfg, segs, [], p, s, args.freq, 1, args.dry)
        # orientation mark
        y = -H / 2 - gap * 0.6 + args.dy
        mark(j, cfg, [((-W / 2 + args.dx, y), (-W / 2 + c + args.dx, y))], [],
             max(powers), min(speeds), args.freq, 1, args.dry)
    finally:
        j.close()


# --------------------------------------------------------------------------- cli
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)

    sub.add_parser("status")
    p = sub.add_parser("orient"); p.add_argument("--secs", type=float, default=20)
    p = sub.add_parser("calibrate")
    p.add_argument("--measured", type=float, required=True, help="side of the orient square, mm")
    p.add_argument("--x-arm", choices=["right", "left", "back", "front"], help="where the LONG arm pointed")
    p.add_argument("--y-arm", choices=["right", "left", "back", "front"], help="where the SHORT arm pointed")

    def art_args(p):
        p.add_argument("art")
        p.add_argument("--width", type=float, default=20, help="artwork width, mm")
        p.add_argument("--dx", type=float, default=0.0, help="shift right, mm")
        p.add_argument("--dy", type=float, default=0.0, help="shift back, mm")
        p.add_argument("--level", type=float, default=0.1, help="trace threshold 0..1")
        p.add_argument("--pitch", type=float, default=0.05, help="hatch line spacing, mm")
        p.add_argument("--angle", type=float, default=0.0, help="hatch angle, degrees")

    p = sub.add_parser("frame"); art_args(p)
    p.add_argument("--secs", type=float, default=30)
    p.add_argument("--outline", action="store_true", help="trace the artwork outline too, not just its box")
    p.add_argument("--card", help="also trace a card outline, e.g. 85.5x53.5")

    def fire_args(p):
        p.add_argument("--freq", type=float, default=30, help="pulse frequency, kHz")
        p.add_argument("--yes", action="store_true", help="skip the FIRE confirmation")
        p.add_argument("--dry", action="store_true", help="run the job with the red pointer only, no laser")

    p = sub.add_parser("engrave"); art_args(p); fire_args(p)
    p.add_argument("--power", type=float, default=40, help="percent")
    p.add_argument("--speed", type=float, default=800, help="mm/s")
    p.add_argument("--passes", type=int, default=1)
    p.add_argument("--no-fill", action="store_true")
    p.add_argument("--outline-pass", action="store_true", help="also trace the contours for crisp edges")

    p = sub.add_parser("grid"); fire_args(p)
    p.add_argument("--powers", default="20,40,60,80")
    p.add_argument("--speeds", default="300,600,1000,2000")
    p.add_argument("--cell", type=float, default=3.0, help="square size, mm")
    p.add_argument("--pitch", type=float, default=0.05)
    p.add_argument("--dx", type=float, default=0.0)
    p.add_argument("--dy", type=float, default=0.0)

    args = ap.parse_args()
    cfg = load_cfg()
    {"status": cmd_status, "orient": cmd_orient, "calibrate": cmd_calibrate, "frame": cmd_frame,
     "engrave": cmd_engrave, "grid": cmd_grid}[args.cmd](args, cfg)


if __name__ == "__main__":
    main()
