"""Offline station preparation. Run once with the private bank interpreter."""
import os,sys,json,tempfile,time
from pathlib import Path
os.umask(0o077)
root=Path(os.environ['NUKUMI_PRIVATE_VOICE_DIR']).resolve()
sys.path.insert(0,str(root))
import maxi2 as mx

# Recombine recurring clauses. Never read or retain broadcast logs.
lines=[
'はいどうも、こちらからお届けします。','ここで、今日の流れを振り返ります。',
'お題は、こちらです。','ボケはマック、準備はできましたか。',
'ボケはピーシー、早速いきましょう。','ただいま、確認しています。',
'今の答えは、どうでしょう。','次のお題は、何でしょうか。',
'視聴者さんから、質問が来ています。','それでは、まいりましょう。',
'続いて、次のお題にいきましょう。','今回は、ツッコミはピーシーです。',
'後半は、ツッコミはマックです。','さて、視聴者さんからのお題です。',
'皆さん、ありがとうございました。','今日は、どうでしたか。',
'このあと、結果を発表します。','次は、二人の答えを聞いてみましょう。',
'いよいよ、次のお題に進みます。','お待たせしました、集計しています。',
'こちらは、どうですか。','続きまして、お便りが届きました。',
'このあとは、漫才を始めましょう。','最後に、拍手でお迎えください。',
'お二人とも、よろしくお願いします。','皆さん、もう一度お願いします。',
'それでは、少しお待ちください。','今日は、最後までお付き合いください。',
'ここまでの得点を確認してから、発表します。','今夜も最後までお付き合いいただき、感謝します。',
'もう一回だけ、お聞きください。','ここで次のお題にいきましょう。']
def build():
    engine=mx.ak.Engine()
    style=int(os.environ.get('NUKUMI_STYLE','69'))
    extra={}
    for i,text in enumerate(lines):
        q=engine.create_audio_query(text,style)
        mx.learn(extra,mx.ak.rows(q.accent_phrases),mx.ak.audio(engine.synthesis(q,style)),i)
        time.sleep(1)
    records=[[k,c,i,a,b,x.tobytes().hex()] for k,pool in extra.items() for c,i,a,b,x in pool]
    if len({r[2] for r in records})!=len(lines):raise ValueError('incomplete')
    return records
def save(records):
    path=root/'clauses.json'
    with tempfile.NamedTemporaryFile(mode='w',dir=root,delete=False) as f:
        json.dump(records,f,separators=(',',':'))
    tmp=Path(f.name)
    try:
        if tmp.stat().st_size>32*1024*1024:raise ValueError('size')
        os.link(tmp,path)
    finally:tmp.unlink()
    print('clauses ready',len(records))
if __name__=='__main__':
    if not (root/'credit.txt').is_file() or not (root/'units.json').is_file():raise SystemExit('base missing')
    if (root/'clauses.json').exists():raise SystemExit('already prepared')
    save(build())
