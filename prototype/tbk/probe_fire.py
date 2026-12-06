"""Find the job header that makes THIS machine's fiber source emit.

Each variant fires one small hatched square; the squares sit in a row, 4 mm
apart, left to right = variant 1, 2, 3 ... After the run, the squares that
burned tell us which header works.

    python probe_fire.py --show     # red pointer traces the slots (no laser), mark them with a pen
    python probe_fire.py            # fire every variant (asks for FIRE)
    python probe_fire.py 2 5        # fire only these
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk                                        # paths, backend, red_light, config
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import artwork as A
import numpy as np

POWER_BYTE = 0xCC          # 80 %
FREQ = 30                  # kHz
MM_S = 200
SIZE, PITCH, STEP = 2.0, 0.1, 4.0

EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)

#   label, 0x0211 P0, P1, P2, extra cmds, OUT1 high, 0x0208 P1 (laser-on TC)
VARIANTS = [
    ("current: type 0x11, MO 0x0100",                     0x1100, 0x0100, 0,    b"",     False, 0),
    ("LightBurn-like: 0x11, 0x0900, P2 8000",             0x1100, 0x0900, 8000, b"",     False, 0),
    ("BslApp-like: type 0, 0x4100, P2 8000",              0x0000, 0x4100, 8000, b"",     False, 0),
    ("LightBurn-like + 0212/0213",                        0x1100, 0x0900, 8000, EXTRAS,  False, 0),
    ("BslApp-like + 0212/0213",                           0x0000, 0x4100, 8000, EXTRAS,  False, 0),
    ("current + OUT1 high",                               0x1100, 0x0100, 0,    b"",     True,  0),
    ("BslApp-like + 0212/0213 + OUT1 high",               0x0000, 0x4100, 8000, EXTRAS,  True,  0),
    ("CO2 type code 0x22, MO 0x0100",                     0x2200, 0x0100, 8000, EXTRAS,  False, 0),
    ("0x11, all high bits 0xFF00, + 0212/0213",           0x1100, 0xFF00, 8000, EXTRAS,  False, 0),
    ("current + laser-on TC 200",                         0x1100, 0x0900, 8000, EXTRAS,  False, 200),
]


# Round 2: slot 8 (CO2 type code) burned. Confirm it, find what it needs, and
# check that PWM duty is the power control.  Fired 4 mm BELOW round 1's row.
VARIANTS2 = [
    ("CO2 code, full header, 50 % duty (repeat of slot 8)", 0x2200, 0x0100, 8000, EXTRAS, False, 0, 50),
    ("CO2 code, no 0212/0213, P2 0, 50 %",                 0x2200, 0x0100, 0,    b"",     False, 0, 50),
    ("CO2 code, no 0212/0213, P2 0, MO off, 50 %",         0x2200, 0x0000, 0,    b"",     False, 0, 50),
    ("CO2 code, full header, 15 % duty",                   0x2200, 0x0100, 8000, EXTRAS, False, 0, 15),
    ("CO2 code, full header, 30 % duty",                   0x2200, 0x0100, 8000, EXTRAS, False, 0, 30),
    ("CO2 code, full header, 70 % duty",                   0x2200, 0x0100, 8000, EXTRAS, False, 0, 70),
    ("CO2 code, full header, 95 % duty",                   0x2200, 0x0100, 8000, EXTRAS, False, 0, 95),
]
ROW_Y = 0.0


def slot_xy(i, n):
    return (-(n - 1) / 2 * STEP + i * STEP, ROW_Y)


def square(i, n):
    x, y = slot_xy(i, n)
    h = SIZE / 2
    return np.array([(x - h, y - h), (x + h, y - h), (x + h, y + h), (x - h, y + h), (x - h, y - h)])


def fire_variant(j, v, sq):
    label, p0, p1, p2, extra, out1, ltc = v[:7]
    duty = v[7] if len(v) > 7 else None
    segs = A.hatch([sq], pitch_mm=PITCH)
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    if out1:
        j.out(1, 1)
    sx, sy = j.mm(*segs[0][0])
    blob = S.cmd(0x0211, p0, p1, p2, 0, 0)
    if duty is None:
        blob += S.set_power_raw(FREQ, POWER_BYTE, duty_pct=50)
    else:                                         # PWM-modulated: duty is the power
        blob += S.set_power_0210(FREQ, duty)[0]
    blob += extra
    blob += S.cmd(0x0217, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0208, 0, ltc, 0, 0, 0)
    blob += S.cmd(0x0241, 500, sx, sy, 0, 500)
    j._live = True
    j.b.write_data(blob)
    r = j.segments_mm(segs, mm_s=MM_S, delay=100, jump_speed=600, jump_delay=300)
    time.sleep(r["us"] * 1e-6 * 0.2 + 0.5)
    j.laser_off()
    if out1:
        j.out(1, 0)
    time.sleep(0.3)


def main():
    global VARIANTS, ROW_Y
    if "--round2" in sys.argv:
        VARIANTS, ROW_Y = VARIANTS2, -STEP
    show = "--show" in sys.argv
    idx = [int(a) - 1 for a in sys.argv[1:] if a.isdigit()] or list(range(len(VARIANTS)))
    n = len(VARIANTS)
    cfg = tbk.load_cfg()
    for i in idx:
        print(f"  slot {i + 1:2d} at x = {slot_xy(i, n)[0]:+5.1f} mm : {VARIANTS[i][0]}")
    j = Job(FIBER, field=tbk.field_from(cfg))
    try:
        if show:
            print("Red pointer tracing the slots for 30 s (laser off). Number them with a pen, 1 = leftmost.")
            tbk.trace_red(j, [square(i, n).tolist() for i in idx], 30, speed_mm_s=400)
            return
        print("\nGoggles on, enclosure closed.")
        if input("Type FIRE to continue: ").strip() != "FIRE":
            raise SystemExit("cancelled")
        for i in idx:
            print(f"  firing slot {i + 1}: {VARIANTS[i][0]}", flush=True)
            fire_variant(j, VARIANTS[i], square(i, n))
        print("done. Which slots burned?")
    finally:
        j.close()


if __name__ == "__main__":
    main()
