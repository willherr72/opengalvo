"""The pump fires on a PWM-type job (UV/CO2 code) only if the job run just
before it was a NON-PWM type (0x00 or fiber 0x11). Prime VALUE didn't matter
(prime 0 worked). Every earlier hit fits this, e.g. round-1 slot 8 came right
after slot 7 (type 0x00), probe_out1/out2 square 5 right after a fiber square.
It looks like one "arm" per enable: the second enable in a row fails.

This pins down the arming rule and whether it survives the jumps a real
engraving needs. Each step: Enter to run, then type "laser on? current?".
Afterwards, look at the card: which lines / strokes etched.

Lines: x +30..+40 mm, step i at 30 + 4*i mm IN FRONT of centre. Steps 7-8 are
5 short strokes, 0.7 mm apart, inside that 4 mm band.

    python probe_arm.py
Lid closed / beam blocked, goggles for 808 + 1064 nm.
"""
import os, sys, csv, time, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import probe_cont as C

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "arm_log.csv")
UV = 0x3300
VEC = 50_000                     # us per vector

#  label, arm (None | (type code, power byte, with_vectors)), strokes, tickle
STEPS = [
    ("arm type 0x00 byte 0xCC, then enable UV (baseline)",  (0x0000, 0xCC, True),  1, False),
    ("enable UV with NO arm (expect nothing)",              None,                  1, False),
    ("arm with FIBER type 0x11 instead, then enable UV",    (0x1100, 0xCC, True),  1, False),
    ("arm header only (no vectors run), then enable UV",    (0x0000, 0xCC, False), 1, False),
    ("arm type 0x00 byte 0x00, then enable UV",             (0x0000, 0x00, True),  1, False),
    ("arm type 0x00 byte 0xFF, then enable UV",             (0x0000, 0xFF, True),  1, False),
    ("arm, then 5 separate strokes with jumps between",     (0x0000, 0xCC, True),  5, False),
    ("arm, then 5 strokes with jumps, tickle ON",           (0x0000, 0xCC, True),  5, True),
]


def reset(j):
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))


def arm(j, code, pbyte, vectors, park_mm):
    reset(j)
    p = j.mm(*park_mm)
    blob = S.cmd(0x0211, code, 0x0100, 0, 0, 0) + S.set_power_raw(30, pbyte, duty_pct=50)
    blob += C.TICK_OFF + S.cmd(0x0208, 0, 0, 0, 0, 0) + S.cmd(0x0241, 500, p[0], p[1], 0, 500)
    if vectors:
        blob += b"".join(S.cmd(0x0243, 20_000, p[0], p[1], 0, 0) for _ in range(10))   # 0.2 s parked
    j._live = True
    j.b.write_data(blob)
    time.sleep(0.5)
    j.laser_off()
    time.sleep(0.3)


def enable(j, y0, strokes, tickle):
    reset(j)
    blob = S.cmd(0x0211, UV, 0x0100, 8000, 0, 0) + S.set_power_raw(30, 0xCC, duty_pct=50)
    blob += C.EXTRAS + (C.TICK_ON if tickle else C.TICK_OFF) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    total_us = 0
    if strokes == 1:                                  # one unbroken 4 s run, back and forth
        a, b = j.mm(30.0, y0), j.mm(40.0, y0)
        blob += S.cmd(0x0241, 500, a[0], a[1], 0, 500)
        n = 80
        for k in range(n):
            x, y = b if k % 2 == 0 else a
            blob += S.cmd(0x0243, VEC, x, y, 0, 100 if k == n - 1 else 0)
        total_us = n * VEC
    else:                                             # 5 strokes, 10 mm in 0.5 s each, jump between
        for s in range(strokes):
            y = y0 - 0.7 * s
            pts = [j.mm(30.0 + d, y) for d in range(0, 11)]          # 1 mm steps, 50 ms each
            blob += S.cmd(0x0241, 2000, pts[0][0], pts[0][1], 0, 300)
            for k, p in enumerate(pts[1:]):
                blob += S.cmd(0x0243, VEC, p[0], p[1], 0, 100 if k == 9 else 0)
            total_us += 10 * VEC + 2300
    j._live = True
    j.b.write_data(blob)
    t0 = time.time()
    try:
        while time.time() - t0 < total_us * 1e-6 + 0.3:
            print(f"\r    ENABLED {total_us * 1e-6 + 0.3 - (time.time() - t0):4.1f} s left ", end="", flush=True)
            time.sleep(0.2)
        print()
    finally:
        j.laser_off()


def main():
    print("Lid closed / beam blocked, goggles for 808 + 1064 nm.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")
    os.makedirs(os.path.dirname(LOG), exist_ok=True)
    new = not os.path.exists(LOG)
    with open(LOG, "a", newline="") as f:
        w = csv.writer(f)
        if new:
            w.writerow(["when", "step", "setting", "line_y_mm", "answer"])
        j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
        try:
            for i, (label, a, strokes, tickle) in enumerate(STEPS):
                y0 = -30.0 - 4.0 * i
                input(f"\n[{i + 1}] {label}\n    press Enter to run ")
                if a is not None:
                    arm(j, a[0], a[1], a[2], (45.0, y0))
                enable(j, y0, strokes, tickle)
                ans = input("    Laser on? current if you saw it? ")
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), i + 1, label, y0, ans])
                f.flush()
            print("\ndone. Now look at the card: which lines / strokes etched? Log:", os.path.abspath(LOG))
        finally:
            j.close()


if __name__ == "__main__":
    main()
