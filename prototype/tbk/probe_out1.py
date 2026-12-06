"""Does OUT1 enable the laser source?

Slot 8 (CO2 header) only ever fired right after slot 7, the slot that raises
OUT1. Here OUT1 is held HIGH (with a warm-up wait) while firing, after one
control square with OUT1 low.

Row of 3 mm squares, 10 mm in FRONT of centre, 5 mm apart, 1 = leftmost:
    1  control: slot 8 header, OUT1 LOW
    --- OUT1 high, wait WARMUP s ---
    2  slot 8 header (CO2 code, byte 0xCC, duty 50)
    3  fiber header (0x11 + MO, byte 0xCC, duty 50)
    4  fiber header, byte 0x66 (40 %), duty 50
    5  CO2 code, byte 0xCC, duty 20
    --- OUT1 low ---

Power-cycle the machine first so nothing is left over from earlier runs.
Use black-marker cardboard, cover CLOSED.

    python probe_out1.py --show     # red pointer traces the squares (no laser)
    python probe_out1.py            # fire (asks for FIRE)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import artwork as A
import numpy as np

WARMUP = 5.0
FREQ, MM_S = 30, 200
SIZE, PITCH, STEP, ROW_Y = 3.0, 0.1, 5.0, -10.0
EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)

#  label, 0x0211 P0, P1, P2, extras, power byte, duty
CONTROL = ("control: slot 8 header, OUT1 low", 0x2200, 0x0100, 8000, EXTRAS, 0xCC, 50)
WITH_OUT1 = [
    ("slot 8 header, OUT1 high",               0x2200, 0x0100, 8000, EXTRAS, 0xCC, 50),
    ("fiber 0x11 + MO, byte 0xCC, OUT1 high",  0x1100, 0x0100, 0,    b"",     0xCC, 50),
    ("fiber 0x11 + MO, byte 0x66, OUT1 high",  0x1100, 0x0100, 0,    b"",     0x66, 50),
    ("CO2 code, byte 0xCC, duty 20, OUT1 high", 0x2200, 0x0100, 8000, EXTRAS, 0xCC, 20),
]
N = 1 + len(WITH_OUT1)


def square(i):
    x = -(N - 1) / 2 * STEP + i * STEP
    h = SIZE / 2
    return np.array([(x - h, ROW_Y - h), (x + h, ROW_Y - h), (x + h, ROW_Y + h),
                     (x - h, ROW_Y + h), (x - h, ROW_Y - h)])


def fire(j, v, sq):
    label, p0, p1, p2, extra, pbyte, duty = v
    segs = A.hatch([sq], pitch_mm=PITCH)
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    sx, sy = j.mm(*segs[0][0])
    blob = S.cmd(0x0211, p0, p1, p2, 0, 0)
    blob += S.set_power_raw(FREQ, pbyte, duty_pct=duty)
    blob += extra + S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, sx, sy, 0, 500)
    j._live = True
    j.b.write_data(blob)
    r = j.segments_mm(segs, mm_s=MM_S, delay=100, jump_speed=600, jump_delay=300)
    time.sleep(r["us"] * 1e-6 * 0.2 + 0.5)
    j.laser_off()                       # zeroes MO/power/gate; does not touch OUT1
    time.sleep(0.5)


def main():
    print(f"  1 : {CONTROL[0]}")
    for k, v in enumerate(WITH_OUT1):
        print(f"  {k + 2} : {v[0]}")
    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    try:
        if "--show" in sys.argv:
            print("Red pointer tracing the squares for 30 s (laser off).")
            tbk.trace_red(j, [square(i).tolist() for i in range(N)], 30, speed_mm_s=400)
            return
        print("\nCover CLOSED (or 1064 nm goggles on).")
        if input("Type FIRE to continue: ").strip() != "FIRE":
            raise SystemExit("cancelled")
        print("  firing 1 (control)", flush=True)
        fire(j, CONTROL, square(0))
        print(f"  OUT1 high, waiting {WARMUP:.0f} s for the source to start", flush=True)
        j.out(1, 1)
        try:
            time.sleep(WARMUP)
            for k, v in enumerate(WITH_OUT1):
                print(f"  firing {k + 2}: {v[0]}", flush=True)
                fire(j, v, square(k + 1))
        finally:
            j.out(1, 0)
            print("  OUT1 low")
        print("done. Which squares etched (1-5), and how strongly?")
    finally:
        j.close()


if __name__ == "__main__":
    main()
