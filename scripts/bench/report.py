"""Build the public Vietnamese benchmark and its raw data. No editor or test runs."""
import json
import math
import re
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parents[2]
HERE = ROOT / 'target' / 'compare'
DIST = ROOT / 'target' / 'dist'
# Recorded context for this comparison, not tests run by the report generator.
VERSIONS = {'before': 'v0.2.1', 'after': 'v0.2.2', 'shotcut': '26.11.15'}
SUITE = {'passed': 953, 'ignored': 11}
CONFIRM = {app: f'confirm-{app}.json' for app in ('after', 'shotcut')}
REPORT, RAW = 'benchmark-vi.md', 'benchmark-raw.json'
CPU, GPU = 'Intel Core i5-12400F', 'NVIDIA GeForce RTX 2060 SUPER'
APPS = {'before': 'Rush gốc', 'after': 'Rush mới', 'shotcut': 'Shotcut'}
ENGINES = {'before': APPS['before'], 'after': APPS['after'], 'melt': 'MLT (melt)'}


def filename(app, test):
    return f"{'' if app == 'before' else 'final-'}{app}-{test}.json"


INPUTS = [filename(app, test) for app in APPS for test in ('gui', 'play', 'drag', 'edit')
          if (app, test) != ('before', 'play')] + ['render-before.json', 'render-after.json']

# Public data is opt-in. Never copy logs, paths, arbitrary strings, environment or commands.
CONFIG = ('seconds seeks steps plays play_seconds start tolerance timeout_ms settle_ms poll_ms '
          'delay passes duration cycles threshold display ruler x y width height exclude_x click')
SAMPLE = ('point before target first_frame change_ms target_ms timeout final error_frames correct '
          'first_frame_ms updates drops backwards visible_fps polls invalid pause_ms paused_frame '
          'changes_ms_frame unique_frames release_ms held_ms moves stale_target cycle latency_ms '
          'elapsed_ms changed_pixels baseline_diff_pixels settled_pixels')


def numeric(value):
    if isinstance(value, list):
        return [numeric(v) for v in value]
    if value is None or isinstance(value, (bool, int, float)):
        return value
    raise ValueError('Trường số chứa dữ liệu không hợp lệ')


def fields(item, names):
    return {k: numeric(item[k]) for k in names.split() if k in item}


def gui_data(data):
    out = fields(data, 'initial_frame fps frames tolerance start end')
    out['config'] = fields(data['config'], CONFIG)
    for test in ('seek', 'step', 'setup', 'play', 'drag', 'samples'):
        if test not in data:
            continue
        out[test] = []
        for sample in data[test]:
            row = fields(sample, SAMPLE)
            if test == 'samples':
                if sample['key'] not in ('S', 'CTRL+Z'):
                    raise ValueError('Không phải phép đo cắt/hoàn tác')
                row['key'] = sample['key']
                if row.get('latency_ms') is None and row.get('elapsed_ms') is not None:
                    row['timeout'] = row['elapsed_ms'] > out['config'].get('timeout_ms', 2000)
            out[test].append(row)
    if data.get('play_stopped'):
        out['play_stopped'] = True
    if data.get('error'):
        reason = str(data['error']).lower()
        out['error'] = next((label for text, label in (
            ('no qualifying change', 'hết hạn chờ thay đổi'), ('timeout', 'hết hạn'),
            ('foreground', 'mất tiêu điểm'), ('setup seek', 'không tới được điểm đặt trước'),
            ('invalid frame', 'ID không hợp lệ'), ('unstable roi', 'vùng đo không ổn định'),
            ('did not persist', 'thay đổi không duy trì'), ('interrupted', 'bị ngắt'))
            if text in reason), 'lỗi khi đo')
    return out


def render_row(run):
    engine = run['engine']
    if engine not in ENGINES:
        raise ValueError('Bộ xuất không xác định')
    row = fields(run, 'trial exit_code wall_seconds seconds fps bytes validated validation_exit_code')
    row['engine'] = engine
    if run.get('error') or run.get('exit_code', 0) != 0 or (run.get('seconds') or 0) <= 0:
        message = str(run.get('error', '')).lower()
        row['error'] = ('Windows 206: tên tệp hoặc phần mở rộng quá dài'
                        if 'os error 206' in message or 'winerror 206' in message
                        else 'xuất thất bại hoặc thiếu tệp/thời gian')
    text = str(run.get('validation', ''))
    video = re.search(r'decoded (\d+)/(\d+) frames; sequence 0\.\.599: (OK|FAIL)', text)
    if video:
        row.update(decoded_frames=int(video[1]), expected_frames=int(video[2]), sequence_ok=video[3] == 'OK')
    audio = re.search(r'decoded audio ([\d.]+)s \(reference ([\d.]+)s\)', text)
    if audio:
        row.update(audio_seconds=float(audio[1]), reference_seconds=float(audio[2]))
    row['audio_mismatches'] = [dict(channel=ch, windows=int(n), first_s=float(at))
        for ch, n, at in re.findall(r'([LR]) signal mismatch in (\d+) windows?, first at ([\d.]+)s', text)]
    if 'audio duration differs' in text:
        row['audio_duration_error'] = True
    if (row['audio_mismatches'] or row.get('audio_duration_error') or row.get('sequence_ok') is False
            or row.get('validation_exit_code') or 'FAIL:' in text):
        row['validated'] = False
    return row


def clean(name, source):
    if not name.startswith('render-'):
        return gui_data(source)
    result = {'runs': [render_row(r) for r in source['runs']],
              'validation_retry': bool(source.get('validation_retry'))}
    version = source.get('rush_version')
    if isinstance(version, str) and re.fullmatch(r'\d+\.\d+\.\d+', version):
        result['rush_version'] = version
    return result


def fmt(value):
    return '—' if value is None else f'{value:.3f}'.rstrip('0').rstrip('.')


def pair(values):
    values = sorted(v for v in values if v is not None)
    if not values:
        return '—'
    return f'{fmt(median(values))} / {fmt(values[math.ceil(.95 * len(values)) - 1])}'


def stats(rows, field):
    return pair(r.get(field) for r in rows)


def first(rows, field):
    if not rows:
        return '—'
    return 'hết hạn' if rows[0].get('timeout') else fmt(rows[0].get(field))


def count(rows, field):
    return sum(r.get(field) is True for r in rows)


def hits(rows, field):
    return sum(r.get(field) is not None for r in rows)


def table(lines, headers, rows):
    def line(cells):
        return '| ' + ' | '.join(map(str, cells)) + ' |'
    lines.extend([line(headers), line(['---'] * len(headers))])
    for row in rows:
        lines.append(line(row))
    lines.append('')


def playback(lines, data, warnings):
    lines.extend(['## Phát video', '',
        'Độ trễ tính từ phím Space đến **ID đầu tiên thay đổi**. FPS hiển thị = số lần đổi ID '
        'trong cửa sổ 2 giây chia cho 2, kể cả thời gian chờ. Không đổi ID: hết hạn, 0 FPS; '
        'các lượt chưa chạy không phải là 0. Không đo lúc âm thanh bắt đầu hay độ đồng bộ A/V.', '',
        '**Lần đầu** là sau khi mở dự án, không tua trước; không đảm bảo bộ nhớ đệm trống. '
        '**Tiếp tục** là các lần nhấn sau khi tạm dừng trong cùng phiên. Rush gốc không có phiên riêng này. '
        '**Sau tua** thuộc phiên GUI: sau tìm và bước khung, `--start 1` đưa về gần giây 1 trước mỗi lượt '
        'nếu cần. Đây không phải phép đo khởi động nguội.', '',
        '**Chuẩn bị trước (prewarm):** sau khi nhận ảnh xem trước đúng vị trí tua, Rush mới đợi ít nhất '
        '20 ms rồi có thể chuẩn bị phiên phát nền ở trạng thái tạm dừng. Khi nhấn Space, Rush dùng lại '
        'phiên còn hiệu lực nếu đã sẵn sàng, nếu không thì khởi động bình thường. Thời gian chuẩn bị '
        'trước khi nhấn không nằm trong độ trễ đo được.', ''])
    rows = []
    for app, label in APPS.items():
        groups = []
        if app != 'before':
            fresh = data[filename(app, 'play')]
            cfg = fresh['config']
            if (fresh.get('setup') or fresh.get('seek') or fresh.get('step') or cfg.get('start') is not None
                    or fresh.get('initial_frame', 0) != 0):
                warnings.append(f'{label}: phiên phát riêng có đặt trước hoặc không bắt đầu ở ID 0; không coi là lạnh.')
            plays = fresh['play']
            groups.extend([('Lần đầu', plays[:1], 1), ('Tiếp tục', plays[1:], cfg.get('plays', 3) - 1)])
        gui = data[filename(app, 'gui')]
        groups.append(('Sau tua', gui['play'], gui['config'].get('plays', 3)))
        for mode, trials, planned in groups:
            rows.append([label, mode, f'{len(trials)}/{planned}', first(trials, 'first_frame_ms'),
                         stats(trials, 'first_frame_ms'), stats(trials, 'visible_fps'),
                         count(trials, 'timeout') if trials else '—',
                         sum(t.get('drops', 0) for t in trials) if trials else '—'])
    table(lines, ['Bản', 'Phiên', 'Đo/kế hoạch', 'Đầu nhóm (ms)', 'Trễ (ms)', 'FPS', 'Hết hạn', 'Tổng ID bỏ qua'], rows)


def confirmation(lines, data, warnings):
    """Keep the paired post-seek repeats independent of the original GUI sessions."""
    if not all(name in data for name in CONFIRM.values()):
        return
    rows = []
    expected = {'start': 1, 'plays': 10, 'seeks': 0, 'steps': 0}
    timing = ('seconds', 'play_seconds', 'tolerance', 'timeout_ms', 'settle_ms', 'poll_ms', 'delay')
    reference = data[CONFIRM['after']]['config']
    for app, name in CONFIRM.items():
        doc = data[name]
        cfg, trials = doc['config'], doc['play']
        if (any(cfg.get(k) != v for k, v in expected.items()) or doc.get('seek') or doc.get('step')
                or len(trials) > 10 or cfg.get('play_seconds', 2) != 2
                or any(cfg.get(k) != reference.get(k) for k in timing)):
            warnings.append('Không so sánh hai phiên bổ sung vì thông số đo không khớp.')
            return
        rows.append([APPS[app], f'{len(trials)}/10', first(trials, 'first_frame_ms'),
                     hits(trials, 'first_frame_ms'), stats(trials, 'first_frame_ms'),
                     stats(trials, 'visible_fps'), count(trials, 'timeout') if trials else '—'])
    lines.extend(['### Đo bổ sung: phát sau khi tua', '',
        'Mỗi bản có 10 lượt dự kiến với `--start 1 --plays 10 --seeks 0 --steps 0`. '
        'Chỉ đặt lại điểm phát khi cần, không chạy chuỗi tìm và bước khung trước đó. '
        'Đây là thống kê mô tả riêng, không gộp với hoặc thay thế các lượt ở trên.', ''])
    table(lines, ['Bản', 'Đo/kế hoạch', 'Lượt đầu (ms)', 'Số mẫu trễ', 'Trễ khung đầu (ms)',
                  'FPS hiển thị', 'Hết hạn'], rows)


def interactions(lines, data):
    lines.extend(['## Tìm và bước khung', '',
        'Mỗi phiên GUI tìm 12 điểm trên 17 giây, rồi bước phải 10 lần. Đổi ID chưa chắc đã tới đích. '
        'Tìm cho phép ±2 khung; bước yêu cầu đúng +1. Đích phải khác ID ban đầu và xuất hiện trong 1250 ms. '
        'Độ đúng đọc riêng sau khi đợi thêm 170 ms, nên có thể vừa đúng vừa hết hạn.', ''])
    seek, drag, edit = [], [], []
    for app, label in APPS.items():
        gui = data[filename(app, 'gui')]
        for test, title in [('seek', 'Tìm'), ('step', 'Bước')]:
            trials = gui[test]
            seek.append([label, title, len(trials), first(trials, 'target_ms'), stats(trials, 'change_ms'),
                         stats(trials, 'target_ms'), len(trials) - hits(trials, 'change_ms'),
                         count(trials, 'timeout'), count(trials, 'correct')])
        trials = data[filename(app, 'drag')]['drag']
        drag.append([label, len(trials), stats(trials, 'updates'), stats(trials, 'unique_frames'),
                     first(trials, 'release_ms'), stats(trials, 'release_ms'), hits(trials, 'release_ms'),
                     count(trials, 'timeout'), count(trials, 'stale_target'), count(trials, 'correct')])
        record = data[filename(app, 'edit')]
        cfg = record['config']
        for key, title in [('S', 'Cắt'), ('CTRL+Z', 'Hoàn tác')]:
            samples = [s for s in record['samples'] if s['key'] == key]
            settled = sum(s.get('settled_pixels') is not None and
                          ((s['settled_pixels'] >= cfg.get('threshold', 8)) == (key == 'S')) for s in samples)
            edit.append([label, title, f"{len(samples)}/{cfg.get('cycles', 10)}", first(samples, 'latency_ms'),
                         stats(samples, 'latency_ms'), count(samples, 'timeout'),
                         len(samples) - hits(samples, 'latency_ms'), settled])
    table(lines, ['Bản', 'Thao tác', 'Lượt', 'Đích lần 1 (ms)', 'Đổi ID (ms)', 'Đích (ms)',
                  'Không đổi', 'Hết hạn', 'Đúng cuối'], seek)
    lines.extend(['## Kéo trên thước thời gian', '',
        'Ba lượt kéo từ giây 1 đến 12, mỗi lượt 2 giây. Khi giữ chuột, chỉ đếm thay đổi ở giữa, '
        'bỏ ID cũ và hai vùng đầu mút. Sau khi thả, đích phải mới: nếu đã ở đích thì phải thấy rời đi '
        'rồi quay lại. 0 ms là đã tới đích mới khi thả; ID cũ đứng yên không được tính. '
        'Đúng cuối vẫn độc lập với hạn 1250 ms.', ''])
    table(lines, ['Bản', 'Lượt', 'Cập nhật khi giữ', 'ID khác nhau', 'Thả lần 1 (ms)', 'Sau thả (ms)',
                  'Đích mới', 'Hết hạn', 'Kẹt ở đích cũ', 'Đúng cuối'], drag)
    lines.extend(['## Cắt và hoàn tác', '',
        'Đo riêng Rush mới và Shotcut trên một clip (`rush-single.json` và `single.mlt`). Từ phím S hoặc Ctrl+Z đến khi '
        'ít nhất 8 điểm ảnh trong vùng đo thay đổi; hoàn tác còn phải về gần ảnh gốc. Kiểm tra lại sau 200 ms. '
        'Vùng đo khác theo giao diện; đây không phải thời gian ghi tệp. Hết hạn 2 giây hoặc lỗi sẽ dừng phiên.', ''])
    table(lines, ['Bản', 'Thao tác', 'Đo/kế hoạch', 'Lần 1 (ms)', 'Trễ (ms)', 'Hết hạn', 'Thiếu độ trễ', 'Duy trì đúng'], edit)


def exports(lines, data):
    lines.extend(['## Xuất H.264 NVENC', '',
        'MP4 1080p30, preset p5, QP 18, AAC stereo 48 kHz 320 kb/s. **Rush** tính từ khi Studio yêu cầu '
        'xuất đến khi hoàn tất, sau khi mở dự án và có ảnh xem trước. **MLT** tính toàn bộ tiến trình '
        '`melt` đi kèm Shotcut, không phải thời gian bấm xuất trong giao diện Shotcut. Kiểm định chạy riêng.', '',
        'FPS xuất = 600 / số giây. Chỉ tính các lượt xuất có thời gian hợp lệ. **Nếu kiểm định không đạt, '
        'thời gian chỉ để tham khảo**, không chứng minh hai đầu ra tương đương. Không dùng thời gian tiến trình '
        'thất bại thay cho thời gian xuất. Sai lệch âm thanh ở một cửa sổ kiểm tra không đủ để kết luận '
        'âm thanh lệch đồng bộ với hình trong toàn bộ video.', ''])
    rows, notes = [], []
    runs = [r for tag in ('before', 'after') for r in data[f'render-{tag}.json']['runs']]
    for engine, label in ENGINES.items():
        attempts = [r for r in runs if r['engine'] == engine]
        timed = [r for r in attempts if not r.get('error')]
        passed = count(timed, 'validated')
        failed = sum(r.get('validated') is False for r in timed)
        rows.append([label, f'{len(attempts)}/3', len(attempts) - len(timed),
                     ', '.join(fmt(r['seconds']) for r in timed) or '—', stats(timed, 'seconds'),
                     pair(600 / r['seconds'] for r in timed), f'{passed} / {failed} / {len(timed)-passed-failed}'])
        details = {}
        for r in attempts:
            messages = []
            if r.get('error'):
                messages.append(f"{r['error']} (mã thoát {fmt(r.get('exit_code'))})")
            if r.get('sequence_ok') is not None:
                status = 'đúng' if r['sequence_ok'] else 'sai'
                messages.append(f"{r['decoded_frames']}/{r['expected_frames']} khung, thứ tự ID {status}")
            if 'audio_seconds' in r:
                messages.append(f"âm thanh {r['audio_seconds']:.6f} s, nguồn {r['reference_seconds']:.6f} s")
            for mismatch in r['audio_mismatches']:
                messages.append(f"kênh {mismatch['channel']} lệch tín hiệu ở {mismatch['windows']} cửa sổ 100 ms, "
                                f"lần đầu tại {mismatch['first_s']:g} s")
            if r.get('audio_duration_error'):
                messages.append('thời lượng âm thanh ngoài ngưỡng')
            if not r.get('error'):
                messages.append({True: 'đạt', False: 'KHÔNG ĐẠT', None: 'chưa kiểm định'}[r.get('validated')])
            details.setdefault('; '.join(messages), []).append(str(r['trial']))
        for detail, numbers in details.items():
            notes.append(f"- **{label}**, lượt {', '.join(numbers)}: {detail}.")
    table(lines, ['Bộ xuất', 'Thử/kế hoạch', 'Lỗi xuất', 'Từng lượt (s)', 'Thời gian (s)', 'FPS',
                  'Kiểm định: đạt / trượt / chưa rõ'], rows)
    lines.extend(notes)
    for tag in ('before', 'after'):
        if data[f'render-{tag}.json']['validation_retry']:
            lines.append(f'- {APPS[tag]}: kiểm định lại các tệp đã xuất, không cộng thêm lượt đo thời gian.')
    lines.append('')


def build(sources):
    """Transform the required measurements and, only as a pair, the extra sessions."""
    data = {name: clean(name, sources[name]) for name in INPUTS}
    if all(name in sources for name in CONFIRM.values()):
        data.update({name: clean(name, sources[name]) for name in CONFIRM.values()})
    raw = {'hardware': {'cpu': CPU, 'gpu': GPU}, 'versions': VERSIONS.copy(),
           'suite': SUITE.copy(), 'measurements': data}
    lines = ['# Hiệu năng dựng video: Video Editor Rush và Shotcut', '',
        f'**Máy đo:** {CPU} · {GPU} · Windows. [Dữ liệu từng lượt]({RAW})', '',
        f"**Phiên bản:** Rush gốc (bản làm việc {VERSIONS['before']}), Rush mới ({VERSIONS['after']}) "
        f"và Shotcut {VERSIONS['shotcut']}. Các phiên đo diễn ra vào những thời điểm khác nhau, "
        'không chạy chồng lên nhau. Tải nền và trạng thái bộ nhớ đệm có thể khác nhau giữa các phiên.', '',
        f"**Bộ kiểm thử Rush đã ghi nhận:** {SUITE['passed']} bài đạt, {SUITE['ignored']} bài bỏ qua. "
        'Đây không phải số lượt đo hiệu năng hoặc kết quả kiểm định tệp xuất.', '',
        'Cùng một nguồn tổng hợp 1920×1080, 30 FPS, 20 giây (600 khung), chia thành 20 đoạn liền nhau '
        'trên V1 với âm thanh stereo nhúng. Rush có thể gộp các đoạn khi đủ điều kiện. Kết quả không đại diện '
        'cho mọi dự án, đặc biệt là nhiều nguồn, nhiều lớp hay hiệu ứng.', '',
        'Rush mới có thể dùng **proxy giảm độ phân giải** (tối đa 480×270) cho xem trước tương tác. '
        'Khi chưa có ảnh trong bộ đệm, Rush dựng ảnh theo cách thông thường. Lần đầu có thể chậm hoặc '
        'hết hạn. Phép đo không đếm trực tiếp số lần trượt bộ đệm, không đảm bảo chất lượng xem trước '
        'ngang nhau và không dùng proxy để xuất.', '',
        'Đo **ID khung nhìn thấy** trên màn hình, không phải khung giải mã. Lấy mẫu có thể bỏ lỡ khung; '
        'vùng tối hoặc ảnh mờ có thể bị đọc thành ID 0. Chênh lệch ID không nhất thiết là rớt khung thực.', '',
        '**Cách đọc:** các cặp số đo là **trung vị / p95** (hạng ⌈0,95 × n⌉). Giữ số 0, bỏ giá trị thiếu '
        'khỏi phân vị nhưng vẫn báo lỗi và hết hạn. Dấu — là không có số đo. Ít lượt thì p95 thường là giá trị lớn nhất.', '']
    warnings = []
    for name, doc in data.items():
        if doc.get('error'):
            warnings.append(f"`{name}`: {doc['error']}.")
        if doc.get('play_stopped'):
            warnings.append(f'`{name}`: không thấy phát trong cửa sổ đo, dừng và không thử lại.')
        if any(s.get('timeout') or not s.get('correct') for s in doc.get('setup', [])):
            warnings.append(f'`{name}`: có lần đặt điểm phát hết hạn hoặc sai đích.')
    playback(lines, data, warnings)
    confirmation(lines, data, warnings)
    interactions(lines, data)
    exports(lines, data)
    if warnings:
        lines.extend(['## Lỗi và giới hạn của các phiên đo', '', *('- ' + w for w in warnings), ''])
    return '\n'.join(lines), raw


def main():
    missing = [name for name in INPUTS if not (HERE / name).is_file()]
    if missing:
        raise SystemExit('Thiếu dữ liệu: ' + ', '.join(missing))
    names = list(INPUTS)
    if all((HERE / name).is_file() for name in CONFIRM.values()):
        names.extend(CONFIRM.values())
    sources = {name: json.loads((HERE / name).read_text(encoding='utf-8-sig')) for name in names}
    markdown, raw = build(sources)
    payload = json.dumps(raw, indent=2, ensure_ascii=False, allow_nan=False) + '\n'
    DIST.mkdir(parents=True, exist_ok=True)
    (DIST / RAW).write_text(payload, encoding='utf-8')
    (DIST / REPORT).write_text(markdown, encoding='utf-8')
    print(f'target/dist/{REPORT}\ntarget/dist/{RAW}')


if __name__ == '__main__':
    main()
