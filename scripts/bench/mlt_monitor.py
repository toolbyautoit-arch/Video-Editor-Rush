"""Measure installed Shotcut MLT seek-to-RGBA delivery through a persistent producer.

This exercises libmlt directly. It excludes GUI presentation, audio playback and
edit commands. The position_split and rapid_release rows only seek to the same
positions used by monitor_edits.rs. They do not perform a split or drag gesture.
Hardware decoding is requested with MLT_AVFORMAT_HWACCEL=d3d11va. Its actual use
depends on the installed MLT/FFmpeg build and source codec.
"""
import argparse
import csv
import ctypes as C
from fractions import Fraction
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
import zlib

from bench_paths import SHOTCUT_DIR, binary, require


def source_metadata(source):
    result = json.loads(subprocess.check_output([
        binary('ffprobe'), '-v', 'error', '-show_streams', '-show_format',
        '-of', 'json', str(source),
    ]))
    video = next(s for s in result['streams'] if s['codec_type'] == 'video'
                 and not s.get('disposition', {}).get('attached_pic', 0))
    fps = Fraction(video['avg_frame_rate'])
    if fps <= 0:
        raise ValueError('Source frame rate must be positive')
    count = video.get('nb_frames')
    if count not in (None, 'N/A'):
        frames = int(count)
    else:
        # Match Rush probe's rational duration coverage when no count is stored.
        if video.get('duration_ts') not in (None, 'N/A'):
            quantum = Fraction(video['time_base'])
            duration = int(video['duration_ts']) * quantum
        else:
            text = video.get('duration', result.get('format', {}).get('duration'))
            if text in (None, 'N/A'):
                raise ValueError('Source has no usable frame count or duration')
            duration = Fraction(text)
            digits = len(text.split('.')[1]) if '.' in text else 0
            quantum = Fraction(1, 10 ** digits)
        grid = duration * fps
        nearest = math.floor(grid + Fraction(1, 2))
        tolerance = quantum * fps
        frames = nearest if nearest > 0 and abs(grid - nearest) <= tolerance and tolerance * 2 < 1 else math.ceil(grid)
    if frames <= 0:
        raise ValueError('Source frame count must be positive')
    return video, fps, frames


def write_project(directory, source, fps, frames):
    values = dict(description='Monitor benchmark 720p', width=1280, height=720,
                  frame_rate_num=fps.numerator, frame_rate_den=fps.denominator,
                  progressive=1, colorspace=709, sample_aspect_num=1,
                  sample_aspect_den=1, display_aspect_num=16, display_aspect_den=9)
    profile = directory / 'profile'
    profile.write_text(''.join(f'{k}={v}\n' for k, v in values.items()), encoding='ascii')
    root = ET.Element('mlt', LC_NUMERIC='C', producer='tractor0')
    ET.SubElement(root, 'profile', {k: str(v) for k, v in values.items()})

    def prop(node, key, value):
        ET.SubElement(node, 'property', name=key).text = str(value)

    full = {'in': '0', 'out': str(frames - 1)}
    chain = ET.SubElement(root, 'chain', id='chain0', **full)
    prop(chain, 'resource', source.as_posix())
    prop(chain, 'mlt_service', 'avformat')
    prop(chain, 'length', frames)
    prop(chain, 'eof', 'pause')
    prop(chain, 'audio_index', -1)
    library = ET.SubElement(root, 'playlist', id='main_bin')
    prop(library, 'shotcut:playlist', 1)
    ET.SubElement(library, 'entry', producer='chain0', **full)
    black = ET.SubElement(root, 'producer', id='black', **full)
    prop(black, 'length', frames)
    prop(black, 'resource', '0')
    prop(black, 'mlt_service', 'color')
    background = ET.SubElement(root, 'playlist', id='background')
    ET.SubElement(background, 'entry', producer='black', **full)
    video = ET.SubElement(root, 'playlist', id='playlist0')
    prop(video, 'shotcut:video', 1)
    prop(video, 'shotcut:name', 'V1')
    for cut in range(20):
        start, end = frames * cut // 20, frames * (cut + 1) // 20
        ET.SubElement(video, 'entry', producer='chain0', **{'in': str(start), 'out': str(end - 1)})
    tractor = ET.SubElement(root, 'tractor', id='tractor0', **full)
    prop(tractor, 'shotcut', 1)
    ET.SubElement(tractor, 'track', producer='background', hide='both')
    ET.SubElement(tractor, 'track', producer='playlist0')
    ET.indent(root, space='  ')
    timeline = directory / 'timeline.mlt'
    ET.ElementTree(root).write(timeline, encoding='utf-8', xml_declaration=True)
    return profile, timeline


class Mlt:
    def __init__(self, shotcut):
        # Keep the directory handle alive for every call into the selected DLL.
        self.dll_directory = os.add_dll_directory(str(shotcut))
        os.environ.update(
            MLT_AVFORMAT_HWACCEL='d3d11va', MLT_DATA=str(shotcut / 'share/mlt'),
            MLT_REPOSITORY=str(shotcut / 'lib/mlt'),
            MLT_PROFILES_PATH=str(shotcut / 'share/mlt/profiles'),
            PATH=str(shotcut) + os.pathsep + os.environ.get('PATH', ''),
        )
        self.dll = C.CDLL(str(shotcut / 'libmlt-7.dll'))
        pointer, integer, text = C.c_void_p, C.c_int, C.c_char_p
        signatures = {
            'mlt_factory_init': (pointer, [text]),
            'mlt_factory_close': (None, []),
            'mlt_profile_init': (pointer, [text]),
            'mlt_factory_producer': (pointer, [pointer, text, text]),
            'mlt_producer_service': (pointer, [pointer]),
            'mlt_producer_seek': (integer, [pointer, integer]),
            'mlt_producer_set_speed': (integer, [pointer, C.c_double]),
            'mlt_service_get_frame': (integer, [pointer, C.POINTER(pointer), integer]),
            'mlt_frame_get_image': (integer, [pointer, C.POINTER(pointer), C.POINTER(integer),
                                            C.POINTER(integer), C.POINTER(integer), integer]),
            'mlt_frame_get_position': (integer, [pointer]),
            'mlt_frame_properties': (pointer, [pointer]),
            'mlt_properties_set': (integer, [pointer, text, text]),
            'mlt_frame_close': (None, [pointer]),
            'mlt_producer_close': (None, [pointer]),
            'mlt_profile_close': (None, [pointer]),
        }
        for name, (restype, argtypes) in signatures.items():
            function = getattr(self.dll, name)
            function.restype, function.argtypes = restype, argtypes
        if not self.dll.mlt_factory_init(str(shotcut / 'lib/mlt').encode('utf-8')):
            raise RuntimeError('MLT factory initialization failed')

    def measure(self, producer, target):
        m = self.dll
        start = time.perf_counter()
        if m.mlt_producer_seek(producer, target) != 0:
            raise RuntimeError('MLT producer seek failed')
        command_ms = (time.perf_counter() - start) * 1000
        frame = C.c_void_p()
        try:
            if m.mlt_service_get_frame(m.mlt_producer_service(producer), C.byref(frame), 0) != 0 or not frame:
                raise RuntimeError('MLT did not supply a frame')
            props = m.mlt_frame_properties(frame)
            if m.mlt_properties_set(props, b'rescale.interp', b'bilinear') != 0:
                raise RuntimeError('MLT interpolation property failed')
            buffer, fmt, width, height = C.c_void_p(), C.c_int(2), C.c_int(480), C.c_int(270)
            error = m.mlt_frame_get_image(frame, C.byref(buffer), C.byref(fmt),
                                          C.byref(width), C.byref(height), 0)
            if error or not buffer:
                raise RuntimeError(f'MLT image decode failed with status {error}')
            if (width.value, height.value, fmt.value) != (480, 270, 2):
                raise RuntimeError(f'Unexpected MLT image {width.value}x{height.value}, format {fmt.value}')
            position = m.mlt_frame_get_position(frame)
            if position != target:
                raise RuntimeError(f'MLT frame position {position} differs from target {target}')
            pixels = C.string_at(buffer, width.value * height.value * 4)
            delivery_ms = (time.perf_counter() - start) * 1000
            return dict(command_ms=f'{command_ms:.3f}', delivery_ms=f'{delivery_ms:.3f}',
                        width=width.value, height=height.value, position=position,
                        crc32=f'{zlib.crc32(pixels):08x}', ok=True, status='decoded')
        finally:
            if frame:
                m.mlt_frame_close(frame)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('--fps', type=Fraction, default=Fraction(30, 1), help='Project FPS, default 30/1')
    parser.add_argument('--trials', type=int, default=3)
    parser.add_argument('--output', type=Path, required=True, help='New CSV file')
    args = parser.parse_args()
    if os.name != 'nt':
        parser.error('This harness requires Windows and an installed Shotcut libmlt-7.dll')
    if args.fps <= 0 or args.trials <= 0:
        parser.error('Project FPS and trial count must be positive')
    source = args.source.resolve(strict=True)
    require(source, SHOTCUT_DIR / 'libmlt-7.dll')
    video, source_fps, source_frames = source_metadata(source)
    frames = math.ceil(Fraction(source_frames) / source_fps * args.fps)
    if frames < 120 or frames > 2_147_483_647:
        parser.error('Use a source covering 120 to 2147483647 project frames')
    output = args.output.resolve()
    directory = output.with_name(output.stem + '-assets')
    metadata_file = output.with_name(output.name + '.json')
    if any(p.exists() for p in [output, directory, metadata_file]):
        parser.error('Output CSV, metadata JSON and assets directory must all be absent')
    directory.mkdir(parents=True)
    profile, timeline = write_project(directory, source, args.fps, frames)
    targets = [("seek", n) for n in [0, frames // 4, frames * 3 // 4, frames // 2, frames - 3, frames // 12]]
    targets += [('position_split', frames // 40), ('rapid_release', frames * 7 // 8)]
    metadata = dict(
        source=str(source), source_width=video['width'], source_height=video['height'],
        source_fps=str(source_fps), source_frames=source_frames, project_fps=str(args.fps),
        project_frames=frames, project_size=[1280, 720], image_size=[480, 270],
        shotcut_dir=str(SHOTCUT_DIR), dll=str(SHOTCUT_DIR / 'libmlt-7.dll'),
        hwdecode_requested='d3d11va', interpolation='bilinear', trials=args.trials, targets=targets,
        scope='Persistent MLT producer seek through RGBA image delivery, including image copy',
        limitations=[
            'Excludes Shotcut GUI events, texture upload and screen presentation',
            'Does not execute split, undo or rapid-drag edit commands',
            'Checks returned project frame position and image geometry, without pixel comparison to a reference decode',
            'Hardware decode is requested, without independent verification of driver use',
        ],
    )
    metadata_file.write_text(json.dumps(metadata, indent=2), encoding='utf-8')
    print(json.dumps(metadata), file=sys.stderr)
    mlt = Mlt(SHOTCUT_DIR)
    m, failures = mlt.dll, 0
    try:
        with output.open('x', newline='', encoding='utf-8') as handle:
            fields = ['trial', 'action', 'target', 'command_ms', 'delivery_ms', 'width', 'height',
                      'position', 'crc32', 'ok', 'status']
            writer = csv.DictWriter(handle, fieldnames=fields)
            writer.writeheader()
            for trial in range(1, args.trials + 1):
                prof = m.mlt_profile_init(str(profile).encode('utf-8'))
                if not prof:
                    raise RuntimeError('MLT profile initialization failed')
                producer = None
                try:
                    producer = m.mlt_factory_producer(prof, b'xml', str(timeline).encode('utf-8'))
                    if not producer or m.mlt_producer_set_speed(producer, 0) != 0:
                        raise RuntimeError('MLT producer initialization failed')
                    for action, target in targets:
                        start = time.perf_counter()
                        try:
                            row = mlt.measure(producer, target)
                        except Exception as error:
                            failures += 1
                            row = dict(ok=False, status=str(error), delivery_ms=f'{(time.perf_counter() - start) * 1000:.3f}')
                        writer.writerow(dict(trial=trial, action=action, target=target, **row))
                        handle.flush()
                finally:
                    if producer:
                        m.mlt_producer_close(producer)
                    m.mlt_profile_close(prof)
    finally:
        m.mlt_factory_close()
    if failures:
        raise SystemExit(f'{failures} MLT seek measurements failed. See {output}')


if __name__ == '__main__':
    main()
