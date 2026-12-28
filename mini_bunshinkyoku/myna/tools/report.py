#!/usr/bin/env python3
"""Make a cue sheet from a bounded, operation-only tape using the actual Blood learner."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

STUDIO = Path(__file__).resolve().parents[2] / 'target/myna/mini_bunshinkyoku'
OP = '待機 形 色 組立 位置 回転 照明 カメラ 更新 描画 変換 線 効果'.split()
ACTOR = ['不明', 'Mac', 'PC']
RELATION = ['', '　取り付けた部品を位置決め', '　取り付け先の本体を位置決め']


def clock(frame):
    """Frame 1 starts at zero. Last digit pair is a 0-based frame within the second."""
    second, sub = divmod(frame-1, 30)
    minute, second = divmod(second, 60)
    return f'{minute:02d}:{second:02d}.{sub:02d}'


def need(cond, why):
    if not cond:
        raise ValueError(why)


def name(row, *keys):
    return ' → '.join(OP[row[k]] for k in keys if row[k])


def audit(exe, tape):
    size = tape.stat().st_size
    need(size > 0 and not size % 48, 'empty tape or truncated header')
    with tape.open('rb') as src, subprocess.Popen(
            [exe.resolve(), '--audit'], stdin=src, stdout=subprocess.PIPE) as process:
        try:
            n = 0
            for n, line in enumerate(process.stdout, 1):
                row = json.loads(line)
                need(row['frame'] == n, f'frame discontinuity at {n}')
                yield row
            need(process.wait() == 0, 'invalid MYNA/1 stream or incompatible executable')
            need(n * 48 == size, 'tape changed during audit')
        finally:
            if process.poll() is None:
                process.kill()


def summarize(rows, emit):
    last = None
    focus = None
    held = 0
    pick = None
    cut = 0
    for r in rows:
        n = r['frame']
        need(r['observed'] == r['provisional'] + r['retained'] + r['rolled_back'],
             f'unbalanced take at {n}')
        need(r['on_air'] <= r['tested'] and r['hits'] <= r['matched']
             and r['order_only'] + r['frequency_only'] <= r['disagreed'] <= r['paired'],
             f'inconsistent totals at {n}')
        need(r['memory_help'] + r['memory_harm'] <= r['memory_split'] <= r['memory_shared']
             and r['memory_both'] <= r['memory_shared'] - r['memory_split']
             and r['memory_extra_hits'] <= r['memory_extra']
             and r['memory_silent_hits'] <= r['memory_silent']
             and r['memory_shared'] + r['memory_extra'] <= r['tested'],
             f'inconsistent memory counts at {n}')
        if last is not None:
            for key in ('on_air','hits','observed','rolled_back','retained','lost','tested','matched'):
                need(r[key] >= last[key], f'counter went backwards at {n}')
        if r['on_air'] > (last['on_air'] if last else 0):
            # The previous 36 visible frames must all have shown the same actual
            # forecast. A protected screen or a cut does not count as a display.
            need(held >= 36 and last['shown'] == held and last['visible']
                 and last['actor'] == r['last_editor'] and r['on_air'] == last['on_air'] + 1,
                 f'unannounced verdict at {n}')
            got = r['last_answer']
            hit = got == last['bet']
            need(1 <= got < len(OP) and r['hits'] == last['hits'] + int(hit),
                 f'answer mismatch at {n}')
            emit(f'{clock(n-held)} → {clock(n)}  {ACTOR[last["actor"]]}  '
                 f'{name(last,"a","b")} の次を {OP[last["bet"]]} と予告'
                 f'　過去 {last["support"]}/{last["opportunities"]}'
                 f'　実際は {OP[got]}　{"的中" if hit else "外れ"}{RELATION[r["last_relation"]]}')
        elif last:
            need(r['hits'] == last['hits'], f'win without forecast at {n}')
        if r['bet']:
            pick_now = tuple(r[k] for k in ('actor','a','b','bet','support','opportunities'))
            need(r['visible'] and not any(r[k] for k in ('collecting','replay','intro','answer','correction'))
                 and r['bet'] == r['forecast'], f'prediction under another card at {n}')
            held = 1 if pick_now != pick else held + 1
            pick = pick_now
        else:
            held, pick = 0, None
        need(r['shown'] == held, f'bad reading time at {n}')
        now = None
        if r['visible'] and not r['answer']:
            if r['intro']:
                now = '国旗を描いた初稿の再演'
            elif r['correction']:
                what = {25:'検品で没',26:'書き直し',27:'中断'}[r['reason']]
                now = f'{what}　学習から {r["discarded"]} 手を取り消し'
            elif r['replay']:
                if r['part_count'] >= 2:
                    run = name(r,'part_a','part_b','part_next')
                    now = f'同一変数を使った三手 {run} が {r["part_count"]} 回。目の模型でも１手抜いてみる'
                else:
                    now = f'再演　{name(r,"motif_a","motif_b","motif_next")}　{r["motif_n"]} 回'
            elif r['contrast']:
                before,after,got = r['contrast_fresh'],r['contrast_old'],r['contrast_actual']
                need(before and after and before != after and got in (before,after)
                     and r['contrast_step'] <= r['observed'],f'bad comparison at {n}')
                now = (f'振り返り　第{r["contrast_step"]}手　今回だけなら {OP[before]}'
                       f'　過去も使うと {OP[after]}　実際は {OP[got]}')
            elif r['lesson']:
                all_ = r['miss_total']
                source = '予告の外れ' if r['televised'] else '画面で予告しなかった例外'
                now = (f'{source}　{name(r,"miss_a","miss_b")} の次'
                       f'　{OP[r["miss_bet"]]} {r["miss_n"]}/{all_} → {r["miss_n"]}/{all_+1}'
                       f'　{OP[r["instead"]]} {r["instead_n"]}/{all_} → {r["instead_n"]+1}/{all_+1}')
            elif r['collecting'] and r['held_c']:
                now = f'観察済みの手順　{name(r,"held_a","held_b","held_c")}'
        if now != focus:
            if now:
                emit(f'{clock(n)}  {now}')
            focus = now
        if r['lost'] > cut:
            emit(f'{clock(n)}  観察が途切れた。前後はつながない')
            cut = r['lost']
        last = r
    need(last is not None, 'no audit frames')
    return last


def video_check(path, frames):
    out = subprocess.check_output(['ffprobe','-v','error','-select_streams','v:0',
        '-show_entries','stream=nb_frames,width,height,avg_frame_rate','-of','json',
        str(path.resolve())],timeout=30)
    stream = json.loads(out)['streams'][0]
    need(stream['width']==1280 and stream['height']==720 and stream['avg_frame_rate']=='30/1'
         and int(stream['nb_frames'])==frames, 'video format or frame count mismatch')


def main(args):
    print('硝子の九官鳥　　記録の再生')
    print('時刻は 分:秒.フレーム。毎秒30コマ。予告は36コマ以上、連続して表示したものを集計。')
    print('同じ手順が出た回数は描き手別。没案の予告も記録に残る。\n')
    s = summarize(audit(args.studio,args.tape), print)
    if args.video:
        video_check(args.video,s['frame'])
        print(f'\n映像と記録はともに {s["frame"]} フレーム')
    else:
        print(f'\n記録は {s["frame"]} フレーム。映像の長さは未照合')
    print('観察 {observed} 手　学習に残った手 {retained}　検品待ち {provisional}　'
          '取り消し {rolled_back}　中断記号 {lost}'.format(**s))
    print('画面での予告　{hits}/{on_air}'.format(**s) if s['on_air'] else '画面で採点できた予告なし')
    print('高速の手も含む内部予測　{matched}/{tested}'.format(**s) if s['tested'] else '内部予測なし')
    print('両方が予想できた同じ {paired} 手で、順番を使うと {ordered_hits} 手、'
          '出現回数だけだと {frequency_hits} 手が的中'.format(**s))
    print('予想が分かれた {disagreed} 手のうち、順番だけ的中 {order_only}、'
          '回数だけ的中 {frequency_only}、どちらも外れ '.format(**s)
          + str(s['disagreed']-s['order_only']-s['frequency_only']))
    if s['memory_extra'] or s['memory_silent'] or s['memory_split']:
        print('過去の記憶と今回だけの比較。検品前も含む。途中参加の回を除く。')
        print('両方が予測した {memory_shared} 手　両方が的中 {memory_both}　'
              '過去を使って的中 {memory_help}　逆に外れ {memory_harm}'.format(**s))
        for case,word in [('memory_extra','過去あり'),('memory_silent','今回だけ')]:
            if s[case]:
                print(f"{word} の側だけが答えた手の正解数　{s[case+'_hits']}/{s[case]}")
    print('採点対象は次に分類できた描画操作。内心や作品の出来は判定しない。')


if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('tape', type=Path)
    ap.add_argument('--studio', type=Path, default=STUDIO)
    ap.add_argument('--video', type=Path, help='optional local MP4 for a duration cross-check')
    try:
        main(ap.parse_args())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as e:
        sys.exit(f'replay failed: {e}')
