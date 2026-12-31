"""Run three sequential Rush/melt export pairs, or retest Rush alone with --after."""
import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import time

from bench_paths import HERE, ROOT, SHOTCUT_DIR, binary, environment, require

PROFILE = 'atsc_1080p_30'
VALIDATOR = Path(__file__).with_name('validate.py').resolve()
RUSH = 'test --release --locked --offline --test editor_compare timed_export_20 -- --ignored --exact --nocapture'.split()


def melt_options(settings):
    # Read consumer arguments only, never execute the generated cmd.exe example.
    for line in settings.splitlines():
        _, sep, options = line.partition('avformat:melt-20.mp4 ')
        if sep and options.strip():
            return options.split()
    raise SystemExit('Missing melt consumer settings; regenerate rush-settings.txt')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--after', action='store_true', help='Rush only, use separate after filenames')
    args = parser.parse_args()
    tag = 'after' if args.after else 'before'
    engines = [tag] if args.after else [tag, 'melt']
    settings_file = HERE / 'rush-settings.txt'
    require(HERE / 'source.mp4', HERE / 'rush-20.json', settings_file, VALIDATOR)
    settings = settings_file.read_text(encoding='utf-8')
    env = environment()
    cargo = binary('cargo')
    if not args.after:
        melt = SHOTCUT_DIR / 'melt.exe'
        data = SHOTCUT_DIR / 'share/mlt'
        modules = SHOTCUT_DIR / 'lib/mlt'
        require(melt, data / 'profiles' / PROFILE, HERE / 'timeline.mlt')
        if not modules.is_dir():
            parser.error(f'Missing MLT modules: {modules}')
        options = melt_options(settings)
        melt_env = dict(env, MLT_PROFILE=PROFILE, MLT_PROFILES_PATH=str(data / 'profiles'),
                        MLT_DATA=str(data), MLT_REPOSITORY=str(modules),
                        PATH=str(SHOTCUT_DIR) + os.pathsep + env['PATH'])

    report = HERE / f'render-{tag}.json'
    raw, timer = HERE / 'rush-20.mp4', HERE / 'rush-20-time.txt'
    trials = [(engine, i) for i in range(1, 4) for engine in engines]
    outputs = [HERE / f'{engine}{i}{ext}' for engine, i in trials for ext in ('.mp4', '-time.txt', '.log')]
    for path in [raw, timer, report, *outputs]:
        if path.exists():
            raise SystemExit(f'Not overwriting {path}')
    report.touch(exist_ok=False)
    runs, failed = [], set()
    result = dict(settings=settings.splitlines()[:2], runs=runs,
                  timing='Rush: Studio export only. MLT: melt wall clock. Validation is separate.')

    def save():
        report.write_text(json.dumps(result, indent=2), encoding='utf-8')

    for engine, i in trials:
        if engine in failed:
            continue
        rush = engine == tag
        stem = f'{engine}{i}'
        out = HERE / f'{stem}.mp4'
        record = HERE / f'{stem}-time.txt'
        log = HERE / f'{stem}.log'
        command = [cargo, *RUSH] if rush else [str(melt), '-profile', PROFILE, 'timeline.mlt',
                                               '-consumer', 'avformat:' + out.name, *options]
        row = dict(engine=engine, trial=i, file=out.name, command=[Path(command[0]).name, *command[1:]])
        runs.append(row)
        with log.open('xb') as stream:
            start = time.perf_counter()
            rc = subprocess.run(command, cwd=ROOT if rush else HERE, env=env if rush else melt_env,
                                stdout=stream, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL).returncode
            wall = time.perf_counter() - start
        row.update(exit_code=rc, wall_seconds=wall)
        if rush:
            if raw.is_file():
                raw.rename(out)
            if timer.is_file():
                timer.rename(record)
        match = re.search(r'export_seconds=(\d+(?:\.\d+)?)', record.read_text()) if record.is_file() else None
        seconds = (float(match[1]) if match else 0) if rush else wall
        if rc or not out.is_file() or not out.stat().st_size or seconds <= 0:
            failed.add(engine)
            row['error'] = f'Export failed or missing output/time; see {log.name}'
            print(stem, row['error'], flush=True)
        else:
            row.update(seconds=seconds, fps=600 / seconds, bytes=out.stat().st_size)
            print(stem, seconds, flush=True)
        save()

    for row in runs:
        if 'error' in row:
            continue
        cmd = [sys.executable, '-B', str(VALIDATOR), '--reference', 'source.mp4', row['file']]
        validation = subprocess.run(cmd, cwd=HERE, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        row.update(validated=validation.returncode == 0, validation=validation.stdout.decode(errors='replace'))
        if not row['validated']:
            failed.add(row['engine'])
        print(row['file'], 'PASS' if row['validated'] else row['validation'], flush=True)
        save()
    result['median_seconds'] = {e: statistics.median(r['seconds'] for r in runs if r['engine'] == e)
                                for e in engines if e not in failed}
    save()
    print(result['median_seconds'])
    return int(bool(failed))


if __name__ == '__main__':
    sys.exit(main())
