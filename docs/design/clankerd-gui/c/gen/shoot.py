#!/usr/bin/env python3
"""shoot.py [page ...]: full-height 1400px screenshots into c/shots/, plus a report of
clipped or overflowing boxes and overlapping callouts measured in headless Chromium."""
import re, subprocess, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CHROME = ['/usr/bin/chromium', '--headless', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1']
PROBE = '''<script>
const out=[];
const name=e=>(e.closest('.wf-story')?.id||'index')+' '+e.tagName+'.'+(e.getAttribute('class')||'')+' "'+e.textContent.trim().slice(0,40)+'"';
for(const e of document.querySelectorAll('.NSWindow *, .NSScreen *')){
  if(e.clientWidth && e.scrollWidth>e.clientWidth+2 && !e.matches('.NSProgressIndicator,.NSTextField,.mk,.stack')) out.push('overflow-x '+(e.scrollWidth-e.clientWidth)+'px '+name(e));
}
for(const w of document.querySelectorAll('.wf-frame')){
  const r=w.getBoundingClientRect();
  for(const e of w.querySelectorAll('.NSWindow,.NSAlert,.NSMenu,.NSSheet')){const q=e.getBoundingClientRect();
    if(q.right>r.right+2||q.left<r.left-2) out.push('outside-frame '+name(e));
    const s=e.closest('.NSWindow'); if(s&&s!==e&&q.bottom>s.getBoundingClientRect().bottom+2) out.push('below-window '+name(e));}
}
const p=document.createElement('pre');p.id='probe';
p.textContent='H='+document.documentElement.scrollHeight+'\\nW='+document.documentElement.scrollWidth+'\\n'+out.join('\\n');document.body.append(p);
</script>'''

if __name__ == '__main__':
    pages = sys.argv[1:] or ['index', 's02', 's08', 's10']
    for page in pages:
        src = ROOT / f'{page}.html'
        tmp = ROOT / f'.probe-{page}.html'
        tmp.write_text(src.read_text().replace('</body>', PROBE + '</body>'))
        try:
            dom = subprocess.run(CHROME + ['--window-size=1400,900', '--dump-dom', tmp.as_uri()], capture_output=True, text=True, check=True).stdout
        finally:
            tmp.unlink()
        report = re.search(r'<pre id="probe">(.*?)</pre>', dom, re.S).group(1).split('\n')
        h = int(report[0][2:])
        print(f'== {page}: height {h}, width {report[1][2:]}, {len([l for l in report[2:] if l])} layout findings')
        for line in report[2:]:
            if line: print('  ' + line)
        subprocess.run(CHROME + [f'--window-size=1400,{h}', f'--screenshot={ROOT}/shots/{page}.png', src.as_uri()], capture_output=True, check=True)
