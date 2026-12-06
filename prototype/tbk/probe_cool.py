"""Pump only comes on for the FIRST run after a pause (6.6 A), then stays off
(2.7 A). Is it a cool-down / protection timer, or does a fresh board
connection re-arm it?

The same state every time: CO2 code, byte 0x00, duty 50, an unbroken 8 s mark.
Sequence:
    run A  (first run, after whatever idle you had)
    run B  immediately after A
    wait 30 s, run C
    wait 60 s, run D
    close + reopen the board connection, run E immediately
    wait 120 s, run F
After each run: answer "peak current, did it STAY high the whole 8 s or drop".

Lines: x +25..+35 mm, starting 50 mm in front of centre, 3 mm steps toward you.
Lid closed / beam blocked, goggles for 808 + 1064 nm, black card under the lines.

    python probe_cool.py
"""
import os, sys, csv, time, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import probe_cont as C

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "cool_log.csv")
#  name, wait before (s), reopen board first
SEQ = [("A", 0, False), ("B", 0, False), ("C", 30, False), ("D", 60, False),
       ("E", 0, True), ("F", 120, False)]


def run(j, i):
    y = -50.0 - 3.0 * i
    a, b = j.mm(25.0, y), j.mm(35.0, y)
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    blob = S.cmd(0x0211, 0x2200, 0x0100, 8000, 0, 0) + S.set_power_raw(30, 0x00, duty_pct=50)
    blob += C.EXTRAS + C.TICK_OFF + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, a[0], a[1], 0, 500)
    n = int(C.SECS * 1e6 / C.VEC_US)
    for k in range(n):
        x, yy = b if k % 2 == 0 else a
        blob += S.cmd(0x0243, C.VEC_US, x, yy, 0, 100 if k == n - 1 else 0)
    j._live = True
    j.b.write_data(blob)
    t0 = time.time()
    try:
        while time.time() - t0 < C.SECS + 0.3:
            print(f"\r    FIRING {C.SECS + 0.3 - (time.time() - t0):4.1f} s left ", end="", flush=True)
            time.sleep(0.2)
        print()
    finally:
        j.laser_off()
    return y


def countdown(secs):
    t0 = time.time()
    while time.time() - t0 < secs:
        print(f"\r    waiting {secs - (time.time() - t0):5.1f} s (laser off) ", end="", flush=True)
        time.sleep(0.5)
    print()


def main():
    print("Lid closed / beam blocked, goggles for 808 + 1064 nm.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")
    os.makedirs(os.path.dirname(LOG), exist_ok=True)
    new = not os.path.exists(LOG)
    with open(LOG, "a", newline="") as f:
        w = csv.writer(f)
        if new:
            w.writerow(["when", "run", "wait_before_s", "reopened", "line_y_mm", "answer"])
        j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
        try:
            for i, (name, wait, reopen) in enumerate(SEQ):
                print(f"\n[run {name}]" + (f" after {wait} s" if wait else "") +
                      (" - reopening board connection" if reopen else ""))
                if reopen:
                    j.close()
                    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
                if wait:
                    countdown(wait)
                input("    watch the meter, press Enter to fire ")
                y = run(j, i)
                ans = input("    Peak current, and did it stay high all 8 s or drop? ")
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), name, wait, reopen, y, ans])
                f.flush()
            print("\ndone, everything off. Log:", os.path.abspath(LOG))
        finally:
            j.close()


if __name__ == "__main__":
    main()
