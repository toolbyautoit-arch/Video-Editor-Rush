"""Sample the Studio benchmark and its children, plus device-wide NVENC and NVDEC."""
import argparse
import csv
from pathlib import Path
import subprocess
import threading
import time

import psutil


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('source', type=Path)
    parser.add_argument('mode', choices=['normal', 'double', 'lossless', 'cuts', 'gap', 'zoom'])
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    report = args.output.with_suffix('.csv')
    if report.exists() or args.output.exists():
        parser.error('Choose new output and report paths')
    logical = psutil.cpu_count()
    gpu = subprocess.Popen(['nvidia-smi', '-i', '0', '--query-gpu=utilization.encoder,utilization.decoder',
                            '--format=csv,noheader,nounits', '-lms', '200'], stdout=subprocess.PIPE, text=True)
    usage = ['','']

    def sample():
        for row in gpu.stdout:
            values = row.strip().split(', ')
            if len(values) == 2:
                usage[:] = values

    reader = threading.Thread(target=sample, daemon=True)
    reader.start()
    try:
        with report.open('x', newline='') as file, subprocess.Popen(
            [args.binary, args.source, args.mode, args.output], stdout=subprocess.PIPE, text=True
        ) as proc:
            csvfile = csv.writer(file)
            csvfile.writerow(['seconds','cpu_percent','encoder_percent','decoder_percent','ffmpeg_children',
                              'nvenc_processes','cuda_decode_processes'])
            print(proc.stdout.readline().strip(), flush=True)
            start = last = time.perf_counter()
            parent = psutil.Process(proc.pid)
            previous = {}
            while proc.poll() is None:
                counts = [0,0,0]
                total = 0
                with parent.oneshot():
                    try:
                        processes = [parent] + parent.children(recursive=True)
                    except psutil.NoSuchProcess:
                        break
                for process in processes:
                    try:
                        cpu = process.cpu_times()
                        used = cpu.user + cpu.system
                        total += used - previous.get(process.pid, used)
                        previous[process.pid] = used
                        if process.name().lower() == 'ffmpeg.exe':
                            cmd = process.cmdline()
                            counts[0] += 1
                            counts[1] += int('h264_nvenc' in cmd)
                            counts[2] += int('-hwaccel' in cmd and 'cuda' in cmd)
                    except (psutil.NoSuchProcess, psutil.AccessDenied):
                        continue
                now = time.perf_counter()
                if last != start:
                    csvfile.writerow([round(now-start,3),round(100*total/(now-last)/logical,2),*usage,*counts])
                last = now
                time.sleep(.2)
            print(proc.stdout.read().strip(), flush=True)
            if proc.wait() != 0:
                raise SystemExit(proc.returncode)
    finally:
        gpu.terminate()
        gpu.wait()
        reader.join(timeout=2)


if __name__ == '__main__':
    main()
