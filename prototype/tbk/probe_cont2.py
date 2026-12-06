"""Continuous enable works (LY solid under CO2 code), but supply current only
rises ~0.2 A. What sets the pump CURRENT? Every state is an unbroken 8 s run,
same as probe_cont, re-testing the knobs that earlier gap-ridden tests could
not judge.

Lines: x +10..+20 mm, starting 50 mm in front of centre, stepping 3 mm toward
you. After each state: type "current, LY state", Enter.
If the current jumps by an amp or more, the pump is on: note it, and look at
the card afterwards.

    python probe_cont2.py          # all
    python probe_cont2.py 3 4      # just these
Lid closed / beam blocked, goggles for 808 + 1064 nm, black card under the lines.
"""
import os, sys, csv, time, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import probe_cont as C

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "cont2_log.csv")
P1_MO, P1_NONE, P1_BSL = 0x0100, 0x0000, 0x4100

#  label, P1 flags, power byte, freq kHz, duty %, DAC (None = not sent), OUT1
STATES = [
    ("duty 50 (baseline, = last test)",           P1_MO, 0x00, 30, 50,  None, False),
    ("duty 80",                                   P1_MO, 0x00, 30, 80,  None, False),
    ("duty 100 (line held HIGH, no pulses)",      P1_MO, 0x00, 30, 100, None, False),
    ("duty 100 at 1 kHz",                         P1_MO, 0x00, 1,  100, None, False),
    ("duty 50 + analog 2000",                     P1_MO, 0x00, 30, 50,  2000, False),
    ("duty 50 + analog 4095",                     P1_MO, 0x00, 30, 50,  4095, False),
    ("duty 50, power byte 0xFF",                  P1_MO, 0xFF, 30, 50,  None, False),
    ("duty 50 + OUT1 high",                       P1_MO, 0x00, 30, 50,  None, True),
    ("duty 50, MO flag OFF",                      P1_NONE, 0x00, 30, 50, None, False),
    ("duty 50, BslApp flags 0x4100",              P1_BSL, 0x00, 30, 50,  None, False),
]


def run(j, i, st):
    label, p1, pbyte, freq, duty, dac, out1 = st
    y = -50.0 - 3.0 * i
    a, b = j.mm(10.0, y), j.mm(20.0, y)
    if out1:
        j.out(1, 1)
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    blob = S.cmd(0x0211, 0x2200, p1, 8000, 0, 0) + S.set_power_raw(freq, pbyte, duty_pct=duty)
    if dac is not None:
        blob += S.cmd(0x0207, dac & 0x0FFF, 0, 0, 0, 0)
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
            print(f"\r    running {C.SECS + 0.3 - (time.time() - t0):4.1f} s left ", end="", flush=True)
            time.sleep(0.2)
        print()
    finally:
        j.laser_off()
        if out1:
            j.out(1, 0)
    return y


def main():
    idx = [int(a) - 1 for a in sys.argv[1:] if a.isdigit()] or list(range(len(STATES)))
    print("Lid closed / beam blocked, goggles for 808 + 1064 nm.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")
    os.makedirs(os.path.dirname(LOG), exist_ok=True)
    new = not os.path.exists(LOG)
    with open(LOG, "a", newline="") as f:
        w = csv.writer(f)
        if new:
            w.writerow(["when", "state", "setting", "line_y_mm", "answer"])
        j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
        try:
            for i in idx:
                st = STATES[i]
                input(f"\n[{i + 1}] CO2 code, {st[0]}\n    watch the meter + LY, press Enter to start ")
                y = run(j, i, st)
                ans = input("    Highest current, and LY state? ")
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), i + 1, st[0], y, ans])
                f.flush()
            print("\ndone, everything off. Log:", os.path.abspath(LOG))
        finally:
            j.close()


if __name__ == "__main__":
    main()
