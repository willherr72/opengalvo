"""Staged red-pointer check. Watch the bed; note which stages show red.

  [1] beam on, mirrors parked at centre (should be a still dot)
  [2] slow square, ~25 mm, 100 mm/s (a dot you can follow)
  [3] the real `orient` trace, 1500 mm/s (should look like a square + 2 arms)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk                                     # sets up paths / backend
from dbk2jp import Job, FIBER
from dbk2jp.field import Field
from dbk2jp import protocol as S

f = Field(size_mm=100.0)
h = tbk.ORIENT_HALF * f.mm_per_count
sq = [(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)]
arms = [(0, 0), (h * 0.8, 0), (0, 0), (0, h * 0.4), (0, 0)]

j = Job(FIBER, field=f)
try:
    print("[1] beam on, parked at centre - 6 s", flush=True)
    tbk.red_light(j, True)
    j.b.write_data(S.cmd(0x0241, 2000, 0x8000, 0x8000, 0, 500))
    time.sleep(6)
    tbk.red_light(j, False); time.sleep(1.5)

    print("[2] slow square, 100 mm/s - 10 s", flush=True)
    tbk.trace_red(j, [sq], 10, speed_mm_s=100)
    time.sleep(1.5)

    print("[3] orient trace, 1500 mm/s - 10 s", flush=True)
    tbk.trace_red(j, [sq, arms], 10)
    print("done")
finally:
    j.close()
