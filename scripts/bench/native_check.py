"""Compare decoded 8-bit 4:2:0 pictures, timestamps, and optional AAC packet identity."""
import argparse
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import subprocess

from bench_paths import binary


def run(*args):
    return subprocess.check_output(args, stdin=subprocess.DEVNULL, text=True)


def inspect(path):
    probe = json.loads(run(binary('ffprobe'), '-v', 'error', '-show_entries',
                           'stream=codec_type,codec_name,width,height,profile,sample_aspect_ratio,pix_fmt,'
                           'r_frame_rate,avg_frame_rate,duration,start_pts,nb_frames,sample_rate,channels,'
                           'time_base,bit_rate:stream_tags=encoder', '-of', 'json', str(path)))
    video, audio = [next(s for s in probe['streams'] if s['codec_type'] == t) for t in ['video', 'audio']]
    if video['pix_fmt'] != 'yuv420p' or audio['codec_name'] != 'aac':
        raise ValueError(f'{path} requires yuv420p video and AAC audio')
    packets = run(binary('ffmpeg'), '-v', 'error', '-xerror', '-nostdin', '-i', str(path),
                  '-map', '0:a:0', '-c:a', 'copy', '-f', 'hash', '-').strip()
    return dict(path=path.name, size_bytes=path.stat().st_size, video=video, audio=audio, aac=packets)


def hashes(path, info, report):
    video = info['video']
    data = run(binary('ffmpeg'), '-nostdin', '-v', 'error', '-xerror', '-threads:v', '6', '-i', str(path),
               '-map', '0:v:0', '-fps_mode', 'passthrough', '-pix_fmt', 'yuv420p', '-c:v', 'rawvideo',
               '-threads:v', '2', '-hash', 'sha256', '-f', 'framehash', '-')
    rows = [[s.strip() for s in line.split(',')] for line in data.splitlines() if not line.startswith('#')]
    tb = Fraction(next(line.split(':')[1].strip() for line in data.splitlines() if line.startswith('#tb 0:')))
    fps = Fraction(video['avg_frame_rate'])
    stride = video['width'] * video['height'] * 3 // 2
    if len(rows) != int(video['nb_frames']) or any(int(row[2]) * tb * fps != n or int(row[4]) != stride for n, row in enumerate(rows)):
        raise ValueError(f'{path} decoded count, time grid, or stride mismatch')
    values = [row[-1] for row in rows]
    info.update(decoded_frames=len(values), ordered_hash=hashlib.sha256(''.join(values).encode('ascii')).hexdigest())
    (report / (path.stem + '.framehash')).write_text(data, encoding='ascii')
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('outputs', type=Path, nargs='*')
    parser.add_argument('--report', type=Path, required=True)
    parser.add_argument('--reordered', type=Path, help='Additional 20-cut export in (7*i) mod 20 order')
    parser.add_argument('--cut-move', type=Path, help='Native export after ripple and group insertion')
    parser.add_argument('--double', type=Path, help='Native export of one complete clip at twice normal speed')
    parser.add_argument('--double-cuts', type=Path, help='20 alternating 181/179-frame cuts, all at 2x')
    args = parser.parse_args()
    if not (args.outputs or args.reordered or args.cut_move or args.double or args.double_cuts):
        parser.error('Specify at least one video to verify')
    args.report.mkdir(exist_ok=False, parents=True)
    source = inspect(args.source)
    reference = hashes(args.source, source, args.report)
    report = dict(source=source, exports=[])
    print('Reference', source, flush=True)
    valid = True
    for path in args.outputs + [p for p in (args.reordered, args.cut_move, args.double, args.double_cuts) if p]:
        info = inspect(path)
        pictures = hashes(path, info, args.report)
        expected = reference
        if path == args.double:
            expected = reference[::2]
        if path == args.double_cuts:
            if len(reference) != 3600:
                raise ValueError('20 double-speed cuts require 3600 source frames')
            expected = []
            for start in range(0, 3600, 360):
                expected.extend(reference[start:start + 181:2])
                expected.extend(reference[start + 181:start + 360:2])
        if path == args.cut_move:
            if len(reference) != 3600 or Fraction(source['video']['avg_frame_rate']) != 30:
                raise ValueError('Cut and move requires 3600 source frames at 30 fps')
            expected = reference[720:1080] + reference[:600] + reference[660:720] + reference[1080:]
        if path == args.reordered:
            if len(reference) % 20:
                raise ValueError('Reorder requires 20 equal segments')
            size = len(reference) // 20
            expected = [reference[(i * 7 % 20) * size + offset] for i in range(20) for offset in range(size)]
        info['matching_pictures'] = sum(x == y for x, y in zip(pictures, expected))
        info['same_audio_packets'] = info['aac'] == source['aac']
        info['same_geometry_and_rate'] = all(info['video'][k] == source['video'][k] for k in (
            'width', 'height', 'sample_aspect_ratio', 'avg_frame_rate', 'r_frame_rate', 'pix_fmt'))
        duration = '118.000000' if path == args.cut_move else source['video']['duration']
        if path in (args.double, args.double_cuts):
            duration = f"{float(len(expected)/Fraction(source['video']['avg_frame_rate'])):.6f}"
            audio_duration = float(info['audio']['duration'])
            valid &= abs(audio_duration - float(duration)) < .025 and not info['same_audio_packets']
        info['expected_duration'] = duration
        valid &= pictures == expected and info['same_geometry_and_rate'] and info['video']['duration'] == duration
        print('Output', info, flush=True)
        report['exports'].append(info)
        (args.report / 'results.json').write_text(json.dumps(report, indent=2), encoding='utf8')
    if not valid:
        raise SystemExit('At least one output changed geometry, rate or decoded video data')


if __name__ == '__main__':
    main()
