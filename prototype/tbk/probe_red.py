"""Find how this machine switches on its red guide beam.

Laser power stays at zero and MO/PA stay off throughout, so nothing can emit
except the guide diode. Each variant holds for HOLD seconds with the mirrors
parked at centre, then is switched off. Watch the bed and note the number.

    python probe_red.py            # all variants
    python probe_red.py 3 4        # just these
"""
import os, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "vendor", "CtrlBSL-py"))
os.environ.setdefault("DBK2JP_BACKEND", "libusb")
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S

HOLD = 6


def header(j, p0, p1=0):
    j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
    blob = S.cmd(0x0211, p0, p1, 0, 0, 0)
    blob += S.set_power_raw(30, 0)               # power word 0
    blob += S.cmd(0x0217, 0, 0, 0, 0, 0)         # no tickle
    blob += S.cmd(0x0208, 0, 0, 0, 0, 0)
    blob += S.cmd(0x0241, 2000, 0x8000, 0x8000, 0, 500)   # park at centre
    j.b.write_data(blob)


def wiggle(j, secs):
    """Small +/-1 mm-ish jog so a dot is easier to spot, and you hear it."""
    t0 = time.time(); k = 0
    while time.time() - t0 < secs:
        d = 0x200 if k % 2 else -0x200
        j.jump(0x8000 + d, 0x8000, speed=2000, delay=0)
        k += 1
        time.sleep(0.25)
    j.jump(0x8000, 0x8000)


VARIANTS = {
    1: ("red-light flag 0x22, fiber type (what tbk.py used)", lambda j: header(j, 0x1122)),
    2: ("red-light flag 0x22, CO2 type code (CtrlBSL's verified setting)", lambda j: header(j, 0x2222)),
    3: ("red-light flag 0x22, type code 0", lambda j: header(j, 0x0022)),
    4: ("red-light flag 0x01", lambda j: header(j, 0x1101)),
    5: ("red-light flag 0xFF", lambda j: header(j, 0x11FF)),
    6: ("output port OUT0 high", lambda j: j.out(0, 1)),
    7: ("output port OUT1 high", lambda j: j.out(1, 1)),
    8: ("header with NO red-light flag (inverted-logic check)", lambda j: header(j, 0x1100)),
}


def all_off(j):
    for port in (0, 1):
        try:
            j.out(port, 0)
        except Exception:
            pass
    header(j, 0x1100)


def main():
    which = [int(a) for a in sys.argv[1:]] or list(VARIANTS)
    with Job(FIBER) as j:
        j._live = True                            # make close() run laser_off()
        all_off(j)
        for n in which:
            label, fn = VARIANTS[n]
            print(f"\n[{n}] {label}  -- watch for {HOLD} s ...", flush=True)
            fn(j)
            wiggle(j, HOLD)
            all_off(j)
            time.sleep(1.5)
        print("\ndone, everything off.")


if __name__ == "__main__":
    main()
