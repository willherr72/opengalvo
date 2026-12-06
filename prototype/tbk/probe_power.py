"""Pump power control, now that we know the recipe:

  PRIME  : laser type 0x00 + MO, with analog command 0x0207 = value
           -> the board latches that value as the pump-current setpoint
  ENABLE : UV code 0x33 + MO (+ 0212/0213), duty 50 -> LY on, pump runs

Confirmed: `probe_dac.py 13` alone = off, `12 13` and `11 13` = on.

Each step: press Enter, it runs, then type "current, LY, anything seen".
Every ENABLE is an unbroken 6 s line, each step on its own line:
x -40..-30 mm, starting 30 mm in front of centre, 3 mm steps toward you.
The script primes 0 (pump current off) at the end, even on Ctrl+C.

    python probe_power.py
Lid closed / beam blocked, goggles for 808 + 1064 nm. Fans: keep runs short.
"""
import os, sys, csv, time, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import probe_cont as C

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "power_log.csv")
ENABLE_S = 6.0
UV, CO2 = 0x3300, 0x2200

#  label, prime value (None = don't prime), enable code (None = don't enable)
STEPS = [
    ("prime 1600, enable UV   (reproduce 11 -> 13)",   1600, UV),
    ("enable UV again, NO new prime (does it stay latched?)", None, UV),
    ("prime 0, enable UV      (should stay OFF)",      0,    UV),
    ("prime 800, enable UV",                            800,  UV),
    ("prime 2400, enable UV",                           2400, UV),
    ("prime 3200, enable UV",                           3200, UV),
    ("prime 1600, enable with CO2 code instead",        1600, CO2),
]


def line(i):
    y = -30.0 - 3.0 * i
    return (-40.0, y), (-30.0, y)


def reset(j):
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))


def prime(j, value, at):
    """Type 0x00 + MO header carrying the analog word, ~1 s of marking (as states 11/12 did)."""
    reset(j)
    a = j.mm(*at)
    blob = S.cmd(0x0211, 0x0000, 0x0100, 0, 0, 0) + S.set_power_raw(30, 0xCC, duty_pct=50)
    blob += S.cmd(0x0207, value & 0x0FFF, 0, 0, 0, 0)
    blob += C.TICK_OFF + S.cmd(0x0208, 0, 0, 0, 0, 0) + S.cmd(0x0241, 500, a[0], a[1], 0, 500)
    for k in range(20):                                    # 20 x 50 ms in place
        blob += S.cmd(0x0243, 50_000, a[0], a[1], 0, 0)
    j._live = True
    j.b.write_data(blob)
    time.sleep(1.2)
    j.laser_off()
    time.sleep(0.3)


def enable(j, code, a_mm, b_mm):
    reset(j)
    a, b = j.mm(*a_mm), j.mm(*b_mm)
    blob = S.cmd(0x0211, code, 0x0100, 8000, 0, 0) + S.set_power_raw(30, 0xCC, duty_pct=50)
    blob += C.EXTRAS + C.TICK_OFF + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, a[0], a[1], 0, 500)
    n = int(ENABLE_S * 1e6 / C.VEC_US)
    for k in range(n):
        x, y = b if k % 2 == 0 else a
        blob += S.cmd(0x0243, C.VEC_US, x, y, 0, 100 if k == n - 1 else 0)
    j._live = True
    j.b.write_data(blob)
    t0 = time.time()
    try:
        while time.time() - t0 < ENABLE_S + 0.3:
            print(f"\r    ENABLED {ENABLE_S + 0.3 - (time.time() - t0):4.1f} s left ", end="", flush=True)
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
            for i, (label, pv, code) in enumerate(STEPS):
                a, b = line(i)
                input(f"\n[{i + 1}] {label}\n    press Enter to run ")
                if pv is not None:
                    print(f"    priming pump setpoint = {pv}", flush=True)
                    prime(j, pv, a)
                enable(j, code, a, b)
                ans = input("    Current, LY, anything seen? ")
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), i + 1, label, a[1], ans])
                f.flush()
        finally:
            print("\n    priming 0 (pump current off) ...", flush=True)
            try:
                prime(j, 0, (-45.0, -30.0))
            finally:
                j.close()
            print("    done. Log:", os.path.abspath(LOG))


if __name__ == "__main__":
    main()
