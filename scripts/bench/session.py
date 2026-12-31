"""Capture the editor, optionally run PID-guarded measurements, then close it."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import subprocess
import sys
import time

from PIL import Image, ImageGrab
import win32api as api
import win32con as vk
import win32gui as gui

import launch
from bench_paths import HERE, ROOT

BENCH = Path(__file__).resolve().parent


def commands(script):
    """Parse Windows quoting without invoking a shell or splitting backslashes."""
    if not script:
        return []
    split = C.windll.shell32.CommandLineToArgvW
    split.argtypes = [W.LPCWSTR, C.POINTER(C.c_int)]
    split.restype = C.POINTER(W.LPWSTR)
    free = C.windll.kernel32.LocalFree
    free.argtypes = [C.c_void_p]
    free.restype = C.c_void_p
    result = []
    for n, line in enumerate(script.read_text(encoding='utf-8-sig').splitlines(), 1):
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        count = C.c_int()
        parts = split(line, C.byref(count))
        if not parts:
            raise C.WinError()
        try:
            args = parts[:count.value]
        finally:
            free(parts)
        if Path(args[0]).name.lower() in ('python', 'python.exe', 'py', 'py.exe'):
            args.pop(0)
        if args and args[0] == '-B':
            args.pop(0)
        path = Path(args.pop(0)) if args else Path('.')
        path = ((BENCH if path.parent == Path('.') else ROOT) / path).resolve()
        if path.parent != BENCH or path.name not in ('display.py', 'edit.py', 'drag.py') or not path.is_file():
            raise ValueError(f'{script}:{n}: expected display.py, edit.py or drag.py in scripts/bench')
        pids = [args[i+1:i+2] for i, a in enumerate(args) if a == '--pid']
        if any(a.startswith('--pid=') for a in args) or pids != [['PID']]:
            raise ValueError(f'{script}:{n}: use --pid PID exactly once')
        result.append([sys.executable, '-B', str(path), *args])
    return result


def capture(editor, path):
    launch.guard(editor, editor.hwnd)
    time.sleep(1.5)
    monitor = api.MonitorFromWindow(editor.hwnd, vk.MONITOR_DEFAULTTONEAREST)
    bounds = api.GetMonitorInfo(monitor)['Monitor']
    launch.guard(editor, editor.hwnd)
    image = ImageGrab.grab(bbox=bounds, all_screens=True)
    launch.guard(editor, editor.hwnd)
    image.resize((1440, 810), Image.Resampling.LANCZOS).save(path, 'PNG')
    print(f'Screenshot: {path} ({bounds} -> 1440x810)', flush=True)


def main(argv=None):
    cli = launch.parser(__doc__)
    cli.add_argument('--script', type=Path, help='UTF-8 list of commands with --pid PID')
    cli.add_argument('--screenshot', type=Path, help='default: target/compare/<app>.png')
    args = cli.parse_args(argv)
    lines = commands(ROOT / args.script if args.script else None)
    output = ROOT / args.screenshot if args.screenshot else HERE / f'{args.app}.png'
    if output.suffix.lower() != '.png' or not output.parent.is_dir():
        cli.error('Choose a .png path in an existing directory')
    with launch.editor(args) as (editor, env):
        capture(editor, output)
        for cmd in lines:
            launch.guard(editor, editor.hwnd)
            cmd[cmd.index('--pid') + 1] = str(editor.pid)
            subprocess.run(cmd, cwd=ROOT, env=env, check=True, creationflags=subprocess.CREATE_NO_WINDOW)


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError, RuntimeError, gui.error, subprocess.CalledProcessError) as exc:
        raise SystemExit(str(exc)) from exc
