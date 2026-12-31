"""Run Shotcut's installed MLT renderer with native source geometry and 20 equal cuts."""
import argparse
from fractions import Fraction
import json
import os
from pathlib import Path
import subprocess
import time

from bench_paths import SHOTCUT_DIR, binary, require
import shotcut_project


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('mode', choices=['high', 'lossless'])
    parser.add_argument('directory', type=Path, help='New output directory')
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    melt = SHOTCUT_DIR / 'melt.exe'
    require(source, melt)
    metadata = json.loads(subprocess.check_output([
        binary('ffprobe'), '-v', 'error', '-select_streams', 'v:0', '-show_streams', '-of', 'json', str(source)
    ]))['streams'][0]
    if (int(metadata['nb_frames']), metadata['avg_frame_rate'], metadata['pix_fmt']) != (3600, '30/1', 'yuv420p'):
        raise ValueError('Use the 3600-picture 30 fps 8-bit 4:2:0 fixture')
    sar = Fraction(metadata['sample_aspect_ratio'].replace(':', '/'))
    dar = sar * Fraction(metadata['width'], metadata['height'])
    p = dict(description='Native video', width=metadata['width'], height=metadata['height'],
             frame_rate_num=30, frame_rate_den=1, progressive=1, colorspace=709,
             sample_aspect_num=sar.numerator, sample_aspect_den=sar.denominator,
             display_aspect_num=dar.numerator, display_aspect_den=dar.denominator)
    dest = args.directory.resolve()
    dest.mkdir(exist_ok=False, parents=True)
    profile, timeline = dest / 'profile', dest / 'timeline.mlt'
    profile.write_text(''.join(f'{k}={v}\n' for k, v in p.items()), encoding='ascii')
    shotcut_project.FRAMES = 3600
    shotcut_project.FULL = {'in': '0', 'out': '3599'}
    project = shotcut_project.project(180)
    project.find('profile').attrib.update({k: str(v) for k, v in p.items()})
    project.find("chain/property[@name='resource']").text = source.as_posix()
    project.write(timeline, encoding='utf-8', xml_declaration=True)
    env = dict(os.environ, MLT_AVFORMAT_HWACCEL='d3d11va', MLT_DATA=str(SHOTCUT_DIR / 'share/mlt'),
               MLT_REPOSITORY=str(SHOTCUT_DIR / 'lib/mlt'), MLT_PROFILES_PATH=str(SHOTCUT_DIR / 'share/mlt/profiles'),
               PATH=str(SHOTCUT_DIR) + os.pathsep + os.environ['PATH'])
    lossless = args.mode == 'lossless'
    output = dest / 'output.mp4'
    cmd = [str(melt), '-profile', str(profile), str(timeline), '-consumer', 'avformat:' + str(output),
           'real_time=-4', 'f=mp4', 'vcodec=h264_nvenc', 'threads=2', 'pix_fmt=yuv420p', 'preset=p5',
           'vtune=lossless' if lossless else 'vtune=hq', 'rc=constqp', 'qp=0' if lossless else 'qp=18',
           'acodec=aac', 'ab=320k', 'frequency=48000', 'channels=2', 'movflags=+faststart']
    with (dest / 'melt.log').open('xb') as log:
        start = time.perf_counter()
        result = subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env)
        elapsed = time.perf_counter() - start
    (dest / 'run.json').write_text(json.dumps(dict(seconds=elapsed, exit=result.returncode, cmd=cmd,
                                                 hwdecode=env['MLT_AVFORMAT_HWACCEL']), indent=2), encoding='utf8')
    result.check_returncode()
    probe = json.loads(subprocess.check_output([
        binary('ffprobe'), '-v', 'error', '-select_streams', 'v:0', '-show_streams', '-of', 'json', str(output)
    ]))['streams'][0]
    for key in ['width', 'height', 'sample_aspect_ratio', 'avg_frame_rate', 'nb_frames', 'pix_fmt', 'duration']:
        if metadata[key] != probe[key]:
            raise ValueError(f'{key} mismatch: {metadata[key]} vs {probe[key]}')
    print(f'{args.mode} export_s={elapsed:.6f}')


if __name__ == '__main__':
    main()
