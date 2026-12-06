"""Focus ramp test: is the beam simply out of focus?

Fires three parallel lines, 60 mm long, left to right, 4 mm apart (front to back):
    line 1 (front)  fiber header, as CtrlBSL verified it (0x11 + MO, power byte)
    line 2 (middle) fiber, LightBurn-like header (0x0900, P2 8000, 0212/0213)
    line 3 (back)   CO2 type code (round 1 slot 8)

Set the cardboard on a slope: left end flat on the bed, right end propped up
about 30 mm. Somewhere along the slope the card passes through focus, so a
line that marks anywhere tells us the source fires and where focus is.

    python probe_ramp.py --show     # red pointer traces the three lines (no laser)
    python probe_ramp.py            # fire (asks for FIRE)
    python probe_ramp.py 1          # fire only line 1
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S

LENGTH, STEP = 60.0, 4.0
MM_S, PASSES, FREQ = 100, 4, 30
EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)

#  label, 0x0211 P0, P1, P2, extras, use PWM duty (CO2-style) instead of power byte
LINES = [
    ("fiber 0x11 + MO, power byte 0xFF",            0x1100, 0x0100, 0,    b"",     False),
    ("fiber LightBurn-like + 0212/0213, 0xFF",      0x1100, 0x0900, 8000, EXTRAS,  False),
    ("CO2 code 0x22, 95 % duty",                    0x2200, 0x0100, 8000, EXTRAS,  True),
]


def line_pts(i):
    y = -STEP + i * STEP                     # line 1 front, line 3 back
    return [(-LENGTH / 2, y), (LENGTH / 2, y)]


def fire(j, v, pts):
    label, p0, p1, p2, extra, pwm = v
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    sx, sy = j.mm(*pts[0])
    blob = S.cmd(0x0211, p0, p1, p2, 0, 0)
    blob += S.set_power_0210(FREQ, 95)[0] if pwm else S.set_power_raw(FREQ, 0xFF, duty_pct=50)
    blob += extra + S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, sx, sy, 0, 500)
    j._live = True
    j.b.write_data(blob)
    segs = []
    for k in range(PASSES):                   # serpentine back and forth
        a, b = (pts[0], pts[1]) if k % 2 == 0 else (pts[1], pts[0])
        segs.append((a, b))
    r = j.segments_mm(segs, mm_s=MM_S, delay=100, jump_speed=600, jump_delay=300)
    time.sleep(r["us"] * 1e-6 + 0.5)
    j.laser_off()
    time.sleep(0.3)


def main():
    idx = [int(a) - 1 for a in sys.argv[1:] if a.isdigit()] or list(range(len(LINES)))
    for i in idx:
        print(f"  line {i + 1} ({['front', 'middle', 'back'][i]}): {LINES[i][0]}")
    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    try:
        if "--show" in sys.argv:
            print("Red pointer tracing the lines for 30 s (laser off).")
            tbk.trace_red(j, [line_pts(i) for i in idx], 30, speed_mm_s=300)
            return
        print("\nGoggles on, enclosure closed. Card on a slope, right end raised.")
        if input("Type FIRE to continue: ").strip() != "FIRE":
            raise SystemExit("cancelled")
        for i in idx:
            print(f"  firing line {i + 1}: {LINES[i][0]}", flush=True)
            fire(j, LINES[i], line_pts(i))
        print("done. Which lines marked, and where along their length?")
    finally:
        j.close()


if __name__ == "__main__":
    main()
