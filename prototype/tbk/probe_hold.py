"""Hold one controller state at a time, for probing with a scope / meter.

Each state keeps marking a 10 mm line back and forth (so the laser outputs
stay active) until you press Enter, then everything is switched off and the
next state is announced. Measure, note, press Enter.

    python probe_hold.py            # all states
    python probe_hold.py 2 4        # just these

Line sits 30 mm in FRONT of centre. Put black-marker card there, enclosure
lid closed / beam blocked, 1064 nm goggles on while the case is open.
"""
import os, sys, time, msvcrt
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S

FREQ = 30
EXTRAS = S.cmd(0x0212, 0, 0, 0xFFFF, 0xFFFF, 0) + S.cmd(0x0213, 0, 0, 0x00FF, 0, 0)
LINE = [((-5.0, -30.0), (5.0, -30.0)), ((5.0, -30.0), (-5.0, -30.0))]

#  label, 0x0211 P0, P1, P2, extras, power byte, duty %, OUT1
STATES = [
    ("IDLE: board open, no job running",                None,   0,      0,    b"",     0,    0,  False),
    ("FIBER code + MO, power byte 0xFF, duty 50",       0x1100, 0x0100, 0,    b"",     0xFF, 50, False),
    ("FIBER code + MO, power byte 0x00, duty 50",       0x1100, 0x0100, 0,    b"",     0x00, 50, False),
    ("CO2 code, byte 0xCC, duty 10",                    0x2200, 0x0100, 8000, EXTRAS,  0xCC, 10, False),
    ("CO2 code, byte 0xCC, duty 50",                    0x2200, 0x0100, 8000, EXTRAS,  0xCC, 50, False),
    ("type 0x00 (YAG guess) + MO, byte 0xFF, duty 50",  0x0000, 0x0100, 0,    b"",     0xFF, 50, False),
    ("FIBER code + MO, byte 0xFF, duty 50, OUT1 high",  0x1100, 0x0100, 0,    b"",     0xFF, 50, True),
]


def enter_pressed():
    hit = False
    while msvcrt.kbhit():
        if msvcrt.getwch() in "\r\n":
            hit = True
    return hit


def hold(j, st):
    label, p0, p1, p2, extra, pbyte, duty, out1 = st
    if p0 is None:
        while not enter_pressed():
            time.sleep(0.05)
        return
    if out1:
        j.out(1, 1)
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    sx, sy = j.mm(*LINE[0][0])
    blob = S.cmd(0x0211, p0, p1, p2, 0, 0) + S.set_power_raw(FREQ, pbyte, duty_pct=duty)
    blob += extra + S.cmd(0x0217, 0, 0, 0, 0, 0) + S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 500, sx, sy, 0, 500)
    j._live = True
    j.b.write_data(blob)
    try:
        while not enter_pressed():
            j.segments_mm(LINE * 10, mm_s=100, delay=0, jump_speed=600, jump_delay=0)  # ~2 s
    finally:
        j.laser_off()
        if out1:
            j.out(1, 0)


def main():
    idx = [int(a) - 1 for a in sys.argv[1:] if a.isdigit()] or list(range(len(STATES)))
    print("Enclosure lid closed / beam blocked, goggles on.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")
    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    try:
        for i in idx:
            print(f"\n[{i + 1}] {STATES[i][0]}\n    holding - measure now, press Enter for the next state", flush=True)
            hold(j, STATES[i])
            print("    off.")
            time.sleep(0.5)
        print("\ndone, everything off.")
    finally:
        j.close()


if __name__ == "__main__":
    main()
