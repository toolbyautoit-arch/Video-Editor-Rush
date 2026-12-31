"""Drag a paused 30-fps test timeline from 1 s to 12 s in physical screen pixels.

Keep the calibrated ruler and video uncovered. Do not touch the mouse or keys.
No window is activated, and no setup clicks or keyboard events are injected.
"""

import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import math
from pathlib import Path
import sys
from time import perf_counter, sleep

import display as d

START, END, TOL = 1, 12, 2
LEFTDOWN, LEFTUP = 0x0002, 0x0004


def arguments(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--pid', type=int, required=True)
    p.add_argument('--display', nargs=3, type=int, required=True, metavar=('LEFT', 'CENTER_Y', 'WIDTH'))
    p.add_argument('--ruler', nargs=3, required=True, metavar=('X0', 'PX_PER_SEC', 'Y'))
    p.add_argument('--out', required=True)
    p.add_argument('--passes', type=int, default=3)
    p.add_argument('--duration', type=float, default=2, help='seconds per drag')
    p.add_argument('--timeout-ms', type=float, default=1250)
    p.add_argument('--settle-ms', type=float, default=170)
    p.add_argument('--delay', type=float, default=4, help='seconds to focus the paused editor')
    a = p.parse_args(argv)
    try:
        x, scale, y = a.ruler
        a.ruler = (int(x), float(scale), int(y))
    except ValueError:
        p.error('expected --ruler X0 PX_PER_SEC Y')
    a.seconds = d.FRAMES / d.FPS  # display.target uses the visible time limit
    if not 0 < a.pid <= 0xffffffff or not 10 <= a.display[2] <= 65536:
        p.error('invalid PID or display width')
    if not all(math.isfinite(v) for v in (a.ruler[1], a.duration, a.timeout_ms, a.settle_ms, a.delay)):
        p.error('use finite scale and durations')
    if not 1 <= a.ruler[1] <= 65536 or min(a.duration, a.timeout_ms, a.passes) <= 0 or min(a.settle_ms, a.delay) < 0:
        p.error('invalid scale, pass count or timing')
    if any(abs(v) > 1000000 for v in (*a.display[:2], a.ruler[0], a.ruler[2])):
        p.error('invalid physical screen coordinates')
    return a


class Ruler(d.Desktop):
    def __init__(self, pid):
        super().__init__(pid)
        self.guard()
        self.window = self.foreground()
        self.root = d.bind(self.user, 'GetAncestor', W.HWND, W.HWND, W.UINT)
        self.key_state = d.bind(self.user, 'GetAsyncKeyState', W.SHORT, C.c_int)
        if self.user.GetSystemMetrics(23):  # SM_SWAPBUTTON
            raise RuntimeError('swapped mouse buttons are unsupported')

    def point(self, pos):
        self.guard(pos)
        if self.root(self.at(W.POINT(*pos)), 2) != self.window:  # GA_ROOT
            raise RuntimeError('ruler is not in the original editor window')

    def check(self, pos=None, held=False):
        self.guard()
        if self.foreground() != self.window:
            raise RuntimeError('foreground window changed')
        # Right/middle/X buttons, Shift, Ctrl, Alt, Escape and both Windows keys.
        if any(self.key_state(k) & 0x8000 for k in (2, 4, 5, 6, 16, 17, 18, 27, 91, 92)):
            raise RuntimeError('other button, modifier or Escape pressed')
        if bool(self.key_state(1) & 0x8000) != held:
            raise RuntimeError('unexpected left mouse button state')
        if pos is not None:
            actual = W.POINT()
            d.checked(self.cursor(C.byref(actual)))
            if (actual.x, actual.y) != pos:
                raise RuntimeError('cursor moved unexpectedly or is clipped')
            self.point(pos)

    def button(self, flag):
        event = d.Input()
        event.data.mouse.flags = flag
        if self.send(1, C.byref(event), C.sizeof(event)) != 1:
            raise RuntimeError('SendInput failed; check mouse button state and editor elevation')


def near(frame, target):
    return frame is not None and abs(frame - target) <= TOL


def score(changes, before, start, target, final, latency):
    # Only transitions while held, not the old image, endpoint bands or release samples.
    interior = [f for _, f in changes if start + TOL < f < target - TOL and f != before]
    return dict(before=before, updates=len(interior), unique_frames=len(set(interior)),
                changes_ms_frame=changes, final=final, target=target,
                error_frames=None if final is None else final - target,
                correct=near(final, target), release_ms=latency, timeout=latency is None)


def trial(a, mouse, read, left, right):
    (x0, y), start = left
    (x1, _), target = right
    pos = (x0, y)
    mouse.check()
    for x in range(x0, x1 + 1):
        mouse.point((x, y))
    before = last = d.baseline(read)
    mouse.check()
    d.checked(mouse.move(*pos))
    sleep(0.125)  # let the editor consume the move before button down
    if d.baseline(read) != before:
        raise RuntimeError('preview changed before drag; pause and wait for a stable image')
    changes = []
    polls = invalid = moves = 0
    mouse.check(pos)
    down = False
    try:
        mouse.button(LEFTDOWN)
        down = True
        began = perf_counter()
        # SendInput can return before the async button state catches up.
        while not mouse.key_state(1) & 0x8000 and perf_counter() - began < 0.05:
            mouse.guard()
            sleep(0.001)
        while True:
            mouse.check(pos, held=True)
            fraction = min(1.0, (perf_counter() - began) / a.duration)
            dest = (x0 + int((x1 - x0) * fraction), y)
            if dest != pos:
                mouse.point(dest)
                d.checked(mouse.move(*dest))
                pos = dest
                moves += 1
            frame = read()
            now = perf_counter()
            polls += 1
            if frame is None:
                invalid += 1
            elif frame != last:
                changes.append((d.ms(now - began), frame))
                last = frame
            if fraction == 1.0:
                mouse.check(pos, held=True)
                break
            sleep(0.001)
    finally:
        # Even on focus loss or Ctrl+C, release our own press without moving again.
        if down:
            released = perf_counter()
            mouse.button(LEFTUP)

    # A repeated pass may begin on the previous 12 s frame. Do not credit a
    # frozen preview as a zero-latency hit: first require a non-target image.
    departed = not near(before, target) or any(not near(f, target) for _, f in changes)
    latency = 0.0 if departed and near(frame, target) else None
    deadline = released + a.timeout_ms / 1000
    while latency is None and perf_counter() < deadline:
        frame = read()
        now = perf_counter()
        if now > deadline:
            break
        if frame is not None:
            if not near(frame, target):
                departed = True
            elif departed:
                latency = d.ms(now - released)
                break
        sleep(0.001)
    sleep(a.settle_ms / 1000)
    final = read()
    mouse.check(pos)
    row = score(changes, before, start, target, final, latency)
    row.update(held_ms=d.ms(released - began), moves=moves, polls=polls, invalid=invalid,
               stale_target=not departed)
    return row


def main():
    a = arguments()
    left, right = d.target(a, START), d.target(a, END)
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    rows = []
    data = dict(config=vars(a), fps=d.FPS, tolerance=TOL, start=left, end=right, drag=rows,
                notes='Updates exclude the pre-drag frame and both endpoint bands. '
                      'release_ms is time to a fresh target, zero if already there, null on timeout. '
                      'Correctness uses the settled frame, independently of latency.')
    try:
        print(f'Focus paused PID {a.pid}; starting in {a.delay:g} s. Leave mouse and keys alone.', flush=True)
        sleep(a.delay)
        mouse = Ruler(a.pid)
        with mouse.strip(*a.display) as read:
            for _ in range(a.passes):
                rows.append(trial(a, mouse, read, left, right))
    except (OSError, RuntimeError, ValueError, KeyboardInterrupt) as exc:
        data['error'] = str(exc) or 'interrupted'
        print(data['error'], file=sys.stderr)
    data['summary'] = dict(trials=len(rows), correct=sum(r['correct'] for r in rows),
                           timeouts=sum(r['timeout'] for r in rows), updates=d.stats(rows, 'updates'),
                           unique_frames=d.stats(rows, 'unique_frames'), release_ms=d.stats(rows, 'release_ms'))
    out.write_text(json.dumps(data, indent=2) + '\n', encoding='utf-8')
    print(out)
    return int('error' in data)


if __name__ == '__main__':
    sys.exit(main())
