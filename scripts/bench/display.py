"""Measure an already open, paused 20 s / 30 fps editor timeline on Windows.

Use physical screen pixels, excluding letter/pillarboxing. The center scanline
must contain ten full-width black/white cells encoding frame 0..599, LSB left.
Focus the editor during --delay; keep the video and ruler exposed and stationary.
No window is activated automatically. A focus change aborts further input.
"""

import argparse
import ctypes as C
from ctypes import wintypes as W
from contextlib import contextmanager, ExitStack
import json
import math
from pathlib import Path
from statistics import median
import struct
import sys
from time import perf_counter, sleep

FPS, FRAMES = 30, 600
SPACE, RIGHT = 0x20, 0x27


def arguments():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.ArgumentDefaultsHelpFormatter)
    p.add_argument('--pid', type=int, required=True, help='foreground editor process ID')
    p.add_argument('--display', nargs=3, type=int, required=True, metavar=('LEFT', 'CENTER_Y', 'WIDTH'))
    p.add_argument('--ruler', nargs=3, required=True, metavar=('X0', 'PX_PER_SEC', 'Y'))
    p.add_argument('--out', '--output', required=True, help='JSON file')
    p.add_argument('--seconds', type=float, default=12, help='seek within the first N visible seconds')
    p.add_argument('--seeks', type=int, default=12, help='number of unique ruler clicks; 0 skips')
    p.add_argument('--plays', type=int, default=3, help='Space/play/pause trials; 0 skips')
    p.add_argument('--steps', type=int, default=10, help='Right-arrow trials; 0 skips')
    p.add_argument('--start', type=float, help='optional seek in seconds before each play; steps run first from the current frame')
    p.add_argument('--play-seconds', type=float, default=2, help='observation window from Space')
    p.add_argument('--tolerance', type=int, default=2, help='seek tolerance in frames (Right always requires +1)')
    p.add_argument('--timeout-ms', type=float, default=1500, help='seek/step target deadline')
    p.add_argument('--settle-ms', type=float, default=150, help='wait after seek, step or pause before final reading')
    p.add_argument('--poll-ms', type=float, default=1, help='sleep between screen reads; 0 polls continuously')
    p.add_argument('--delay', type=float, default=4, help='seconds to manually focus the editor')
    a = p.parse_args()
    try:
        x0, scale, y = a.ruler
        a.ruler = (int(x0), float(scale), int(y))
    except ValueError:
        p.error('--ruler requires integer X0, numeric PX_PER_SEC and integer Y')
    if not all(math.isfinite(v) for v in [*vars(a).values(), a.ruler[1]] if isinstance(v, float)):
        p.error('numeric arguments must be finite')
    if not 0 < a.pid <= 0xffffffff or a.display[2] < 10 or a.ruler[1] <= 0:
        p.error('expected a valid PID, display width >= 10 and positive pixels/sec')
    if not 0 < a.seconds <= 20 or not 0 < a.play_seconds < 20:
        p.error('require 0 < seconds <= 20 and 0 < play-seconds < 20')
    if a.start is not None and not 0 <= a.start < a.seconds:
        p.error('--start must lie within the visible seek range')
    if min(a.seeks, a.steps, a.plays, a.tolerance, a.delay, a.poll_ms, a.settle_ms) < 0 or a.timeout_ms <= 0:
        p.error('counts, tolerance and delays must be nonnegative; timeout must be positive')
    if not (a.seeks or a.steps or a.plays) or a.seeks > FRAMES:
        p.error('enable at least one test; at most 600 seeks')
    return a


def bind(dll, name, result, *params):
    fn = getattr(dll, name)
    fn.restype, fn.argtypes = result, params
    return fn


class Mouse(C.Structure):
    _fields_ = [('dx', W.LONG), ('dy', W.LONG), ('data', W.DWORD), ('flags', W.DWORD),
                ('time', W.DWORD), ('extra', C.c_size_t)]


class Key(C.Structure):
    _fields_ = [('vk', W.WORD), ('scan', W.WORD), ('flags', W.DWORD),
                ('time', W.DWORD), ('extra', C.c_size_t)]


class Payload(C.Union):
    _fields_ = [('mouse', Mouse), ('key', Key)]


class Input(C.Structure):
    _fields_ = [('kind', W.DWORD), ('data', Payload)]


def checked(value):
    if not value:
        raise C.WinError(C.get_last_error())
    return value


class Desktop:
    def __init__(self, pid):
        self.pid = pid
        u = C.WinDLL('user32', use_last_error=True)
        if not u.SetProcessDPIAware() and not u.IsProcessDPIAware():
            raise RuntimeError('cannot enable physical screen coordinates')
        self.user = u
        self.foreground = bind(u, 'GetForegroundWindow', W.HWND)
        self.owner = bind(u, 'GetWindowThreadProcessId', W.DWORD, W.HWND, C.POINTER(W.DWORD))
        self.at = bind(u, 'WindowFromPoint', W.HWND, W.POINT)
        self.move = bind(u, 'SetCursorPos', W.BOOL, C.c_int, C.c_int)
        self.cursor = bind(u, 'GetCursorPos', W.BOOL, C.POINTER(W.POINT))
        self.send = bind(u, 'SendInput', W.UINT, W.UINT, C.POINTER(Input), C.c_int)

    def guard(self, point=None):
        hwnd = self.foreground() if point is None else self.at(W.POINT(*point))
        pid = W.DWORD()
        if hwnd:
            self.owner(hwnd, C.byref(pid))
        if pid.value != self.pid:
            where = 'foreground' if point is None else f'point {point}'
            raise RuntimeError(f'{where} belongs to PID {pid.value}, expected {self.pid}; input stopped')

    def act(self, action):
        # Submit down/up in one batch; latency starts at input injection, not cursor travel.
        events = (Input * 2)()
        self.guard()
        if isinstance(action, tuple):
            self.guard(action)
            checked(self.move(*action))
            # Give winit time to process the cursor move before the timed click.
            sleep(0.125)
            pos = W.POINT()
            checked(self.cursor(C.byref(pos)))
            if (pos.x, pos.y) != action:
                raise RuntimeError('cursor did not reach the ruler')
            self.guard(action)
            events[0].data.mouse.flags = 2  # LEFTDOWN
            events[1].data.mouse.flags = 4  # LEFTUP
        else:
            for i, event in enumerate(events):
                event.kind = 1  # INPUT_KEYBOARD
                event.data.key.vk = action
                event.data.key.flags = (1 if action == RIGHT else 0) | (2 if i else 0)
        self.guard()
        start = perf_counter()
        if self.send(2, events, C.sizeof(Input)) != 2:
            raise RuntimeError('SendInput failed; check editor elevation and desktop access')
        return start

    @contextmanager
    def strip(self, left, y, width):
        # Reuse one 32-bit, one-row DIB. All ten cells come from the same BitBlt.
        g = C.WinDLL('gdi32', use_last_error=True)
        H, I = W.HANDLE, C.c_int
        blit = bind(g, 'BitBlt', W.BOOL, H, I, I, I, I, H, I, I, W.DWORD)
        flush = bind(g, 'GdiFlush', W.BOOL)
        select = bind(g, 'SelectObject', H, H, H)
        make_dib = bind(g, 'CreateDIBSection', H, H, H, W.UINT, C.POINTER(H), H, W.DWORD)
        offsets = [(2 * bit + 1) * width // 20 for bit in range(10)]
        self.guard()
        for x in offsets:
            self.guard((left + x, y))
        with ExitStack() as stack:
            screen = checked(bind(self.user, 'GetDC', H, H)(None))
            stack.callback(bind(self.user, 'ReleaseDC', I, H, H), None, screen)
            dc = checked(bind(g, 'CreateCompatibleDC', H, H)(screen))
            stack.callback(bind(g, 'DeleteDC', W.BOOL, H), dc)
            # BITMAPINFOHEADER: size, width, height, planes, bpp, BI_RGB and zeros.
            header = C.create_string_buffer(struct.pack('<IiiHH24x', 40, width, -1, 1, 32))
            bits = H()
            dib = checked(make_dib(screen, header, 0, C.byref(bits), None, 0))
            stack.callback(bind(g, 'DeleteObject', W.BOOL, H), dib)
            stack.callback(select, dc, checked(select(dc, dib)))
            pixels = (W.DWORD * width).from_address(bits.value)

            def read():
                self.guard()
                checked(blit(dc, 0, 0, width, 1, screen, left, y, 0x00CC0020))  # SRCCOPY
                checked(flush())
                # Green is sufficient for achromatic cells in BGRX.
                frame = sum(1 << bit for bit, x in enumerate(offsets) if pixels[x] & 0x8000)
                return frame if frame < FRAMES else None

            yield read


def target(a, seconds):
    x0, scale, y = a.ruler
    dx = round(seconds * scale)
    frame = round(dx / scale * FPS)  # account for physical-pixel quantization
    if not 0 <= frame < FRAMES or dx / scale >= a.seconds:
        raise ValueError('ruler point rounded outside the requested range; increase timeline zoom')
    return (x0 + dx, y), frame


def seek_points(a):
    points = [target(a, (i + 0.5) * a.seconds / a.seeks) for i in range(a.seeks)]
    if any(b[1] - x[1] <= 2 * a.tolerance for x, b in zip(points, points[1:])):
        raise ValueError('overlapping seek targets; increase --seconds or zoom, or reduce --seeks')
    # Alternate between halves rather than measuring sequential playback-like seeks.
    mid = len(points) // 2
    order = []
    for i in range(mid):
        order.extend((points[mid + i], points[i]))
    if len(points) % 2:
        order.append(points[-1])
    return order


def baseline(read):
    frame = read()
    if frame is None:
        raise RuntimeError('invalid frame code; check display coordinates and visibility')
    return frame


def ms(seconds):
    return round(seconds * 1000, 3)


def measure(a, desktop, read, before, action, expected, tol):
    first = hit = first_frame = None
    start = desktop.act(action)
    deadline = start + a.timeout_ms / 1000
    while perf_counter() < deadline:
        frame = read()
        now = perf_counter()
        if now > deadline:
            break
        if frame is not None and frame != before:
            if first is None:
                first, first_frame = ms(now - start), frame
            if abs(frame - expected) <= tol:
                hit = ms(now - start)
                break
        if a.poll_ms:
            sleep(a.poll_ms / 1000)
    sleep(a.settle_ms / 1000)
    final = read()
    return dict(before=before, target=expected, first_frame=first_frame, change_ms=first,
                target_ms=hit, timeout=hit is None, final=final,
                error_frames=None if final is None else final - expected,
                correct=final is not None and abs(final - expected) <= tol)


def play(a, desktop, read):
    before = last = baseline(read)
    if before + math.ceil(a.play_seconds * FPS) >= FRAMES:
        raise ValueError('not enough video left; use --start to reset before playback')
    changes = []
    drops = backwards = polls = invalid = 0
    start = desktop.act(SPACE)
    end = start + a.play_seconds
    try:
        while perf_counter() < end:
            frame = read()
            now = perf_counter()
            if now > end:
                break
            polls += 1
            if frame is None:
                invalid += 1
            elif frame != last:
                changes.append([ms(now - start), frame])
                drops += max(0, frame - last - 1)
                backwards += int(frame < last)
                last = frame
            if a.poll_ms:
                sleep(min(a.poll_ms / 1000, max(0, end - perf_counter())))
    finally:
        # Space toggles playback. Without a visible start a second Space could start it.
        pause = desktop.act(SPACE) if changes else None
    if pause is not None:
        sleep(a.settle_ms / 1000)
    return dict(before=before, first_frame_ms=changes[0][0] if changes else None,
                timeout=not changes, updates=len(changes), drops=drops, backwards=backwards,
                visible_fps=round(len(changes) / a.play_seconds, 3), polls=polls, invalid=invalid,
                pause_ms=ms(pause - start) if pause is not None else None,
                paused_frame=read() if pause is not None else None, changes_ms_frame=changes)


def stats(rows, key):
    values = sorted(r[key] for r in rows if r[key] is not None)
    return dict(n=len(values), median=median(values) if values else None,
                p95=values[math.ceil(0.95 * len(values)) - 1] if values else None)


def summarize(data):
    summary = {}
    for name in ('seek', 'step', 'play'):
        rows = data[name]
        result = dict(trials=len(rows), timeouts=sum(r['timeout'] for r in rows))
        if name == 'play':
            keys = ('first_frame_ms', 'updates', 'drops', 'visible_fps')
        else:
            keys = ('change_ms', 'target_ms')
            result['correct'] = sum(r['correct'] for r in rows)
            result['change_timeouts'] = sum(r['change_ms'] is None for r in rows)
        result.update({k: stats(rows, k) for k in keys})
        summary[name] = result
    return summary


def run(a, data):
    points = seek_points(a)
    desktop = Desktop(a.pid)
    print(f'Focus PID {a.pid} with playback paused. Starting in {a.delay:g} s.', flush=True)
    sleep(a.delay)
    with desktop.strip(*a.display) as read:
        data['initial_frame'] = baseline(read)
        for point, _ in points:
            desktop.guard(point)
        while points:
            before = baseline(read)
            # Avoid treating the initial frame (or a failed previous seek) as a hit.
            i = next((i for i, (_, f) in enumerate(points) if abs(f - before) > a.tolerance), 0)
            point, frame = points.pop(i)
            row = measure(a, desktop, read, before, point, frame, a.tolerance)
            data['seek'].append(dict(point=point, **row))

        # Step relative to the displayed frame before any playback setup seek.
        for _ in range(a.steps):
            before = baseline(read)
            if before + 1 >= FRAMES:
                raise ValueError('cannot step past end of video; start earlier or reduce --steps')
            data['step'].append(measure(a, desktop, read, before, RIGHT, before + 1, 0))

        reset = target(a, a.start) if a.plays and a.start is not None else None
        for _ in range(a.plays):
            if reset:
                point, frame = reset
                before = baseline(read)
                if abs(before - frame) > a.tolerance:
                    row = measure(a, desktop, read, before, point, frame, a.tolerance)
                    data['setup'].append(dict(point=point, **row))
                    if not row['correct']:
                        raise RuntimeError('setup seek failed; check ruler calibration or omit --start')

            trial = play(a, desktop, read)
            data['play'].append(trial)
            if trial['timeout']:
                data['play_stopped'] = 'No visible start; playback state unknown, no pause or retry sent.'
                break


def main():
    a = arguments()
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    data = dict(config=vars(a), fps=FPS, frames=FRAMES, seek=[], setup=[], play=[], step=[],
                notes='Nearest-rank p95; null latencies excluded. Drops are gaps between observed frame IDs, including possible polling misses. Correct means settled within tolerance; timeout means no changed target by deadline.')
    try:
        run(a, data)
    except (OSError, RuntimeError, ValueError, KeyboardInterrupt) as exc:
        data['error'] = str(exc) or 'interrupted'
        print(data['error'], file=sys.stderr)
    data['summary'] = summarize(data)
    out.write_text(json.dumps(data, indent=2) + '\n', encoding='utf-8')
    print(out)
    return int('error' in data)


if __name__ == '__main__':
    sys.exit(main())
