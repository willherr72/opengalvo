"""One test at a time: you press Enter to fire each one, then rate it.

For every test:
  1. the red pointer outlines where it will fire (3 s)
  2. you press Enter to fire  (s = skip, r = repeat previous test, q = quit)
  3. you type what you saw:   0 nothing, 1 faint, 2 clear, 3 strong
Results go to out/fire_log.csv, so nothing depends on counting squares.

OUT1 (the source enable) goes high at the start, with a warm-up, and stays
high until the script ends.

Each test gets its own 3 mm square on a grid starting at --origin (mm, +X
right, +Y away from you), 5 per row, rows stepping away from you.

    python probe_step.py                    # default plan, grid at 0,25
    python probe_step.py --origin -10,40
"""
import os, sys, csv, time, argparse, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
import probe_out1 as P
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
LOG = os.path.join(HERE, "..", "out", "fire_log.csv")
E = P.EXTRAS
WARMUP = 10.0
COLS, PITCH_GRID, SIZE = 5, 5.0, 3.0


def co2(duty, byte=0xCC):
    return (f"CO2 code, byte 0x{byte:02X}, duty {duty}%", 0x2200, 0x0100, 8000, E, byte, duty)


def fiber(duty, byte=0xCC):
    return (f"fiber code, byte 0x{byte:02X}, duty {duty}%", 0x1100, 0x0100, 0, b"", byte, duty)


# Is it repeatable at one setting, then how does duty change it?
PLAN = [co2(10)] * 5 + [co2(5), co2(15), co2(20), co2(30), fiber(10)]


def cell(k, origin):
    x = origin[0] + (k % COLS - (COLS - 1) / 2) * PITCH_GRID
    y = origin[1] + (k // COLS) * PITCH_GRID
    h = SIZE / 2
    return np.array([(x - h, y - h), (x + h, y - h), (x + h, y + h), (x - h, y + h), (x - h, y - h)]), (x, y)


def ask(prompt, ok):
    while True:
        a = input(prompt).strip().lower()
        if a in ok:
            return a
        print(f"   please type one of: {', '.join(repr(o) for o in ok)}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--origin", default="0,25")
    ap.add_argument("--warmup", type=float, default=WARMUP)
    a = ap.parse_args()
    origin = tuple(float(v) for v in a.origin.split(","))

    os.makedirs(os.path.dirname(LOG), exist_ok=True)
    new = not os.path.exists(LOG)
    logf = open(LOG, "a", newline="")
    log = csv.writer(logf)
    if new:
        log.writerow(["when", "cell", "x_mm", "y_mm", "setting", "type", "byte", "duty",
                      "secs_after_out1", "sgin", "result"])

    print("Cover CLOSED (or 1064 nm goggles on) for the whole session.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")

    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    k, queue, last = 0, list(PLAN), None
    try:
        j.out(1, 1)
        t_on = time.time()
        print(f"OUT1 high, warming up {a.warmup:.0f} s ...", flush=True)
        time.sleep(a.warmup)
        while queue:
            v = queue[0]
            sq, (x, y) = cell(k, origin)
            print(f"\n=== test {k + 1}: {v[0]}  at x={x:+.0f}, y={y:+.0f} mm  ({len(queue)} left in plan)")
            print("   red pointer showing the spot ...", flush=True)
            tbk.trace_red(j, [sq.tolist()], 3, speed_mm_s=400)
            c = ask("   Enter = FIRE, s = skip, r = repeat previous test here, q = quit: ",
                    ["", "s", "r", "q"])
            if c == "q":
                break
            if c == "s":
                queue.pop(0)
                continue
            if c == "r":
                if last is None:
                    print("   nothing to repeat yet")
                    continue
                v = last
            else:
                queue.pop(0)
            secs = time.time() - t_on
            sg = j.sgin()
            print(f"   firing: {v[0]}", flush=True)
            P.fire(j, v, sq)
            res = ask("   What did you see? 0 nothing, 1 faint, 2 clear, 3 strong: ", ["0", "1", "2", "3"])
            log.writerow([datetime.datetime.now().isoformat(timespec="seconds"), k + 1,
                          f"{x:.1f}", f"{y:.1f}", v[0], f"0x{v[1]:04X}", f"0x{v[5]:02X}", v[6],
                          f"{secs:.0f}", sg, res])
            logf.flush()
            last, k = v, k + 1
    finally:
        try:
            j.out(1, 0)
            print("\nOUT1 low.")
        finally:
            j.close()
            logf.close()
    print(f"Results saved to {os.path.abspath(LOG)}")


if __name__ == "__main__":
    main()
