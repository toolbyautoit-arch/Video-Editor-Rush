"""Time S -> visible split and Ctrl+Z -> restored clip (Windows, stdlib only).

Select an unlocked clip, pause mid-clip, and keep the editor foreground and
unobstructed. Use physical screen pixels. Put a short horizontal strip inside
that clip row across the new trim handles, below the ruler/timecode. Omit the
playhead by positioning the strip beside it or masking its columns, e.g.:

  edit.py --pid 1234 --x 980 --y 755 --width 40 --height 14 --exclude-x 998 4 --threshold 12 --cycles 10 --out edit.json

For independent frame steps add --keys RIGHT LEFT and choose a changing ROI.
A timeout or focus loss stops the run; inspect the edit before retrying.
"""

import argparse
import ctypes as C
import json
import struct
import sys
import time
from contextlib import ExitStack, contextmanager
from ctypes import wintypes as W


class Keyboard(C.Structure):
    _fields_ = [('vk', W.WORD), ('scan', W.WORD), ('flags', W.DWORD),
                ('time', W.DWORD), ('extra', C.c_size_t)]


class Mouse(C.Structure):
    _fields_ = [('dx', W.LONG), ('dy', W.LONG), ('data', W.DWORD),
                ('flags', W.DWORD), ('time', W.DWORD), ('extra', C.c_size_t)]


class InputData(C.Union):
    _fields_ = [('keyboard', Keyboard), ('mouse', Mouse)]


class Input(C.Structure):
    _fields_ = [('type', W.DWORD), ('data', InputData)]


def bind(lib, name, result, *args):
    fn = getattr(lib, name)
    fn.argtypes, fn.restype = args, result
    return fn


user = C.WinDLL('user32', use_last_error=True)
gdi = C.WinDLL('gdi32', use_last_error=True)
ptr, integer = C.c_void_p, C.c_int
set_dpi = bind(user, 'SetThreadDpiAwarenessContext', ptr, ptr)
foreground = bind(user, 'GetForegroundWindow', W.HWND)
window_pid = bind(user, 'GetWindowThreadProcessId', W.DWORD, W.HWND, C.POINTER(W.DWORD))
window_rect = bind(user, 'GetWindowRect', W.BOOL, W.HWND, C.POINTER(W.RECT))
window_at = bind(user, 'WindowFromPoint', W.HWND, W.POINT)
root_window = bind(user, 'GetAncestor', W.HWND, W.HWND, W.UINT)
set_cursor = bind(user, 'SetCursorPos', W.BOOL, integer, integer)
get_cursor = bind(user, 'GetCursorPos', W.BOOL, C.POINTER(W.POINT))
map_key = bind(user, 'MapVirtualKeyW', W.UINT, W.UINT, W.UINT)
key_state = bind(user, 'GetAsyncKeyState', W.SHORT, integer)
send = bind(user, 'SendInput', W.UINT, W.UINT, C.POINTER(Input), integer)
get_dc = bind(user, 'GetDC', W.HDC, W.HWND)
release_dc = bind(user, 'ReleaseDC', integer, W.HWND, W.HDC)
create_dc = bind(gdi, 'CreateCompatibleDC', W.HDC, W.HDC)
delete_dc = bind(gdi, 'DeleteDC', W.BOOL, W.HDC)
create_dib = bind(gdi, 'CreateDIBSection', ptr, W.HDC, ptr, W.UINT, C.POINTER(ptr), ptr, W.DWORD)
select = bind(gdi, 'SelectObject', ptr, W.HDC, ptr)
delete = bind(gdi, 'DeleteObject', W.BOOL, ptr)
blit = bind(gdi, 'BitBlt', W.BOOL, W.HDC, integer, integer, integer, integer,
            W.HDC, integer, integer, W.DWORD)
flush = bind(gdi, 'GdiFlush', W.BOOL)


def checked(value):
    if not value:
        raise C.WinError(C.get_last_error())
    return value


def guard(pid, hwnd):
    active = foreground()
    owner = W.DWORD()
    if active:
        window_pid(active, C.byref(owner))
    if owner.value != pid or active != hwnd:
        raise RuntimeError(f'foreground changed or wrong PID: expected {pid}, got {owner.value}')


@contextmanager
def screen(args, check):
    w, h = args.width, args.height
    # Top-down 32-bit BI_RGB: one DWORD per pixel, with no row padding.
    header = struct.pack('<IiiHHIIiiII', 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    bits = ptr()
    with ExitStack() as cleanup:
        src = checked(get_dc(None))
        cleanup.callback(release_dc, None, src)
        dst = checked(create_dc(src))
        cleanup.callback(delete_dc, dst)
        bmp = checked(create_dib(src, header, 0, C.byref(bits), None, 0))
        cleanup.callback(delete, bmp)
        previous = checked(select(dst, bmp))
        cleanup.callback(select, dst, previous)

        def capture():
            check()
            checked(blit(dst, 0, 0, w, h, src, args.x, args.y, 0x00CC0020))  # SRCCOPY
            checked(flush())
            observed = time.perf_counter_ns()
            check()
            return memoryview(C.string_at(bits, 4 * w * h)).cast('I'), observed

        yield capture


ARROWS = {'LEFT': 0x25, 'RIGHT': 0x27}
CTRL = 0x11


def prepare(clicks, hwnd, rect, check):
    def move(x, y):
        check()
        if root_window(window_at(W.POINT(x, y)), 2) != hwnd:  # GA_ROOT
            raise RuntimeError('target point is outside the editor or obscured')
        checked(set_cursor(x, y))

    pair = (Input * 2)(Input(0, InputData(mouse=Mouse(flags=2))),
                       Input(0, InputData(mouse=Mouse(flags=4))))
    time.sleep(1.0)
    for x, y in clicks:
        move(x, y)
        time.sleep(0.1)
        pos = W.POINT()
        checked(get_cursor(C.byref(pos)))
        if (pos.x, pos.y) != (x, y) or root_window(window_at(pos), 2) != hwnd:
            raise RuntimeError('click point changed or obscured')
        if any(key_state(k) & 0x8000 for k in (1, 2, CTRL, 0x10, 0x12, 0x5B, 0x5C)):
            raise RuntimeError('release mouse buttons and modifiers before preparation')
        check()
        sent = send(2, pair, C.sizeof(Input))
        if sent == 1:
            check()
            checked(send(1, C.byref(pair[1]), C.sizeof(Input)))
        if sent != 2:
            raise RuntimeError('could not send preparation click')
        time.sleep(0.15)
    # Park over the monitor, away from the timeline and its hover effects.
    move((rect.left + rect.right) // 2, (rect.top + rect.bottom) // 2)
    time.sleep(0.6)
    check()


def event(vk, up=False):
    flags = (1 if vk in ARROWS.values() else 0) | (2 if up else 0)
    return Input(1, InputData(keyboard=Keyboard(vk, map_key(vk, 0), flags)))


@contextmanager
def press(key, check):
    undo = key == 'CTRL+Z'
    vk = ord('Z') if undo else ARROWS.get(key, ord('S'))
    events = [event(vk), event(vk, up=True)]
    if undo:
        events.insert(0, event(CTRL))
    batch = (Input * len(events))(*events)
    if any(key_state(k) & 0x8000 for k in (CTRL, 0x10, 0x12, 0x5B, 0x5C, vk)):
        raise RuntimeError('release modifiers and benchmark keys before measuring')
    check()
    start = time.perf_counter_ns()
    sent = send(len(batch), batch, C.sizeof(Input))
    try:
        if sent != len(batch):
            raise RuntimeError(f'SendInput injected {sent}/{len(batch)} events')
        yield start
    finally:
        # egui reads the current Ctrl state during redraw. Release only our own
        # held keys on a partial injection or timeout, while still foreground.
        if sent == len(batch) - 1:
            check()
            checked(send(1, C.byref(event(vk, up=True)), C.sizeof(Input)))
        if undo and sent:
            check()
            checked(send(1, C.byref(event(CTRL, up=True)), C.sizeof(Input)))


def run(args, samples):
    checked(set_dpi(-4))  # PER_MONITOR_AWARE_V2
    hwnd = foreground()

    def check():
        guard(args.pid, hwnd)

    check()
    rect = W.RECT()
    checked(window_rect(hwnd, C.byref(rect)))
    if not (rect.left <= args.x and args.x + args.width <= rect.right and
            rect.top <= args.y and args.y + args.height <= rect.bottom):
        raise ValueError('ROI must be inside the foreground editor window')
    left, width = args.exclude_x
    pixels = [i for i in range(args.width * args.height)
              if not left <= args.x + i % args.width < left + width]
    if len(pixels) < args.threshold:
        raise ValueError('threshold exceeds unmasked ROI pixel count')

    if args.click:
        prepare(args.click, hwnd, rect, check)

    def changed(a, b):
        return sum(((a[i] ^ b[i]) & 0xffffff) != 0 for i in pixels)

    with screen(args, check) as capture:
        for cycle in range(1, args.cycles + 1):
            for key in args.keys or ('S', 'CTRL+Z'):
                # Reject motion before sending a key, especially a blind undo.
                first, _ = capture()
                until = time.perf_counter() + args.settle_ms / 1000
                while time.perf_counter() < until:
                    check()
                    time.sleep(0.005)
                before, _ = capture()
                if changed(first, before) >= args.threshold:
                    raise RuntimeError('unstable ROI; adjust position, mask or threshold')
                undo = key == 'CTRL+Z'
                if not undo:
                    baseline = before
                elif changed(baseline, before) < args.threshold:
                    raise RuntimeError('split did not persist; refusing to undo')

                if undo:
                    samples[-1]['settled_pixels'] = changed(baseline, before)
                sample = dict(cycle=cycle, key=key, latency_ms=None, polls=0)
                samples.append(sample)
                with press(key, check) as start:
                    while True:
                        current, observed = capture()
                        elapsed = (observed - start) / 1_000_000
                        count = changed(before, current)
                        residual = changed(baseline, current) if undo else count
                        sample['polls'] += 1
                        sample.update(elapsed_ms=elapsed, changed_pixels=count,
                                      baseline_diff_pixels=residual)
                        if elapsed > args.timeout_ms:
                            raise TimeoutError(f'cycle {cycle} {key}: no qualifying change in time')
                        if count >= args.threshold and (not undo or residual < args.threshold):
                            sample['latency_ms'] = elapsed
                            break
                check()
                if undo:
                    time.sleep(args.settle_ms / 1000)
                    restored, _ = capture()
                    sample['settled_pixels'] = changed(baseline, restored)
                    if sample['settled_pixels'] >= args.threshold:
                        raise RuntimeError('undo did not persist; stopping')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ('pid', 'x', 'y', 'width', 'height'):
        parser.add_argument('--' + name, type=int, required=True)
    parser.add_argument('--exclude-x', nargs=2, type=int, metavar=('X', 'WIDTH'), default=(0, 0),
                        help='ignore this vertical band in absolute screen pixels')
    parser.add_argument('--threshold', type=int, default=12, help='minimum changed RGB pixel count')
    parser.add_argument('--cycles', type=int, default=10)
    parser.add_argument('--timeout-ms', type=int, default=2000)
    parser.add_argument('--settle-ms', type=int, default=100)
    parser.add_argument('--click', nargs=2, type=int, action='append', metavar=('X', 'Y'),
                        help='click editor at screen X Y before timing (repeatable), then park pointer')
    parser.add_argument('--keys', type=str.upper, choices=ARROWS, nargs='+',
                        help='repeat these individual steps instead of split/undo')
    parser.add_argument('--out', '--output', required=True, help='raw JSON results path')
    args = parser.parse_args()
    if min(args.pid, args.width, args.height, args.cycles, args.timeout_ms, args.threshold) <= 0:
        parser.error('PID, dimensions, cycles, timeout and threshold must be positive')
    if args.exclude_x[1] < 0 or args.settle_ms < 0:
        parser.error('mask width and settle time must be nonnegative')

    report = dict(config=vars(args), samples=[], error=None)
    with open(args.out, 'w', encoding='utf-8') as output:
        try:
            run(args, report['samples'])
        except (OSError, RuntimeError, ValueError, KeyboardInterrupt) as exc:
            report['error'] = str(exc) or type(exc).__name__
            print(report['error'], file=sys.stderr)
        finally:
            json.dump(report, output, indent=2)
    return int(report['error'] is not None)


if __name__ == '__main__':
    sys.exit(main())
