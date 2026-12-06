"""Trace a square with the red pointer only (laser not fired), for field calibration.

usage: frame_counts.py [half_span_counts=0x2000] [seconds=20]
The square spans centre +/- half_span on both axes.
"""
import os, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "vendor", "CtrlBSL-py"))
os.environ.setdefault("DBK2JP_BACKEND", "libusb")
from dbk2jp import Job, FIBER

half = int(sys.argv[1], 0) if len(sys.argv) > 1 else 0x2000
secs = float(sys.argv[2]) if len(sys.argv) > 2 else 20
c = 0x8000
sq = [(c - half, c - half), (c + half, c - half), (c + half, c + half), (c - half, c + half)]

with Job(FIBER) as j:
    j.configure(freq_khz=30, power_byte=0x00)      # zero power, MO/PA left off
    j.red_light(True)
    t0 = time.time(); n = 0
    while time.time() - t0 < secs:
        if j.free_cache() > 16:
            for x, y in sq:
                j.jump(x, y, speed=3000, delay=0)
                n += 1
        else:
            time.sleep(0.005)
    time.sleep(0.5)
    j.jump(c, c)
    j.red_light(False)
    print(f"traced {n} jumps; square = {2*half:#x} counts per side ({2*half/65536:.3f} of full span)")
