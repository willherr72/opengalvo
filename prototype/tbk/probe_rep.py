"""probe_dac: pump came on in state 2 (CO2 code, byte 0x00, duty 50 -> 4.4 A)
and state 13 (UV code 0x33, byte 0xCC, analog 1600 -> 3.6 A); not with byte
0xFF or 0xCC under the CO2 code. Is the power byte INVERTED (0x00 = full)?
Is it repeatable?

Same controls as probe_dac: type the meter reading + Enter for the next state,
q + Enter stops. Each state marks its own 10 mm line, stepping 3 mm toward you
from 30 mm in front of centre (state 1 = furthest back), so marks can be
matched to states afterwards.

    python probe_rep.py
"""
import os, sys, csv, time, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
import probe_dac as D

D.LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "rep_log.csv")
CO2, UV = D.CO2, (0x3300, 0x0100, 8000, D.EXTRAS)

STATES = [
    ("CO2 code, byte 0x00, duty 50  (state 2 again)",   CO2, 0x00, 50, None),
    ("CO2 code, byte 0xFF, duty 50",                    CO2, 0xFF, 50, None),
    ("CO2 code, byte 0x00, duty 50  (repeat)",          CO2, 0x00, 50, None),
    ("CO2 code, byte 0x40, duty 50",                    CO2, 0x40, 50, None),
    ("CO2 code, byte 0x80, duty 50",                    CO2, 0x80, 50, None),
    ("CO2 code, byte 0xC0, duty 50",                    CO2, 0xC0, 50, None),
    ("CO2 code, byte 0x00, duty 20",                    CO2, 0x00, 20, None),
    ("CO2 code, byte 0x00, duty 80",                    CO2, 0x00, 80, None),
    ("UV code, byte 0xCC, duty 50, analog 1600 (state 13 again)", UV, 0xCC, 50, 1600),
    ("UV code, byte 0xCC, duty 50, no analog",          UV, 0xCC, 50, None),
    ("UV code, byte 0x00, duty 50, no analog",          UV, 0x00, 50, None),
    ("CO2 code, byte 0x00, duty 50  (repeat, end)",     CO2, 0x00, 50, None),
]


def line_for(i):
    y = -30.0 - 3.0 * i
    return [((-5.0, y), (5.0, y)), ((5.0, y), (-5.0, y))]


def main():
    print("Lid closed / beam blocked, goggles for 808 + 1064 nm. Black card under the lines.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")
    os.makedirs(os.path.dirname(D.LOG), exist_ok=True)
    new = not os.path.exists(D.LOG)
    with open(D.LOG, "a", newline="") as f:
        w = csv.writer(f)
        if new:
            w.writerow(["when", "state", "setting", "line_y_mm", "reading"])
        j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
        try:
            for i, st in enumerate(STATES):
                D.LINE = line_for(i)
                print(f"\n[{i + 1}] {st[0]}   (line at y = {D.LINE[0][0][1]:.0f} mm)")
                print("    running - type the meter reading, then Enter (q = stop): ", end="", flush=True)
                r = D.hold(j, st)
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), i + 1, st[0],
                            D.LINE[0][0][1], r])
                f.flush()
                if r.lower() == "q":
                    print("    stopped.")
                    break
                time.sleep(0.5)
            print("\ndone, everything off. Log:", os.path.abspath(D.LOG))
        finally:
            j.close()


if __name__ == "__main__":
    main()
