"""Open a temporary comparison project and wait until its editor closes."""
import argparse
from contextlib import contextmanager
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import subprocess
import time
import uuid

from PIL import ImageGrab
import win32api as api
import win32con as vk
import win32event as event
import win32gui as gui
import win32job as jobs
import win32process as proc

from bench_paths import HERE, ROOT, SHOTCUT_DIR, environment, require

SHOTCUT = SHOTCUT_DIR / 'shotcut.exe'
user = C.WinDLL('user32', use_last_error=True)
user.GetDpiForWindow.argtypes = [W.HWND]
user.GetDpiForWindow.restype = W.UINT


class Keyboard(C.Structure):
    _fields_ = [('vk', W.WORD), ('scan', W.WORD), ('flags', W.DWORD),
                ('time', W.DWORD), ('extra', C.c_size_t)]


class InputData(C.Union):
    # Win32 INPUT must accommodate MOUSEINPUT too, even for keyboard events.
    _fields_ = [('key', Keyboard), ('mouse', C.c_byte * (32 if C.sizeof(W.HWND) == 8 else 24))]


class Input(C.Structure):
    _fields_ = [('type', W.DWORD), ('data', InputData)]


user.SendInput.argtypes = [W.UINT, C.POINTER(Input), C.c_int]
user.SendInput.restype = W.UINT


def unicode_keys(text):
    units = memoryview(text.encode('utf-16-le')).cast('H')
    return [Input(1, InputData(key=Keyboard(0, unit, vk.KEYEVENTF_UNICODE | flag)))
            for unit in units for flag in (0, vk.KEYEVENTF_KEYUP)]


def guard(editor, hwnd):
    if (editor.poll() is not None or gui.GetForegroundWindow() != hwnd
            or proc.GetWindowThreadProcessId(hwnd)[1] != editor.pid):
        raise RuntimeError(f'PID {editor.pid} exited or lost focus; stopping input')


def dialog_controls(image, scale):
    # dialogs.rs: centered 520-point Path form, dark singleline and teal primary.
    # Probe broad blank stretches, not text or absolute desktop coordinates.
    cx, cy = image.width // 2, image.height // 2

    def band(left, right, top, bottom, color):
        rows = []
        for y in range(cy + round(top * scale), cy + round(bottom * scale)):
            hits = 0
            for x in range(left, right, 4):
                rgb = image.getpixel((cx + round(x * scale), y))
                if all(abs(a - b) <= 4 for a, b in zip(rgb, color)):
                    hits += 1
            if hits >= 10:
                rows.append(y)
        if len(rows) >= 6 * scale:
            return cx + round((left + right) * scale / 2), (rows[0] + rows[-1]) // 2

    return (band(145, 250, -35, 10, (17, 19, 25)),
            band(-205, -110, 10, 80, (88, 223, 205)))


def open_rush(editor, hwnd, project):
    def check():
        guard(editor, hwnd)

    def press(key, ctrl=False):
        ctrl_scan = api.MapVirtualKey(vk.VK_CONTROL, 0)
        check()
        if ctrl:
            api.keybd_event(vk.VK_CONTROL, ctrl_scan, 0, 0)
        try:
            check()
            scan = api.MapVirtualKey(key, 0)
            api.keybd_event(key, scan, 0, 0)
            api.keybd_event(key, scan, vk.KEYEVENTF_KEYUP, 0)
            time.sleep(0.12)  # Keep Ctrl down through egui's shortcut frame.
        finally:
            if ctrl:
                api.keybd_event(vk.VK_CONTROL, ctrl_scan, vk.KEYEVENTF_KEYUP, 0)
        time.sleep(0.1)

    def click(point):
        check()
        api.SetCursorPos(point)
        time.sleep(0.13)
        check()
        if api.GetCursorPos() != point or gui.WindowFromPoint(point) != hwnd:
            raise RuntimeError('Rush control is obscured or mouse moved')
        api.mouse_event(vk.MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
        api.mouse_event(vk.MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)
        time.sleep(0.15)

    def controls():
        check()
        scale = user.GetDpiForWindow(hwnd) / 96
        _, _, width, height = gui.GetClientRect(hwnd)
        cx, cy = gui.ClientToScreen(hwnd, (width // 2, height // 2))
        dx, dy = round(265 * scale), round(90 * scale)
        box = (cx - dx, cy - dy, cx + dx, cy + dy)
        parts = dialog_controls(ImageGrab.grab(box, all_screens=True), scale)
        return [None if p is None else (box[0] + p[0], box[1] + p[1]) for p in parts]

    press(ord('O'), ctrl=True)
    deadline = time.monotonic() + 6
    while True:
        field, button = controls()
        if field and button:
            break
        if time.monotonic() >= deadline:
            raise RuntimeError('Rush Open project dialog not found; no path typed')
        time.sleep(0.1)
    click(field)
    press(ord('A'), ctrl=True)  # Open is prefilled with the workspace directory.
    events = unicode_keys(str(project))
    batch = (Input * len(events))(*events)
    check()
    if user.SendInput(len(batch), batch, C.sizeof(Input)) != len(batch):
        raise RuntimeError('Win32 Unicode input incomplete; not submitting')
    time.sleep(0.25)
    press(vk.VK_RETURN)
    # Enter ends singleline editing. Dialog::Path submits only on primary.clicked().
    _, button = controls()
    if button:
        click(button)
        deadline = time.monotonic() + 5
        while controls()[1]:
            if time.monotonic() >= deadline:
                raise RuntimeError('Open project dialog is still visible')
            time.sleep(0.1)


def start(job, command, env):
    # Assign before the wrapper runs, so even a short-lived wrapper's children
    # belong to this private job. Never adopt an existing editor by title alone.
    process, thread, _, _ = proc.CreateProcess(
        command[0], subprocess.list2cmdline(command), None, None, False,
        proc.CREATE_SUSPENDED | proc.CREATE_UNICODE_ENVIRONMENT,
        env, str(HERE), proc.STARTUPINFO())
    try:
        jobs.AssignProcessToJobObject(job, process)
        proc.ResumeThread(thread)
    except BaseException:
        proc.TerminateProcess(process, 1)
        raise
    finally:
        thread.Close()
        process.Close()


class Editor:
    def __init__(self, hwnd, pid, handle):
        self.hwnd, self.pid, self.handle = hwnd, pid, handle

    def poll(self):
        return None if event.WaitForSingleObject(self.handle, 0) == event.WAIT_TIMEOUT else 0

    def owns_window(self):
        return (self.poll() is None and gui.IsWindow(self.hwnd)
                and proc.GetWindowThreadProcessId(self.hwnd)[1] == self.pid)

    def focus(self):
        if not self.owns_window():
            raise RuntimeError('Editor exited before activation')
        gui.ShowWindow(self.hwnd, vk.SW_MAXIMIZE)
        gui.PeekMessage(0, 0, 0, vk.PM_NOREMOVE)  # Ensure this thread has an input queue.
        deadline = time.monotonic() + 4
        while self.owns_window() and time.monotonic() < deadline:
            if gui.GetWindowPlacement(self.hwnd)[1] != vk.SW_SHOWMAXIMIZED:
                gui.ShowWindow(self.hwnd, vk.SW_MAXIMIZE)
            fg = gui.GetForegroundWindow()
            if fg != self.hwnd:
                # Use window activation only. Never send Alt or other input to a
                # foreign foreground window, even when foreground locking is on.
                here = api.GetCurrentThreadId()
                attached = None
                try:
                    if fg:
                        tid = proc.GetWindowThreadProcessId(fg)[0]
                        if tid != here:
                            proc.AttachThreadInput(here, tid, True)
                            attached = tid
                    if self.owns_window() and gui.GetForegroundWindow() == fg:
                        gui.BringWindowToTop(self.hwnd)
                        gui.SetForegroundWindow(self.hwnd)
                except gui.error:
                    pass  # Retry during the startup/activation transition.
                finally:
                    if attached:
                        proc.AttachThreadInput(here, attached, False)
            if (gui.GetForegroundWindow() == self.hwnd and
                    gui.GetWindowPlacement(self.hwnd)[1] == vk.SW_SHOWMAXIMIZED):
                guard(self, self.hwnd)
                return
            time.sleep(0.1)
        raise RuntimeError(f'Could not foreground and maximize editor PID {self.pid}')

    def close(self):
        try:
            if self.owns_window():
                gui.PostMessage(self.hwnd, vk.WM_CLOSE, 0, 0)
                event.WaitForSingleObject(self.handle, 2000)
        except gui.error:
            pass  # Window may have closed while checking ownership.
        finally:
            self.handle.Close()


def find_editor(job, shotcut_project):
    found = None

    def visit(hwnd, _):
        nonlocal found
        if found or not gui.IsWindowVisible(hwnd) or not gui.IsWindowEnabled(hwnd):
            return
        title = gui.GetWindowText(hwnd).casefold()
        if shotcut_project:
            # Qt elides the left side of long absolute project paths with an ellipsis.
            normalized = title.replace('\\', '/')
            name = shotcut_project.name.casefold() + ' - '
            if not (normalized.endswith(' - shotcut') and
                    (normalized.startswith(name) or '/' + name in normalized)):
                return
        elif 'video editor rush' not in title:
            return
        if gui.GetWindow(hwnd, vk.GW_OWNER) or not gui.GetWindowLong(hwnd, vk.GWL_STYLE) & vk.WS_MAXIMIZEBOX:
            return
        pid = proc.GetWindowThreadProcessId(hwnd)[1]
        try:
            handle = api.OpenProcess(vk.PROCESS_QUERY_LIMITED_INFORMATION | vk.SYNCHRONIZE, False, pid)
        except gui.error:
            return
        try:
            if not jobs.IsProcessInJob(handle, job):
                return
            if shotcut_project:
                image = C.create_unicode_buffer(32768)
                length = W.DWORD(len(image))
                if not C.windll.kernel32.QueryFullProcessImageNameW(
                        W.HANDLE(int(handle)), 0, image, C.byref(length)):
                    return
                if Path(image.value) != SHOTCUT:
                    return
            found = Editor(hwnd, pid, handle)
        finally:
            if found is None:
                handle.Close()

    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        gui.EnumWindows(visit, None)
        if found:
            return found
        if not jobs.QueryInformationJobObject(job, jobs.JobObjectBasicAccountingInformation)['ActiveProcesses']:
            raise RuntimeError('Editor process tree exited without a project window')
        time.sleep(0.1)
    raise RuntimeError('No matching main window in the launched process tree')


def parser(description):
    cli = argparse.ArgumentParser(description=description)
    cli.add_argument('app', choices=['before', 'after', 'shotcut'])
    cli.add_argument('--project', type=Path, help='temporary project name in target/compare')
    cli.add_argument('--exe', type=Path, help='override Rush executable relative to target/compare')
    return cli


@contextmanager
def editor(args):
    shotcut = args.app == 'shotcut'
    project = (HERE / (args.project or ('timeline.mlt' if shotcut else 'rush-20.json'))).resolve()
    if project.parent != HERE or project.suffix.lower() != ('.mlt' if shotcut else '.json'):
        raise SystemExit('Use a temporary .mlt (Shotcut) or .json (Rush) under target/compare')
    require(project, HERE / 'source.mp4')
    env = environment(rush=not shotcut)
    if shotcut:
        if args.exe:
            raise SystemExit('--exe applies only to Rush')
        require(SHOTCUT)
        appdata = HERE / 'shotcut-appdata'
        appdata.mkdir(exist_ok=True)
        command = [str(SHOTCUT), '--appdata', str(appdata), str(project)]
    else:
        default = HERE / 'before.exe' if args.app == 'before' else ROOT / 'target/release/shotcut.exe'
        exe = (HERE / args.exe).resolve() if args.exe else default
        require(exe)
        command = [str(exe)]

    user.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    job = jobs.CreateJobObject(None, 'RushCompare-' + uuid.uuid4().hex)
    try:
        info = jobs.QueryInformationJobObject(job, jobs.JobObjectExtendedLimitInformation)
        info['BasicLimitInformation']['LimitFlags'] |= jobs.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        jobs.SetInformationJobObject(job, jobs.JobObjectExtendedLimitInformation, info)
        start(job, command, env)
        window = find_editor(job, project if shotcut else None)
        try:
            print(window.pid, flush=True)
            window.focus()
            if not shotcut:
                time.sleep(0.7)
                open_rush(window, window.hwnd, project)
            guard(window, window.hwnd)
            yield window, env
        finally:
            window.close()
    finally:
        # Terminate only this launch's survivors (e.g. a save prompt).
        job.Close()


if __name__ == '__main__':
    try:
        with editor(parser(__doc__).parse_args()) as (window, _):
            while window.poll() is None:
                time.sleep(0.25)
    except (OSError, RuntimeError, gui.error) as exc:
        raise SystemExit(str(exc)) from exc
