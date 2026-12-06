"""Map the machine's start button and spare output. No laser commands at all.

    python probe_io.py watch     # 20 s: press the START button a few times
    python probe_io.py out1      # OUT1 high for 10 s: listen for a relay click / fan
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk                                           # paths / backend
from dbk2jp import Job, FIBER


def watch(j, secs=20):
    print(f"Watching inputs for {secs} s. Press START a few times (hold ~1 s each).")
    last = None
    t0 = time.time()
    while time.time() - t0 < secs:
        w = j.status_word()
        st = j.status()
        key = (w & 0xFF00, j.sgin())
        if key != last:
            ins = (w & 0xFF00) >> 8
            print(f"  t={time.time() - t0:5.1f}s  inputs IN7..IN0 = {ins:08b}"
                  f"  remark={'idle' if w & 0x0800 else 'PRESSED'}"
                  f"  laser-ok={j.sgin()}  raw={bytes(st).hex()}", flush=True)
            last = key
        time.sleep(0.03)


def out1(j, secs=10):
    print(f"OUT1 HIGH for {secs} s - listen/look for a relay click, fan, or light.", flush=True)
    j.out(1, 1)
    try:
        time.sleep(secs)
    finally:
        j.out(1, 0)
    print("OUT1 low again.")


if __name__ == "__main__":
    mode = sys.argv[1] if len(sys.argv) > 1 else "watch"
    j = Job(FIBER, unlock_now=True)
    try:
        {"watch": watch, "out1": out1}[mode](j)
    finally:
        j.close()
