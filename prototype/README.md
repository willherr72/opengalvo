# Python prototype

The command-line tool and probe scripts used to bring up the TBK 958M. Kept as
the hardware reference for the desktop app: every quirk the app encodes was
found and verified here.

- `tbk/tbk.py`: CLI (`status`, `orient`, `calibrate`, `frame`, `grid`, `engrave`).
- `tbk/artwork.py`: image tracing (background detect, upscale + blur, contours,
  RDP simplify) and serpentine hatch fill.
- `tbk/probe_*.py`: the experiments, in roughly the order they were run. The
  ones that settled the DPSS firing recipe are `probe_dac.py`, `probe_power.py`
  and `probe_arm.py`; their results are in `logs/`.
- `vendor/CtrlBSL-py/`: CtrlBSL's Python driver (WTFPL) with this machine's
  patches (libusb backend on Windows, echo unlock).

Setup (Windows, board on WinUSB via Zadig):

    python -m venv .venv
    .venv\Scripts\pip install pyusb libusb-package numpy scikit-image pillow matplotlib
    set DBK2JP_BACKEND=libusb
    .venv\Scripts\python tbk\tbk.py status
