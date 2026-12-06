"""Find what sets the pump-diode current. You read the supply current.

Finding so far (probe_hold): only the CO2 code raises supply current, by
~0.1 A, the same at 10 % and 50 % duty -> it looks like an on/off ENABLE for the
pump driver, with the current itself set by something we never send. Prime
suspect: the analog output DA1 (command 0x0207, 12-bit, 0..4095).

Each state keeps marking a 10 mm line 30 mm IN FRONT of centre. While it runs,
TYPE the meter reading (e.g. 2.61) and press Enter: it is logged and the next
state starts. Type q + Enter to stop everything immediately.
Analog steps go LOW to HIGH. If the current jumps by an amp or more, that is
the pump: type q, and tell me the reading.

    python probe_dac.py            # all states
    python probe_dac.py 4 5 6      # just these

Enclosure lid closed / beam blocked, goggles for 808 AND 1064 nm.
"""
import os, sys, csv, time, datetime, msvcrt
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S

FREQ = 30
EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)
LINE = [((-5.0, -30.0), (5.0, -30.0)), ((5.0, -30.0), (-5.0, -30.0))]
LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "out", "dac_log.csv")
CO2, YAG = (0x2200, 0x0100, 8000, EXTRAS), (0x0000, 0x0100, 0, b"")

#  label, (P0, P1, P2, extras), power byte, duty %, DAC word (None = not sent)
STATES = [
    ("IDLE (nothing running)",                    None,  0,    0,  None),
    ("CO2 code, duty 50, byte 0x00",               CO2,   0x00, 50, None),
    ("CO2 code, duty 50, byte 0xFF",               CO2,   0xFF, 50, None),
    ("CO2 code, duty 95, byte 0xCC",               CO2,   0xCC, 95, None),
    ("CO2 code, duty 50, analog    0 (0 %)",       CO2,   0xCC, 50, 0),
    ("CO2 code, duty 50, analog  800 (20 %)",      CO2,   0xCC, 50, 800),
    ("CO2 code, duty 50, analog 1600 (40 %)",      CO2,   0xCC, 50, 1600),
    ("CO2 code, duty 50, analog 2400 (60 %)",      CO2,   0xCC, 50, 2400),
    ("CO2 code, duty 50, analog 3200 (80 %)",      CO2,   0xCC, 50, 3200),
    ("CO2 code, duty 50, analog 4095 (100 %)",     CO2,   0xCC, 50, 4095),
    ("type 0x00 + MO, duty 50, analog 1600",       YAG,   0xCC, 50, 1600),
    ("type 0x00 + MO, duty 50, analog 3200",       YAG,   0xCC, 50, 3200),
    ("type 0x33 (UV code), duty 50, analog 1600",  (0x3300, 0x0100, 8000, EXTRAS), 0xCC, 50, 1600),
    ("type 0x44 (green code), duty 50, analog 1600", (0x4400, 0x0100, 8000, EXTRAS), 0xCC, 50, 1600),
]


def read_typed(buf):
    """Collect typed chars without blocking. Returns the line once Enter is hit."""
    while msvcrt.kbhit():
        ch = msvcrt.getwch()
        if ch in "\r\n":
            print()
            line = "".join(buf).strip()
            buf.clear()
            return line
        if ch == "\b":
            if buf:
                buf.pop()
                print("\b \b", end="", flush=True)
        else:
            buf.append(ch)
            print(ch, end="", flush=True)
    return None


def start(j, st):
    label, hdr, pbyte, duty, dac = st
    p0, p1, p2, extra = hdr
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    sx, sy = j.mm(*LINE[0][0])
    blob = S.cmd(0x0211, p0, p1, p2, 0, 0) + S.set_power_raw(FREQ, pbyte, duty_pct=duty)
    if dac is not None:
        blob += S.cmd(0x0207, dac & 0x0FFF, 0, 0, 0, 0)
    blob += extra + S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, sx, sy, 0, 500)
    j._live = True
    j.b.write_data(blob)


def hold(j, st):
    buf = []
    if st[1] is not None:
        start(j, st)
    try:
        while True:
            line = read_typed(buf)
            if line is not None:
                return line
            if st[1] is None:
                time.sleep(0.05)
            else:
                j.segments_mm(LINE * 3, mm_s=100, delay=0, jump_speed=600, jump_delay=0)  # ~0.6 s
    finally:
        if st[1] is not None:
            j.laser_off()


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
            w.writerow(["when", "state", "setting", "reading"])
        j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
        try:
            for i in idx:
                print(f"\n[{i + 1}] {STATES[i][0]}\n    running - type the meter reading + Enter (q = stop): ",
                      end="", flush=True)
                r = hold(j, STATES[i])
                w.writerow([datetime.datetime.now().isoformat(timespec="seconds"), i + 1, STATES[i][0], r])
                f.flush()
                if r.lower() == "q":
                    print("    stopped.")
                    break
                time.sleep(0.5)
            print("\ndone, everything off. Log:", os.path.abspath(LOG))
        finally:
            j.close()


if __name__ == "__main__":
    main()
