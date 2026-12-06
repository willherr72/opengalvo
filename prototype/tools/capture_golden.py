"""Capture golden wire bytes from the proven Python prototype.

Usage (from prototype/): python tools/capture_golden.py <out_dir>
Line format: `ep2 <HEX>` (EP 0x02 batch, one line per write_data) or
`ep6 <HEX>` (EP 0x06 command frame), uppercase hex, in send order.
"""
import os, sys, time
os.environ.setdefault("DBK2JP_BACKEND", "libusb")
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "tbk"))
sys.path.insert(0, os.path.join(HERE, "..", "vendor", "CtrlBSL-py"))
import tbk                                   # noqa: E402
import dbk2jp.job as jobmod                  # noqa: E402
from dbk2jp import Job, FIBER                # noqa: E402

tbk.time.sleep = lambda *_a, **_k: None
jobmod.time.sleep = lambda *_a, **_k: None


class Fake:
    def __init__(self, log):
        self.log = log

    def write_data(self, blob):
        self.log.append("ep2 " + bytes(blob).hex().upper())

    def __getattr__(self, name):
        return lambda *a, **k: None


def fresh(cfg):
    log = []
    j = Job(FIBER, board=Fake(log), unlock_now=False, field=tbk.field_from(cfg))

    def rec(c, t=1200, retries=3):
        log.append("ep6 " + bytes(c).hex().upper())
        return None
    j._cmd = rec
    return j, log


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    cfg = tbk.load_cfg()
    P = (0.0, 0.0)
    scenarios = {
        "arm_cc": lambda j: tbk.arm_pump(j, 0xCC, P),
        "arm_00": lambda j: tbk.arm_pump(j, 0, P),
        "pump_header": lambda j: tbk.pump_header(j, 30, P),
        "red_on": lambda j: tbk.red_light(j, True),
        "red_off": lambda j: tbk.red_light(j, False),
        "laser_off": lambda j: j.laser_off(),
    }
    for name, fn in scenarios.items():
        j, log = fresh(cfg)
        fn(j)
        j._live = False
        with open(os.path.join(out, name + ".golden"), "w", newline="\n") as f:
            f.write("\n".join(log) + "\n")
        print(name, len(log), "writes")


main()
