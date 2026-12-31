"""Benchmark paths; relative overrides are resolved from the checkout root."""
import os
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[2]
HERE = ROOT / 'target' / 'compare'
SHOTCUT_DIR = (ROOT / os.environ.get('SHOTCUT_DIR', Path(os.environ.get('ProgramFiles', '')) / 'Shotcut')).resolve()


def require(*files):
    for path in files:
        if not path.is_file():
            raise SystemExit(f'Missing file: {path}')


def binary(name):
    key = name.upper() + '_PATH'
    configured = os.environ.get(key)
    path = ROOT / configured if configured else shutil.which(name + '.exe')
    if not path or not Path(path).is_file():
        raise SystemExit(f'Missing {name}.exe: set {key} to the executable or add it to PATH')
    return str(Path(path).resolve())


def environment(*, rush=True):
    env = dict(os.environ, TEMP=str(HERE), TMP=str(HERE))
    if rush:
        env.update(FFMPEG_PATH=binary('ffmpeg'), FFPROBE_PATH=binary('ffprobe'))
        env['PATH'] = str(Path(env['FFMPEG_PATH']).parent) + os.pathsep + env.get('PATH', '')
    return env
