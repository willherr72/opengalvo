"""Replay the ATSHA204 Read(config) frames and dump every reply."""
import os, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "vendor", "CtrlBSL-py"))
os.environ.setdefault("DBK2JP_BACKEND", "libusb")
from dbk2jp import usb, Board
from dbk2jp.unlock import FRAMES

def send(b, hx, gap):
    b._xfer(usb.EP_CTRL_OUT, bytes.fromhex(hx), timeout_ms=2000)
    time.sleep(gap)
    try:
        r = b.read_status(usb.EP_CTRL_IN, 800)
        return r[2]
    except Exception as e:
        return repr(e)

with Board() as b:
    idx = [int(a) for a in sys.argv[1:]] or list(range(0, 10))
    for i in idx:
        gap, hx = FRAMES[i]
        r = send(b, hx, max(gap, 0.05))
        print(f"{i:3d} > {hx:<40s} < {r.hex(' ') if isinstance(r, bytes) else r}")
