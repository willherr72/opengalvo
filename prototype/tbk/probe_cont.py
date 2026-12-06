"""Does the pump driver need its enable held CONTINUOUSLY?

Every earlier test had laser-off gaps: dbk2jp's segments() puts a jump between
every segment, so the gate dropped every 0.1 s (hold tests) or every few ms
(hatched squares). The LY LED flashing fits an enable that keeps restarting.

Here each state is ONE unbroken run of mark vectors, 8 s, no jumps: a 10 mm
line traced back and forth at 200 mm/s. After each state the script asks what
you saw (normal typed answer, then Enter).

Lines: x from +10 to +20 mm, starting 30 mm in front of centre and stepping
3 mm toward you, state 1 furthest back.

    python probe_cont.py           # all states
    python probe_cont.py 1 4       # just these
Lid closed / beam blocked, goggles for 808 + 1064 nm, black card under the lines.
"""
import os, sys, csv, time, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S

FREQ, SECS, VEC_US = 30, 8.0, 50_000          # 50 ms per 10 mm pass = 200 mm/s
EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)
TICK_ON = S.cmd(0x0217, 0x0100, int(48000 / 5.0), 48, 0, 0)   # 5 kHz, 1 us
TICK_OFF = S.cmd(0x0217, 0, 0, 0, 0, 0)
LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "cont_log.csv")
CO2 = (0x2200, 0x0100, 8000, EXTRAS)

#  label, header, power byte, duty, tickle, mark (False = parked, beam not gated on)
STATES = [
    ("CO2 code, byte 0x00, duty 50, continuous mark",            CO2, 0x00, 50, False, True),
    ("CO2 code, byte 0xCC, duty 50, continuous mark",            CO2, 0xCC, 50, False, True),
    ("CO2 code, byte 0x00, duty 50, continuous mark (repeat)",   CO2, 0x00, 50, False, True),
    ("CO2 code, tickle ON, parked, no marking",                  CO2, 0x00, 50, True,  False),
    ("CO2 code, tickle ON + continuous mark, byte 0x00",         CO2, 0x00, 50, True,  True),
    ("FIBER code + MO, byte 0xFF, duty 50, continuous mark",     (0x1100, 0x0100, 0, b""), 0xFF, 50, False, True),
]


def run(j, i, st):
    label, (p0, p1, p2, extra), pbyte, duty, tickle, mark = st
    y = -30.0 - 3.0 * i
    a, b = j.mm(10.0, y), j.mm(20.0, y)
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    blob = S.cmd(0x0211, p0, p1, p2, 0, 0) + S.set_power_raw(FREQ, pbyte, duty_pct=duty)
    blob += extra + (TICK_ON if tickle else TICK_OFF) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, a[0], a[1], 0, 500)
    if mark:
        n = int(SECS * 1e6 / VEC_US)
        for k in range(n):
            x, yy = b if k % 2 == 0 else a
            blob += S.cmd(0x0243, VEC_US, x, yy, 0, 100 if k == n - 1 else 0)
    j._live = True
    j.b.write_data(blob)
    t0 = time.time()
    while time.time() - t0 < SECS + 0.3:
        print(f"\r    running {SECS + 0.3 - (time.time() - t0):4.1f} s left ", end="", flush=True)
        time.sleep(0.2)
    print()
    j.laser_off()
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
                input(f"\n[{i + 1}] {st[0]}\n    watch the meter + LEDs, press Enter to start ")
                y = run(j, i, st)
                ans = input("    Highest current, and LY flashing / steady / off? ")
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), i + 1, st[0], y, ans])
                f.flush()
            print("\ndone, everything off. Log:", os.path.abspath(LOG))
        finally:
            j.close()


if __name__ == "__main__":
    main()
