"""Hold the pump enable ON, unbroken, for a long time, so you can probe the
laser driver with a meter while it is asking for current.

Same setting that turned the pump on (6.6 A) once: CO2 code, byte 0x00,
duty 50, continuous mark of a 10 mm line (x +40..+50 mm, 50 mm in front of
centre). LY should be solid the whole time.

    python probe_long.py            # 60 s
    python probe_long.py 180        # 3 minutes
Ctrl+C stops early (laser is switched off on the way out).
Lid closed / beam blocked, goggles for 808 + 1064 nm.
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbk
from dbk2jp import Job, FIBER
from dbk2jp import protocol as S
import probe_cont as C

CHUNK = 40                        # vectors per write, 40 x 50 ms = 2 s


def main():
    secs = float(sys.argv[1]) if len(sys.argv) > 1 else 60.0
    print("Lid closed / beam blocked, goggles for 808 + 1064 nm.")
    if input("Type FIRE to start: ").strip() != "FIRE":
        raise SystemExit("cancelled")
    j = Job(FIBER, field=tbk.field_from(tbk.load_cfg()))
    try:
        a, b = j.mm(40.0, -50.0), j.mm(50.0, -50.0)
        j._cmd(S.cmd(0x0106)); j._cmd(S.cmd(0x0105)); j._cmd(S.cmd(0x0104))
        blob = S.cmd(0x0211, 0x2200, 0x0100, 8000, 0, 0) + S.set_power_raw(30, 0x00, duty_pct=50)
        blob += C.EXTRAS + C.TICK_OFF + S.cmd(0x0208, 0, 0, 0, 0, 0)
        blob += S.cmd(0x0241, 500, a[0], a[1], 0, 500)
        j._live = True
        k, t0 = 0, time.time()
        chunk_s = CHUNK * C.VEC_US * 1e-6
        queued_until = t0                       # when the queued vectors run out
        while time.time() - t0 < secs:
            # keep ~1 chunk queued ahead so the gate never drops between writes
            if queued_until - time.time() < chunk_s:
                for _ in range(CHUNK):
                    x, y = b if k % 2 == 0 else a
                    blob += S.cmd(0x0243, C.VEC_US, x, y, 0, 0)
                    k += 1
                j.b.write_data(blob)
                blob = b""
                queued_until = max(queued_until, time.time()) + chunk_s
            print(f"\r    enable ON, {secs - (time.time() - t0):5.1f} s left (Ctrl+C stops) ",
                  end="", flush=True)
            time.sleep(0.1)
        print()
    except KeyboardInterrupt:
        print("\n    stopped.")
    finally:
        j.laser_off()
        j.close()
        print("    laser off.")


if __name__ == "__main__":
    main()
