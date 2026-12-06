"""Ask the board's ATSHA204 for MAC(challenge), then feed it back as the host digest."""
import os, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "vendor", "CtrlBSL-py"))
os.environ.setdefault("DBK2JP_BACKEND", "libusb")
from dbk2jp import usb, Board
from dbk2jp.unlock import FRAMES, encrypt_state

MAC_CMD = FRAMES[11][1]     # 0C5C 77 27 08 00 0000 <challenge> <crc>
TOKEN = "0C5C8888"

def send(b, hx, gap=0.08):
    b._xfer(usb.EP_CTRL_OUT, bytes.fromhex(hx), timeout_ms=2000)
    time.sleep(gap)
    try:
        return b.read_status(usb.EP_CTRL_IN, 800)[2]
    except Exception as e:
        return b""

def read_result(b):
    out = b""
    for op in ("0108", "0109", "010A", "010B"):
        r = send(b, op + "00" * 10, 0.02)
        print(f"   {op} < {r.hex(' ')}")
        out += r[2:12]
    return out

with Board() as b:
    print("MAC(challenge):")
    send(b, MAC_CMD, 0.08); send(b, TOKEN, 0.08)
    res = read_result(b)
    print("result bytes:", res.hex(" "))
    off = int(sys.argv[1]) if len(sys.argv) > 1 else 0
    mac = res[off:off + 32]
    print(f"using offset {off}: {mac.hex()}")
    send(b, "0C5D0000" + mac.hex(), 0.10)
    send(b, MAC_CMD, 0.08)
    send(b, TOKEN, 0.10)
    read_result(b)
    print("encstate:", encrypt_state(b, verbose=True))
