"""Slot 8 gives a faint light. Change ONE knob at a time from slot 8 and see
which one makes it brighter, dimmer, or kills it.

Each step hatches a 3 mm square for ~4 s, in a row 6 mm BEHIND round 1's row,
5 mm apart, step 1 = leftmost. Watch each step and rate it:
0 = nothing, 1 = faint (like slot 8), 2 = clearly brighter, 3 = bright / sparks.

    python probe_sweep.py --show    # red pointer traces the squares (no laser)
    python probe_sweep.py           # fire all (asks for FIRE)
    python probe_sweep.py 1 4 7     # fire only these
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import artwork as A
import numpy as np

FREQ, MM_S, PASSES = 30, 100, 4
SIZE, PITCH, STEP, ROW_Y = 3.0, 0.1, 5.0, 6.0
EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)
CO2, FIB = 0x2200, 0x1100

#  label,                                   type, power byte, PWM duty %
STEPS = [
    ("slot 8 exactly: CO2, byte 0xCC, duty 50",  CO2, 0xCC, 50),
    ("CO2, byte 0xFF, duty 50",                  CO2, 0xFF, 50),
    ("CO2, byte 0x00, duty 50",                  CO2, 0x00, 50),
    ("CO2, byte 0xCC, duty 95",                  CO2, 0xCC, 95),
    ("CO2, byte 0xCC, duty 10",                  CO2, 0xCC, 10),
    ("CO2, byte 0xCC, duty 0",                   CO2, 0xCC, 0),
    ("CO2, byte 0xFF, duty 95",                  CO2, 0xFF, 95),
    ("fiber, byte 0xCC, duty 50",                FIB, 0xCC, 50),
    ("fiber, byte 0xFF, duty 95",                FIB, 0xFF, 95),
]


def xy(i):
    return (-(len(STEPS) - 1) / 2 * STEP + i * STEP, ROW_Y)


def square(i):
    x, y = xy(i)
    h = SIZE / 2
    return np.array([(x - h, y - h), (x + h, y - h), (x + h, y + h), (x - h, y + h), (x - h, y - h)])


def fire(j, step, sq):
    label, typ, pbyte, duty = step
    segs = A.hatch([sq], pitch_mm=PITCH) * PASSES
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    sx, sy = j.mm(*segs[0][0])
    blob = S.cmd(0x0211, typ, 0x0100, 8000, 0, 0)
    blob += S.set_power_raw(FREQ, pbyte, duty_pct=duty)
    blob += EXTRAS + S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, sx, sy, 0, 500)
    j._live = True
    j.b.write_data(blob)
    r = j.segments_mm(segs, mm_s=MM_S, delay=100, jump_speed=600, jump_delay=300)
    time.sleep(r["us"] * 1e-6 + 0.3)
    j.laser_off()
    time.sleep(1.5)                                   # dark gap between steps


def main():
    idx = [int(a) - 1 for a in sys.argv[1:] if a.isdigit()] or list(range(len(STEPS)))
    for i in idx:
        print(f"  step {i + 1} at x = {xy(i)[0]:+5.1f} mm : {STEPS[i][0]}")
    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    try:
        if "--show" in sys.argv:
            print("Red pointer tracing the squares for 30 s (laser off).")
            tbk.trace_red(j, [square(i).tolist() for i in idx], 30, speed_mm_s=400)
            return
        print("\nGoggles on, enclosure closed.")
        if input("Type FIRE to continue: ").strip() != "FIRE":
            raise SystemExit("cancelled")
        for i in idx:
            print(f"  step {i + 1}: {STEPS[i][0]}  (rate 0-3)", flush=True)
            fire(j, STEPS[i], square(i))
        print("done. Send me the 0-3 rating for each step.")
    finally:
        j.close()


if __name__ == "__main__":
    main()
