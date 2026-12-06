"""probe_out1 square 5 etched (CO2 code, byte 0xCC, duty 20, ~11 s after OUT1
went high); square 2 (same, duty 50, ~5 s after) did not. Is it the warm-up
time or the duty?

OUT1 high, wait WARMUP s, then a row of 3 mm squares 16 mm in FRONT of centre,
5 mm apart, 1 = leftmost:
    1  CO2, byte 0xCC, duty 50   (square 2 again, now warmed up)
    2  CO2, byte 0xCC, duty 20   (square 5 again)
    3  fiber 0x11, byte 0xCC, duty 50
    4  fiber 0x11, byte 0xCC, duty 20
    5  CO2, byte 0xCC, duty 10
    6  CO2, byte 0xCC, duty 35
    7  CO2, byte 0x00, duty 20   (does the power byte matter?)
    8  CO2, byte 0xCC, duty 20   (repeat of 2: still working at the end?)

Black-marker cardboard, cover CLOSED.
    python probe_out2.py --show
    python probe_out2.py
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
import probe_out1 as P

WARMUP = 15.0
P.ROW_Y = -16.0
E = P.EXTRAS
VARIANTS = [
    ("CO2, byte 0xCC, duty 50",   0x2200, 0x0100, 8000, E,   0xCC, 50),
    ("CO2, byte 0xCC, duty 20",   0x2200, 0x0100, 8000, E,   0xCC, 20),
    ("fiber, byte 0xCC, duty 50", 0x1100, 0x0100, 0,    b"", 0xCC, 50),
    ("fiber, byte 0xCC, duty 20", 0x1100, 0x0100, 0,    b"", 0xCC, 20),
    ("CO2, byte 0xCC, duty 10",   0x2200, 0x0100, 8000, E,   0xCC, 10),
    ("CO2, byte 0xCC, duty 35",   0x2200, 0x0100, 8000, E,   0xCC, 35),
    ("CO2, byte 0x00, duty 20",   0x2200, 0x0100, 8000, E,   0x00, 20),
    ("CO2, byte 0xCC, duty 20",   0x2200, 0x0100, 8000, E,   0xCC, 20),
]
P.N = len(VARIANTS)


def main():
    for i, v in enumerate(VARIANTS):
        print(f"  {i + 1} : {v[0]}")
    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    try:
        if "--show" in sys.argv:
            print("Red pointer tracing the squares for 30 s (laser off).")
            tbk.trace_red(j, [P.square(i).tolist() for i in range(P.N)], 30, speed_mm_s=400)
            return
        print("\nCover CLOSED (or 1064 nm goggles on).")
        if input("Type FIRE to continue: ").strip() != "FIRE":
            raise SystemExit("cancelled")
        print(f"  OUT1 high, waiting {WARMUP:.0f} s", flush=True)
        j.out(1, 1)
        t0 = time.time()
        try:
            time.sleep(WARMUP)
            for i, v in enumerate(VARIANTS):
                print(f"  t={time.time() - t0:4.1f}s firing {i + 1}: {v[0]}", flush=True)
                P.fire(j, v, P.square(i))
        finally:
            j.out(1, 0)
            print("  OUT1 low")
        print("done. Which squares etched (1-8), and how dark is each?")
    finally:
        j.close()


if __name__ == "__main__":
    main()
