import json, re, os
OUT='/tmp/ob3/project'
G=json.load(open('/tmp/geo/globe.json'))
LIME='#C7F41A'
FONT='<link rel="preconnect" href="https://fonts.googleapis.com"><link href="https://fonts.googleapis.com/css2?family=Outfit:wght@500;600&family=Manrope:wght@400;500;600;700&family=Noto+Sans+Arabic:wght@500;600&display=swap" rel="stylesheet">'
CSS='''
body{margin:0;background:#070907}
.win{position:relative;width:880px;height:580px;overflow:hidden;border-radius:14px;background:radial-gradient(130% 100% at 22% 0%,#151C16 0%,#0D120E 48%,#090C0A 100%);font-family:Manrope,sans-serif;color:#F2F5EF;-webkit-font-smoothing:antialiased}
.win:after{content:"";position:absolute;inset:0;border-radius:14px;box-shadow:inset 0 0 0 1px rgba(255,255,255,.07),inset 0 1px 0 rgba(255,255,255,.05);pointer-events:none}
.art{position:absolute;inset:0;pointer-events:none}
.h1{position:absolute;margin:0;font-family:Outfit,sans-serif;font-weight:600;font-size:34px;line-height:1.22;letter-spacing:-.01em;color:#F4F7F1;text-wrap:balance}
.sub{position:absolute;margin:0;font-size:17px;line-height:1.5;color:rgba(242,245,239,.62)}
.back,.next{position:absolute;bottom:40px;height:48px;border-radius:24px;display:flex;align-items:center;justify-content:center;gap:8px;font-size:17px;font-weight:600;text-decoration:none;transition:filter .15s ease-out,transform .1s ease-out,opacity .2s ease-out}
.back{left:48px;width:136px;color:#F2F5EF;background:rgba(255,255,255,.035);border:1px solid rgba(255,255,255,.15);box-shadow:inset 0 1px 0 rgba(255,255,255,.05)}
.next{right:46px;width:162px;color:#0E1A05;background:linear-gradient(180deg,#D6F955 0%,#BFEB1E 100%);box-shadow:0 0 28px rgba(199,244,26,.22),0 6px 18px rgba(0,0,0,.35),inset 0 1px 0 rgba(255,255,255,.45)}
.next.off{background:rgba(255,255,255,.07);color:rgba(242,245,239,.38);box-shadow:inset 0 0 0 1px rgba(255,255,255,.06);cursor:default}.next.off svg{color:rgba(242,245,239,.38)!important}
.back:hover{background:rgba(255,255,255,.06)}.next:hover{filter:brightness(1.05)}
.back:active,.next:active{transform:scale(.97)}
a:focus-visible,.card:focus-visible{outline:2px solid #C7F41A;outline-offset:3px}
.card{position:absolute;box-sizing:border-box;border-radius:16px;background:linear-gradient(180deg,rgba(255,255,255,.045),rgba(255,255,255,.025));border:1px solid rgba(255,255,255,.075);box-shadow:inset 0 1px 0 rgba(255,255,255,.04);cursor:pointer;transition:background-color .2s ease-out,border-color .2s ease-out,box-shadow .2s ease-out}
.card:hover{border-color:rgba(255,255,255,.14)}
.card.on{background:linear-gradient(180deg,rgba(199,244,26,.13),rgba(129,206,37,.06));border:1.5px solid rgba(199,244,26,.72);box-shadow:0 0 0 4px rgba(199,244,26,.05),0 0 30px rgba(199,244,26,.10),inset 0 1px 0 rgba(222,255,120,.10)}
.ct{font-size:18px;font-weight:600;color:#F4F7F1;letter-spacing:-.005em}
.cd{font-size:14px;color:rgba(242,245,239,.56);margin-top:5px}
.ic{color:rgba(242,245,239,.78)}.on .ic{color:#C7F41A;filter:drop-shadow(0 0 6px rgba(199,244,26,.45))}
@media (prefers-reduced-motion:reduce){*{transition:none!important;animation:none!important}}
'''
def page(title, body, extra_css='', logic='return {};', interactive_note=''):
    return f'''<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{title}</title>
<script src="./support.js"></script>
</head>
<body>
<x-dc>
<helmet>
{FONT}
<style>{CSS}{extra_css}</style>
</helmet>
<div class="win">
{body}
</div>
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{{"$preview":{{"width":880,"height":580}}}}'>
class Component extends DCLogic {{
renderVals() {{
{logic}
}}
}}
</script>
</body>
</html>
'''

def lights():
    return '<svg class="art" width="880" height="580"><circle cx="33" cy="32" r="6.5" fill="#FF5F57"></circle><circle cx="58" cy="32" r="6.5" fill="#FEBC2E"></circle><circle cx="83" cy="32" r="6.5" fill="#28C840"></circle></svg>'

def steps(active):
    # 5 steps; active index 0..4, active=5 means all done
    xs=[296+i*72 for i in range(5)]; y=44
    s='<svg class="art" width="880" height="580"><defs><linearGradient id="stub" x1="0" x2="1"><stop offset="0" stop-color="#C7F41A"></stop><stop offset="1" stop-color="#C7F41A" stop-opacity="0"></stop></linearGradient><filter id="sg" x="-2" y="-2" width="5" height="5"><feGaussianBlur stdDeviation="3.5"></feGaussianBlur></filter></defs>'
    for i in range(4):
        x0,x1=xs[i]+9,xs[i+1]-9
        done = i < active
        s+=f'<rect x="{x0}" y="{y-1.5}" width="{x1-x0}" height="3" rx="1.5" fill="{"#C7F41A" if done else "rgba(255,255,255,0.10)"}"></rect>'
        if i==active and active<5:
            s+=f'<rect x="{x0}" y="{y-1.5}" width="30" height="3" rx="1.5" fill="url(#stub)"></rect>'
    for i,x in enumerate(xs):
        if i==active and active<5:
            s+=f'<rect x="{x-8}" y="{y-8}" width="16" height="16" rx="4" fill="#C7F41A" opacity="0.55" filter="url(#sg)" transform="rotate(45 {x} {y})"></rect>'
            s+=f'<rect x="{x-7}" y="{y-7}" width="14" height="14" rx="3.5" fill="#C7F41A" transform="rotate(45 {x} {y})"></rect>'
            s+=f'<rect x="{x-2.5}" y="{y-2.5}" width="5" height="5" rx="1.2" fill="#0E1A05" opacity="0.35" transform="rotate(45 {x} {y})"></rect>'
        elif i<active:
            s+=f'<circle cx="{x}" cy="{y}" r="6.5" fill="#C7F41A"></circle>'
        else:
            s+=f'<circle cx="{x}" cy="{y}" r="5.5" fill="#2C322D" stroke="rgba(255,255,255,0.10)" stroke-width="1"></circle>'
    return s+'</svg>'

def icon(paths, size=24, sw=1.8, extra=''):
    return f'<svg class="ic" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round" {extra}>{paths}</svg>'
I=dict(
 moon='<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"></path>',
 bell='<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"></path><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"></path>',
 grid='<rect x="3.5" y="3.5" width="7" height="7" rx="1.6"></rect><rect x="13.5" y="3.5" width="7" height="7" rx="1.6"></rect><rect x="13.5" y="13.5" width="7" height="7" rx="1.6"></rect><rect x="3.5" y="13.5" width="7" height="7" rx="1.6"></rect>',
 locate='<circle cx="12" cy="12" r="7"></circle><circle cx="12" cy="12" r="2.6" fill="currentColor"></circle><path d="M2 12h3M19 12h3M12 2v3M12 19v3"></path>',
 search='<circle cx="11" cy="11" r="7"></circle><path d="m20.5 20.5-4.5-4.5"></path>',
 chev='<path d="m9 18 6-6-6-6"></path>',
 arrow='<path d="M5 12h14M13 6l6 6-6 6"></path>',
 indicator='<path d="M3 5h5.5M15.5 5H21"></path><path d="M8.5 5h7l-2.7 4.4a.95.95 0 0 1-1.6 0Z"></path><path d="M12 14v6" opacity=".55"></path><circle cx="12" cy="13" r="1" fill="currentColor"></circle>',
 time='<rect x="2.5" y="7.5" width="19" height="9" rx="4.5"></rect><circle cx="7" cy="12" r="2"></circle><path d="M11.5 12h6"></path>',
 prayer='<rect x="3.5" y="4.5" width="17" height="15" rx="3"></rect><path d="M7.5 9.5h6M7.5 13.5h9"></path>',
 ambient='<rect x="3" y="4" width="18" height="16" rx="3"></rect><rect x="6.5" y="7.5" width="11" height="9" rx="1.5" stroke-dasharray="2 2.2"></rect>',
 immersive='<circle cx="12" cy="12" r="2.4"></circle><circle cx="12" cy="12" r="6"></circle><circle cx="12" cy="12" r="9.5" opacity=".6"></circle>',
 adhan='<path d="M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6a1.4 1.4 0 0 1-1 .4H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.4a1.4 1.4 0 0 1 1 .4l3.4 3.4a.7.7 0 0 0 1.2-.5Z"></path><path d="M15.5 9a4.5 4.5 0 0 1 0 6"></path><path d="M18.6 6a8.5 8.5 0 0 1 0 12"></path>',
 media='<path d="M9 18V5l11-2v13"></path><circle cx="6" cy="18" r="3"></circle><circle cx="17" cy="16" r="3"></circle>',
 water='<path d="M12 21.5a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5S5 12.5 5 14.5a7 7 0 0 0 7 7Z"></path>',
 monitor='<rect x="2.5" y="3.5" width="19" height="13" rx="2"></rect><path d="M8 21h8M12 16.5V21"></path><path d="M6 11h2.5l1.5-3 2.5 5 1.5-2H18"></path>',
 check='<path d="M20 6 9 17l-5-5"></path>',
)

def buttons(back, nxt, label='Next', next_cls=''):
    b=f'<a class="back" href="{back}">Back</a>' if back else ''
    arr=icon(I["arrow"],20,2.2,'style="color:#0E1A05"')
    n=f'<a class="next {next_cls}" href="{nxt}">{label}{arr}</a>'
    return b+n

# ---------- flowing waves ----------
def waves(uid, v=0):
    # v=0 welcome, v=1 done
    dy = 0 if v==0 else 18
    return f'''<svg class="art" width="880" height="580" viewBox="0 0 880 580">
<defs>
<filter id="b6{uid}" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="6"></feGaussianBlur></filter>
<filter id="b18{uid}" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="18"></feGaussianBlur></filter>
<filter id="b40{uid}" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="40"></feGaussianBlur></filter>
<linearGradient id="sail{uid}" x1="0.1" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2E5C27" stop-opacity="0"></stop><stop offset="0.55" stop-color="#2E5C27" stop-opacity="0.30"></stop><stop offset="1" stop-color="#3E7A2C" stop-opacity="0.42"></stop></linearGradient>
<linearGradient id="sailEdge{uid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#9BD83A" stop-opacity="0"></stop><stop offset="0.7" stop-color="#B8EC3A" stop-opacity="0.35"></stop><stop offset="1" stop-color="#C7F41A" stop-opacity="0.7"></stop></linearGradient>
<linearGradient id="back{uid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2B6A22" stop-opacity="0.75"></stop><stop offset="0.5" stop-color="#14361A" stop-opacity="0.75"></stop><stop offset="1" stop-color="#0B160D" stop-opacity="0.9"></stop></linearGradient>
<linearGradient id="front{uid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1F4C1C"></stop><stop offset="0.35" stop-color="#11281328"></stop><stop offset="0.36" stop-color="#112813"></stop><stop offset="1" stop-color="#080D09"></stop></linearGradient>
<linearGradient id="crest{uid}" x1="0" y1="0" x2="1" y2="0"><stop offset="0.35" stop-color="#C7F41A" stop-opacity="0"></stop><stop offset="0.7" stop-color="#C7F41A" stop-opacity="0.55"></stop><stop offset="0.92" stop-color="#E4FF6A" stop-opacity="1"></stop><stop offset="1" stop-color="#C7F41A" stop-opacity="0.8"></stop></linearGradient>
<linearGradient id="crest2{uid}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#81CE25" stop-opacity="0"></stop><stop offset="0.6" stop-color="#9BDC2A" stop-opacity="0.35"></stop><stop offset="1" stop-color="#C7F41A" stop-opacity="0.75"></stop></linearGradient>
<linearGradient id="dark{uid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0E1D10"></stop><stop offset="1" stop-color="#060A07"></stop></linearGradient>
<radialGradient id="pool{uid}" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#C7F41A" stop-opacity="0.55"></stop><stop offset="0.45" stop-color="#81CE25" stop-opacity="0.2"></stop><stop offset="1" stop-color="#3BA831" stop-opacity="0"></stop></radialGradient>
<clipPath id="cb{uid}"><path d="M0,{430+dy} C90,{402+dy} 190,{400+dy} 290,{424+dy} C390,{448+dy} 470,{478+dy} 560,{452+dy} C670,{420+dy} 770,{350+dy} 880,{300+dy} L880,580 L0,580 Z"></path></clipPath>
</defs>
<!-- ambient green haze -->
<ellipse cx="760" cy="{380+dy}" rx="300" ry="170" fill="#3BA831" opacity="0.16" filter="url(#b40{uid})"></ellipse>
<ellipse cx="120" cy="560" rx="260" ry="90" fill="#3BA831" opacity="0.10" filter="url(#b40{uid})"></ellipse>
<!-- tall sail sweeping from the top -->
<path d="M{520 if v==0 else 600},0 C{650 if v==0 else 700},{60+dy} {790},{170+dy} 880,{{s}} L880,0 Z" fill="url(#sail{uid})"></path>
<path d="M{520 if v==0 else 600},0 C{650 if v==0 else 700},{60+dy} {790},{170+dy} 880,{{s}}" fill="none" stroke="url(#sailEdge{uid})" stroke-width="1.2"></path>
<path d="M{520 if v==0 else 600},0 C{650 if v==0 else 700},{60+dy} {790},{170+dy} 880,{{s}}" fill="none" stroke="url(#sailEdge{uid})" stroke-width="8" opacity="0.35" filter="url(#b6{uid})"></path>
<!-- back ribbon -->
<path d="M0,{478+dy} C160,{440+dy} 330,{418+dy} 500,{388+dy} C650,{362+dy} 780,{300+dy} 880,{236+dy} L880,580 L0,580 Z" fill="url(#back{uid})"></path>
<path d="M0,{478+dy} C160,{440+dy} 330,{418+dy} 500,{388+dy} C650,{362+dy} 780,{300+dy} 880,{236+dy}" fill="none" stroke="url(#crest2{uid})" stroke-width="10" filter="url(#b6{uid})" opacity="0.7"></path>
<path d="M0,{478+dy} C160,{440+dy} 330,{418+dy} 500,{388+dy} C650,{362+dy} 780,{300+dy} 880,{236+dy}" fill="none" stroke="url(#crest2{uid})" stroke-width="1.2"></path>
<!-- main front hill -->
<path d="M0,{430+dy} C90,{402+dy} 190,{400+dy} 290,{424+dy} C390,{448+dy} 470,{478+dy} 560,{452+dy} C670,{420+dy} 770,{350+dy} 880,{300+dy} L880,580 L0,580 Z" fill="url(#front{uid})"></path>
<g clip-path="url(#cb{uid})"><ellipse cx="800" cy="{372+dy}" rx="230" ry="70" fill="url(#pool{uid})" transform="rotate(-22 800 {372+dy})"></ellipse><ellipse cx="820" cy="{350+dy}" rx="120" ry="26" fill="#DFFF60" opacity="0.35" filter="url(#b18{uid})" transform="rotate(-24 820 {350+dy})"></ellipse></g>
<path d="M0,{430+dy} C90,{402+dy} 190,{400+dy} 290,{424+dy} C390,{448+dy} 470,{478+dy} 560,{452+dy} C670,{420+dy} 770,{350+dy} 880,{300+dy}" fill="none" stroke="url(#crest{uid})" stroke-width="16" filter="url(#b18{uid})" opacity="0.8"></path>
<path d="M0,{430+dy} C90,{402+dy} 190,{400+dy} 290,{424+dy} C390,{448+dy} 470,{478+dy} 560,{452+dy} C670,{420+dy} 770,{350+dy} 880,{300+dy}" fill="none" stroke="url(#crest{uid})" stroke-width="2"></path>
<path d="M0,{430+dy} C90,{402+dy} 190,{400+dy} 290,{424+dy}" fill="none" stroke="rgba(160,220,90,0.22)" stroke-width="1"></path>
<!-- low front ribbon -->
<path d="M0,{548} C180,{528} 380,{548} 560,{528} C690,{512} 800,{470+dy} 880,{438+dy} L880,580 L0,580 Z" fill="url(#dark{uid})" opacity="0.92"></path>
<path d="M0,548 C180,528 380,548 560,528 C690,512 800,{470+dy} 880,{438+dy}" fill="none" stroke="url(#crest2{uid})" stroke-width="1.2" opacity="0.8"></path>
<path d="M0,548 C180,528 380,548 560,528 C690,512 800,{470+dy} 880,{438+dy}" fill="none" stroke="url(#crest2{uid})" stroke-width="8" opacity="0.35" filter="url(#b6{uid})"></path>
</svg>'''.replace('{s}', str(330 if v==0 else 260))

# ---------- Welcome ----------
def welcome():
    body = waves('w',0) + lights() + '''
<img src="/_blob/2b276f73625810ee3e61b264082a8ae4" alt="Waqt" width="232" height="74" style="position:absolute;left:324px;top:112px"></img>
<div lang="ar" dir="rtl" style="position:absolute;left:0;right:0;top:190px;text-align:center;font-family:'Noto Sans Arabic',sans-serif;font-weight:600;font-size:46px;line-height:1.3;color:#F4F7F1;letter-spacing:0">وقت</div>
<p class="sub" style="left:0;right:0;top:298px;text-align:center;font-size:21px;line-height:1.6;color:rgba(242,245,239,.84)">A thoughtful companion for<br>your prayer, time and daily life.</p>
<a class="next" href="Intro.dc.html" style="left:326px;right:auto;bottom:auto;top:422px;width:228px;height:64px;border-radius:32px;font-size:20px">Get started''' + icon(I['arrow'],22,2.2,'style="color:#0E1A05"') + '</a>'
    return page('Welcome to Waqt', body)

# ---------- Intro ----------
def mosque_scene():
    # silhouette: ground hills, domes, minaret
    sil = '#070D08'
    return f'''<svg class="art" width="880" height="580" viewBox="0 0 880 580">
<defs>
<radialGradient id="disc" cx="0.5" cy="0.78" r="0.75"><stop offset="0" stop-color="#C9E35A" stop-opacity="0.95"></stop><stop offset="0.28" stop-color="#7FB43A" stop-opacity="0.55"></stop><stop offset="0.62" stop-color="#2D5A24" stop-opacity="0.45"></stop><stop offset="1" stop-color="#1A3418" stop-opacity="0.35"></stop></radialGradient>
<linearGradient id="rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#C7F41A" stop-opacity="0.55"></stop><stop offset="0.5" stop-color="#81CE25" stop-opacity="0.15"></stop><stop offset="1" stop-color="#81CE25" stop-opacity="0"></stop></linearGradient>
<radialGradient id="horizon" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#E2F57A" stop-opacity="0.85"></stop><stop offset="0.4" stop-color="#A8D23C" stop-opacity="0.35"></stop><stop offset="1" stop-color="#81CE25" stop-opacity="0"></stop></radialGradient>
<linearGradient id="fadeL" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#fff" stop-opacity="0"></stop><stop offset="0.28" stop-color="#fff" stop-opacity="1"></stop></linearGradient>
<linearGradient id="groundG" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0B140C"></stop><stop offset="1" stop-color="#0B0F0C" stop-opacity="0"></stop></linearGradient>
<mask id="sceneMask"><rect x="470" y="0" width="410" height="580" fill="url(#fadeL)"></rect></mask>
<filter id="sb30" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="30"></feGaussianBlur></filter>
<filter id="sb4" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="4"></feGaussianBlur></filter>
<clipPath id="discClip"><circle cx="745" cy="318" r="176"></circle></clipPath>
</defs>
<g mask="url(#sceneMask)">
<circle cx="745" cy="318" r="205" fill="#3BA831" opacity="0.12" filter="url(#sb30)"></circle>
<circle cx="745" cy="318" r="176" fill="url(#disc)"></circle>
<circle cx="745" cy="318" r="175.5" fill="none" stroke="url(#rim)" stroke-width="1.5"></circle>
<g clip-path="url(#discClip)"><ellipse cx="740" cy="392" rx="200" ry="95" fill="url(#horizon)" filter="url(#sb4)"></ellipse><ellipse cx="735" cy="380" rx="110" ry="36" fill="#EEF99A" opacity="0.45" filter="url(#sb30)"></ellipse></g>
<g clip-path="url(#discClip)"><circle cx="612" cy="248" r="1.3" fill="#F4FBD8" opacity="0.55"></circle><circle cx="640" cy="196" r="1.6" fill="#F4FBD8" opacity="0.85"></circle><circle cx="700" cy="172" r="0.9" fill="#F4FBD8" opacity="0.55"></circle><circle cx="760" cy="190" r="0.9" fill="#F4FBD8" opacity="0.7"></circle><circle cx="800" cy="222" r="0.9" fill="#F4FBD8" opacity="0.85"></circle><circle cx="628" cy="300" r="0.9" fill="#F4FBD8" opacity="0.7"></circle><circle cx="778" cy="262" r="1.6" fill="#F4FBD8" opacity="0.55"></circle><circle cx="660" cy="232" r="1.1" fill="#F4FBD8" opacity="0.55"></circle><circle cx="724" cy="214" r="1.6" fill="#F4FBD8" opacity="0.55"></circle><circle cx="812" cy="176" r="0.9" fill="#F4FBD8" opacity="0.55"></circle><circle cx="596" cy="330" r="0.9" fill="#F4FBD8" opacity="0.85"></circle><circle cx="745" cy="158" r="1.6" fill="#F4FBD8" opacity="0.55"></circle><circle cx="688" cy="288" r="1.1" fill="#F4FBD8" opacity="0.55"></circle><circle cx="860" cy="318" r="1.1" fill="#F4FBD8" opacity="0.7"></circle><path d="M640 191 L641.1 194.9 L645 196 L641.1 197.1 L640 201 L638.9 197.1 L635 196 L638.9 194.9 Z" fill="#F4FBD8" opacity="0.85"></path><path d="M812 172 L812.88 175.12 L816 176 L812.88 176.88 L812 180 L811.12 176.88 L808 176 L811.12 175.12 Z" fill="#F4FBD8" opacity="0.85"></path><path d="M596 326.5 L596.77 329.23 L599.5 330 L596.77 330.77 L596 333.5 L595.23 330.77 L592.5 330 L595.23 329.23 Z" fill="#F4FBD8" opacity="0.85"></path></g>
<!-- crescents -->
<path d="M676 252 a15 15 0 1 0 19 -19 a12 12 0 1 1 -19 19z" fill="#D9EF72" opacity="0.95"></path>
<!-- far hills -->
<path d="M470,410 C540,392 600,386 650,394 C700,402 760,396 820,384 C850,378 870,380 880,382 L880,580 L470,580 Z" fill="#0A140B" opacity="0.9"></path>
<!-- mosque -->
<g fill="{sil}">
<rect x="650" y="372" width="170" height="40"></rect>
<!-- main dome -->
<path d="M693,372 C691,346 708,330 731,318 C735,315 737,312 738,306 C739,312 741,315 745,318 C768,330 785,346 783,372 Z"></path>
<rect x="736.6" y="288" width="2.8" height="20"></rect>
<path d="M738 277 a6 6 0 1 0 6 7 a4.6 4.6 0 1 1 -6 -7z"></path>
<rect x="690" y="368" width="96" height="8" rx="1"></rect>
<!-- side domes -->
<path d="M652,378 C651,364 660,356 669,352 C678,356 687,364 686,378 Z"></path><rect x="668" y="340" width="2" height="13"></rect>
<path d="M630,392 C630,382 637,376 644,374 C651,376 658,382 658,392 Z"></path>
<path d="M788,378 C788,368 795,362 802,360 C809,362 816,368 816,378 Z"></path>
<!-- arches -->
</g>
<g fill="#13210F" opacity="0.9"><path d="M703,384 v18 h10 v-18 a5 5 0 0 0 -10 0z"></path><path d="M733,384 v18 h10 v-18 a5 5 0 0 0 -10 0z"></path><path d="M763,384 v18 h10 v-18 a5 5 0 0 0 -10 0z"></path></g>
<!-- minaret -->
<g fill="{sil}">
<path d="M822,412 L824,300 L838,300 L840,412 Z"></path>
<path d="M818,300 L844,300 L841,306 L821,306 Z"></path>
<rect x="817" y="296" width="28" height="4" rx="1"></rect>
<path d="M825,296 L826,262 L836,262 L837,296 Z"></path>
<path d="M821,262 L841,262 L839,267 L823,267 Z"></path><rect x="820.5" y="258.5" width="21" height="3.5" rx="1"></rect>
<rect x="826" y="244" width="10" height="14.5"></rect>
<path d="M824,245 L831,218 L838,245 Z"></path>
<rect x="830.2" y="206" width="1.6" height="13"></rect>
</g>
<rect x="828" y="270" width="6" height="14" rx="3" fill="#1A2B12"></rect>
<!-- near ground -->
<path d="M470,430 C560,410 650,404 720,410 C790,416 840,408 880,404 L880,580 L470,580 Z" fill="#080E09"></path>
<path d="M470,430 C560,410 650,404 720,410 C790,416 840,408 880,404" fill="none" stroke="rgba(199,244,26,0.12)" stroke-width="1"></path>
</g>
</svg>'''

def intro():
    rows=[('moon','Accurate prayer times','Moonsighting Committee times for where you are'),
          ('bell','Thoughtful reminders','From a quiet indicator to fully immersive'),
          ('grid','Useful everyday tools','Adhan, media, water and a system monitor')]
    h=''
    for i,(ic,t,d) in enumerate(rows):
        y=212+i*90
        h+=f'''<div style="position:absolute;left:80px;top:{y}px;width:60px;height:60px;border-radius:30px;background:radial-gradient(circle at 50% 35%,rgba(255,255,255,.07),rgba(255,255,255,.025));border:1px solid rgba(255,255,255,.07);display:flex;align-items:center;justify-content:center;color:#C7F41A">{icon(I[ic],26,1.7,'style="color:#C7F41A;filter:drop-shadow(0 0 6px rgba(199,244,26,.35))"')}</div>
<div style="position:absolute;left:162px;top:{y+7}px"><div class="ct">{t}</div><div class="cd" style="font-size:15px;margin-top:6px">{d}</div></div>'''
    body = mosque_scene()+lights()+steps(0)+'<h1 class="h1" style="left:80px;top:106px;width:420px">Your daily rhythm, centred around salah.</h1>'+h+buttons('Main.dc.html','Location.dc.html')
    return page('Your daily rhythm', body)

# ---------- Location ----------
def globe():
    cx,cy,r=772,262,182; s=r/150
    tx,ty=cx-150*s,cy-150*s
    px,py=tx+G['pin'][0]*s, ty+G['pin'][1]*s
    return f'''<svg class="art" width="880" height="580" viewBox="0 0 880 580">
<defs>
<radialGradient id="ocean" cx="0.32" cy="0.28" r="0.85"><stop offset="0" stop-color="#16301A"></stop><stop offset="0.55" stop-color="#0B160C"></stop><stop offset="1" stop-color="#050806"></stop></radialGradient>
<radialGradient id="lit" cx="0.22" cy="0.22" r="0.75"><stop offset="0" stop-color="#C7F41A" stop-opacity="0.32"></stop><stop offset="0.45" stop-color="#81CE25" stop-opacity="0.10"></stop><stop offset="1" stop-color="#81CE25" stop-opacity="0"></stop></radialGradient>
<radialGradient id="shade" cx="0.78" cy="0.82" r="0.7"><stop offset="0" stop-color="#000" stop-opacity="0.65"></stop><stop offset="1" stop-color="#000" stop-opacity="0"></stop></radialGradient>
<linearGradient id="rimG" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#D8FF4A" stop-opacity="1"></stop><stop offset="0.35" stop-color="#9BDC2A" stop-opacity="0.65"></stop><stop offset="0.65" stop-color="#3BA831" stop-opacity="0.12"></stop><stop offset="1" stop-color="#3BA831" stop-opacity="0"></stop></linearGradient>
<linearGradient id="landG" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#3E7A2C"></stop><stop offset="0.6" stop-color="#21431D"></stop><stop offset="1" stop-color="#14261A"></stop></linearGradient>
<clipPath id="gc"><circle cx="{cx}" cy="{cy}" r="{r}"></circle></clipPath>
<filter id="gb3" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="3"></feGaussianBlur></filter>
<filter id="gb12" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="12"></feGaussianBlur></filter>
<filter id="gb40" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="40"></feGaussianBlur></filter>
</defs>
<circle cx="{cx}" cy="{cy}" r="{r+30}" fill="#3BA831" opacity="0.14" filter="url(#gb40)"></circle>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#ocean)"></circle>
<g clip-path="url(#gc)">
<g transform="translate({tx:.2f},{ty:.2f}) scale({s:.4f})">
<path d="{G['grat']}" fill="none" stroke="rgba(199,244,26,0.06)" stroke-width="0.6"></path>
<path d="{G['land']}" fill="url(#landG)" stroke="rgba(170,230,90,0.35)" stroke-width="0.5" stroke-linejoin="round"></path>
</g>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#lit)"></circle>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#shade)"></circle>
<circle cx="{cx}" cy="{cy}" r="{r+6}" fill="none" stroke="url(#rimG)" stroke-width="16" filter="url(#gb12)" opacity="0.8"></circle>
</g>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="url(#rimG)" stroke-width="2"></circle>
<circle cx="{cx}" cy="{cy}" r="{r+3}" fill="none" stroke="url(#rimG)" stroke-width="6" filter="url(#gb3)" opacity="0.55"></circle>
<circle cx="{px:.1f}" cy="{py:.1f}" r="22" fill="#C7F41A" opacity="0.30" filter="url(#gb12)"></circle>
<circle cx="{px:.1f}" cy="{py:.1f}" r="11" fill="none" stroke="#C7F41A" stroke-opacity="0.35" stroke-width="1"></circle>
<circle cx="{px:.1f}" cy="{py:.1f}" r="6" fill="#DFFF55"></circle>
<circle cx="{px:.1f}" cy="{py:.1f}" r="2.2" fill="#FFFFFF" opacity="0.8"></circle>
</svg>'''

def location():
    cards=[('auto','locate','Use my current location','Recommended. Automatic and most accurate',236),
           ('manual','search','Enter a location manually','Search for a city or address',340)]
    h=''
    for k,ic,t,d,y in cards:
        h+=f'''<div class="card {{{{c_{k}}}}}" role="button" tabindex="0" onClick="{{{{pick_{k}}}}}" style="left:66px;top:{y}px;width:482px;height:92px">
<div style="position:absolute;left:30px;top:30px">{icon(I[ic],32,1.7)}</div>
<div style="position:absolute;left:94px;top:22px"><div class="ct">{t}</div><div class="cd">{d}</div></div>
<div style="position:absolute;right:22px;top:34px">{icon(I['chev'],22,2)}</div></div>'''
    body=globe()+lights()+steps(1)+'<h1 class="h1" style="left:70px;top:104px">Set your location</h1><p class="sub" style="left:70px;top:158px;width:430px">We use your location to work out accurate prayer times.</p>'+h+buttons('Intro.dc.html','Asr.dc.html')
    logic='''const m = (this.state && this.state.m) || 'auto';
return { c_auto: m === 'auto' ? 'on' : '', c_manual: m === 'manual' ? 'on' : '',
  pick_auto: () => this.setState({ m: 'auto' }), pick_manual: () => this.setState({ m: 'manual' }) };'''
    return page('Set your location', body, logic=logic)

# ---------- Asr ----------
def minaret_path():
    # local coords: base centre at (0,0), up is negative y; ~140 tall
    return ('M-15,0 L-15,-10 L-11,-12 L-9.5,-78 L-14,-80 L-14,-84 L14,-84 L14,-80 L9.5,-78 L11,-12 L15,-10 L15,0 Z '
            'M-7,-84 L-6.5,-108 L-10,-110 L-10,-113 L10,-113 L10,-110 L6.5,-108 L7,-84 Z '
            'M-5,-113 L-5,-122 L5,-122 L5,-113 Z '
            'M-6.5,-122 L0,-140 L6.5,-122 Z '
            'M-0.8,-140 L-0.8,-147 L0.8,-147 L0.8,-140 Z')
def asr_scene():
    bx,by=700,360
    mp=minaret_path()
    return f'''<svg class="art" width="880" height="580" viewBox="0 0 880 580">
<defs>
<radialGradient id="halo" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#3BA831" stop-opacity="0.35"></stop><stop offset="1" stop-color="#3BA831" stop-opacity="0"></stop></radialGradient>
<radialGradient id="pool" cx="0.36" cy="0.32" r="0.8"><stop offset="0" stop-color="#E0F07A" stop-opacity="0.95"></stop><stop offset="0.3" stop-color="#A9C944" stop-opacity="0.75"></stop><stop offset="0.65" stop-color="#4C7A2A" stop-opacity="0.55"></stop><stop offset="1" stop-color="#1A2E16" stop-opacity="0.2"></stop></radialGradient>
<linearGradient id="lip" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#DFF27A" stop-opacity="0.9"></stop><stop offset="1" stop-color="#C7F41A" stop-opacity="0.2"></stop></linearGradient>
<linearGradient id="face" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2A3E1A"></stop><stop offset="1" stop-color="#0B120B"></stop></linearGradient>
<linearGradient id="stone" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#F0F6C4"></stop><stop offset="0.38" stop-color="#C9DA86"></stop><stop offset="0.62" stop-color="#7E9550"></stop><stop offset="1" stop-color="#3C4A27"></stop></linearGradient>
<linearGradient id="fadeA" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#fff" stop-opacity="0"></stop><stop offset="0.22" stop-color="#fff" stop-opacity="1"></stop></linearGradient>
<mask id="am"><rect x="560" y="0" width="320" height="580" fill="url(#fadeA)"></rect></mask>
<filter id="ab2" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="1.6"></feGaussianBlur></filter>
<filter id="ab30" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="30"></feGaussianBlur></filter>
<clipPath id="top"><ellipse cx="752" cy="385" rx="160" ry="62"></ellipse></clipPath>
</defs>
<g mask="url(#am)">
<!-- glow behind -->
<ellipse cx="760" cy="300" rx="190" ry="200" fill="url(#halo)"></ellipse>
<!-- plaza: thickness then lit top -->
<path d="M592,385 L592,407 A160 62 0 0 0 912,407 L912,385 Z" fill="url(#face)"></path>
<ellipse cx="752" cy="385" rx="160" ry="62" fill="url(#pool)"></ellipse>
<g clip-path="url(#top)" fill="none" stroke="#0B140A" stroke-opacity="0.16" stroke-width="1"><ellipse cx="752" cy="385" rx="112" ry="43"></ellipse><ellipse cx="752" cy="385" rx="64" ry="25"></ellipse><path d="M752,323 L752,447 M592,385 L912,385 M640,345 L864,425 M640,425 L864,345"></path></g>
<ellipse cx="752" cy="385" rx="160" ry="62" fill="none" stroke="url(#lip)" stroke-width="1.4"></ellipse>
<!-- shadow -->
<g clip-path="url(#top)"><g transform="translate({bx},{by})"><g class="sh {{{{sh}}}}"><path d="{mp}" fill="#061008" opacity="0.78" filter="url(#ab2)"></path></g></g></g>
<!-- minaret -->
<g transform="translate({bx},{by})">
<ellipse cx="2" cy="1" rx="20" ry="4" fill="#0A1208" opacity="0.55" filter="url(#ab2)"></ellipse>
<path d="{mp}" fill="url(#stone)"></path>
<path d="M-14,-84 L14,-84 L14,-80 L-14,-80 Z M-10,-113 L10,-113 L10,-110 L-10,-110 Z" fill="#F7FBDA" opacity="0.6"></path>
<rect x="-2.2" y="-64" width="4.4" height="12" rx="2.2" fill="#2E3A1C"></rect>
<rect x="-2" y="-40" width="4" height="10" rx="2" fill="#2E3A1C"></rect>
<rect x="-1.6" y="-102" width="3.2" height="8" rx="1.6" fill="#2E3A1C"></rect>
<path d="M-1.8,-150 a4.2 4.2 0 1 0 4.6 -4.2 a3.2 3.2 0 1 1 -4.6 4.2z" fill="#E6F39A"></path>
</g>
</g>
</svg>'''

def asr():
    cards=[('std','Standard (Shafi&#39;i, Maliki, Hanbali)','Asr begins when a shadow equals the object&#39;s height',204),
           ('han','Hanafi','Asr begins when a shadow is twice the object&#39;s height',302)]
    h=''
    for k,t,d,y in cards:
        h+=f'''<div class="card {{{{c_{k}}}}}" role="radio" tabindex="0" onClick="{{{{pick_{k}}}}}" style="left:74px;top:{y}px;width:500px;height:86px">
<div class="radio" style="position:absolute;left:24px;top:27px"></div>
<div style="position:absolute;left:78px;top:20px"><div class="ct" style="font-size:17px">{t}</div><div class="cd">{d}</div></div></div>'''
    css='''
.radio{width:30px;height:30px;box-sizing:border-box;border-radius:50%;border:2px solid rgba(242,245,239,.28);transition:border-color .2s ease-out,box-shadow .2s ease-out}
.radio:after{content:"";position:absolute;inset:6px;border-radius:50%;background:#C7F41A;transform:scale(0);transition:transform .22s cubic-bezier(.2,.8,.2,1)}
.on .radio{border-color:#C7F41A;box-shadow:0 0 12px rgba(199,244,26,.45)}
.on .radio:after{transform:scale(1)}
.sh{transform-box:view-box;transform-origin:0 0;transform:matrix(1,0,-0.02,-0.01,0,0);opacity:0;transition:transform .9s cubic-bezier(.2,.8,.2,1),opacity .35s ease-out}
.sh.std{transform:matrix(1,0,-0.52,-0.2,0,0);opacity:1}
.sh.han{transform:matrix(1,0,-1.04,-0.4,0,0);opacity:1}
'''
    body=asr_scene()+lights()+steps(2)+'<h1 class="h1" style="left:80px;top:96px">Select the Asr convention</h1><p class="sub" style="left:80px;top:150px">This changes when Asr begins.</p>'+h+'''<a class="back" href="Location.dc.html">Back</a>
<sc-if value="{{picked}}" hint-placeholder-val="{{ false }}"><a class="next" href="Reminders.dc.html">Next'''+icon(I['arrow'],20,2.2,'style="color:#0E1A05"')+'''</a></sc-if>
<sc-if value="{{unpicked}}" hint-placeholder-val="{{ true }}"><div class="next off" aria-disabled="true">Next'''+icon(I['arrow'],20,2.2,'style="color:#0E1A05"')+'</div></sc-if>'
    logic='''const a = (this.state && this.state.a) || '';
return { c_std: a === 'std' ? 'on' : '', c_han: a === 'han' ? 'on' : '', sh: a,
  picked: a !== '', unpicked: a === '',
  pick_std: () => this.setState({ a: 'std' }), pick_han: () => this.setState({ a: 'han' }) };'''
    return page('Select the Asr convention', body, css, logic)

# ---------- Reminders ----------
STY=[('indicator','Indicator','A lit point at the top of the screen'),
     ('time','Time','The pill grows to name the prayer'),
     ('prayer','Prayer','A small card with a countdown'),
     ('ambient','Ambient','A soft glow around the screen edges'),
     ('immersive','Immersive','Rings fill the screen as prayer begins')]
def reminders():
    h=''
    for i,(k,t,d) in enumerate(STY):
        col,row=i%2,i//2
        x=82+col*384; y=184+row*96; w=366
        if i==4: w=750
        h+=f'''<div class="card {{{{c_{k}}}}}" role="radio" tabindex="0" onClick="{{{{pick_{k}}}}}" style="left:{x}px;top:{y}px;width:{w}px;height:84px">
<div style="position:absolute;left:28px;top:28px">{icon(I[k],28,1.7)}</div>
<div style="position:absolute;left:84px;top:19px"><div class="ct">{t}</div><div class="cd">{d}</div></div></div>'''
    body=lights()+steps(3)+'<h1 class="h1" style="left:88px;top:84px">Choose a reminder style</h1><p class="sub" style="left:88px;top:138px">How would you like to be reminded of each prayer?</p>'+h+buttons('Asr.dc.html','Modules.dc.html')
    logic="const s = (this.state && this.state.s) || 'prayer';\nconst v = {};\n"+"".join(f"v.c_{k} = s === '{k}' ? 'on' : ''; v.pick_{k} = () => this.setState({{ s: '{k}' }});\n" for k,_,_ in STY)+"return v;"
    return page('Choose a reminder style', body, logic=logic)

# ---------- Modules ----------
MOD=[('adhan','Adhan',True,'The full adhan at prayer'),('media','Media',True,'Now playing, with controls'),('water','Water reminder',False,'Nudges to drink water'),('monitor','System monitor',False,'Processor and memory')]
def modules():
    h=''
    for i,(k,t,on,d) in enumerate(MOD):
        col,row=i%2,i//2
        x=70+col*398; y=192+row*110
        h+=f'''<div class="card mod" role="switch" tabindex="0" onClick="{{{{tog_{k}}}}}" style="left:{x}px;top:{y}px;width:366px;height:92px">
<div style="position:absolute;left:24px;top:32px">{icon(I[k],28,1.6)}</div>
<div style="position:absolute;left:72px;top:23px;width:210px"><div class="ct" style="font-size:17px">{t}</div><div class="cd" style="line-height:1.4">{d}</div></div>
<div class="sw {{{{s_{k}}}}}" style="position:absolute;right:22px;top:30px"></div></div>'''
    css='''
.sw{width:58px;height:32px;border-radius:16px;background:rgba(255,255,255,.10);box-shadow:inset 0 0 0 1px rgba(255,255,255,.08);transition:background-color .2s ease-out,box-shadow .2s ease-out}
.sw:after{content:"";position:absolute;left:3px;top:3px;width:26px;height:26px;border-radius:13px;background:#E9ECE7;box-shadow:0 2px 6px rgba(0,0,0,.4);transition:transform .25s cubic-bezier(.2,.8,.2,1),background-color .2s ease-out}
.sw.on{background:linear-gradient(180deg,#CFF742,#B4E31A);box-shadow:0 0 16px rgba(199,244,26,.3)}
.sw.on:after{transform:translateX(26px);background:#2F3B26}
'''
    body=lights()+steps(4)+'<h1 class="h1" style="left:76px;top:84px">Choose your modules</h1><p class="sub" style="left:76px;top:138px">Turn on the tools you want in the notch. You can change these later.</p>'+h+buttons('Reminders.dc.html','Done.dc.html')
    logic="const st = Object.assign({ adhan: true, media: true, water: false, monitor: false }, this.state || {});\nconst v = {};\n"+"".join(f"v.s_{k} = st.{k} ? 'on' : ''; v.tog_{k} = () => this.setState({{ {k}: !st.{k} }});\n" for k,_,_,_ in MOD)+"return v;"
    return page('Choose your modules', body, css, logic)

# ---------- Done ----------
def done():
    body=waves('d',1)+lights()+steps(5)+f'''
<svg class="art" width="880" height="580"><defs><filter id="cg" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="10"></feGaussianBlur></filter><radialGradient id="cf" cx="0.5" cy="0.4" r="0.6"><stop offset="0" stop-color="#C7F41A" stop-opacity="0.14"></stop><stop offset="1" stop-color="#C7F41A" stop-opacity="0.02"></stop></radialGradient></defs>
<circle cx="440" cy="160" r="70" fill="#C7F41A" opacity="0.10" filter="url(#cg)"></circle>
<circle cx="440" cy="160" r="48" fill="url(#cf)"></circle>
<circle cx="440" cy="160" r="48" fill="none" stroke="#C7F41A" stroke-width="7" opacity="0.45" filter="url(#cg)"></circle>
<circle cx="440" cy="160" r="48" fill="none" stroke="#C7F41A" stroke-width="3.2"></circle>
<path d="M420 161 l13 13 l25 -27" fill="none" stroke="#C7F41A" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round"></path></svg>
<h1 class="h1" style="left:0;right:0;top:240px;text-align:center;font-size:38px">You’re all set!</h1>
<p class="sub" style="left:0;right:0;top:306px;text-align:center;font-size:20px;line-height:1.65;color:rgba(242,245,239,.84)">Waqt is ready to keep you on time, in prayer<br>and throughout your day.</p>
<a class="next" href="Main.dc.html" style="left:328px;right:auto;bottom:auto;top:410px;width:246px;height:64px;border-radius:32px;font-size:21px">Open Waqt</a>'''
    return page('You are all set', body)

files={'Main.dc.html':welcome(),'Intro.dc.html':intro(),'Location.dc.html':location(),'Asr.dc.html':asr(),
       'Reminders.dc.html':reminders(),'Modules.dc.html':modules(),'Done.dc.html':done()}
for k,v in files.items(): open(os.path.join(OUT,k),'w').write(v)
titles=[('Main.dc.html','1 Welcome'),('Intro.dc.html','2 Intro'),('Location.dc.html','3 Location'),('Asr.dc.html','4 Asr (click an option)'),('Reminders.dc.html','5 Reminder style'),('Modules.dc.html','6 Modules'),('Done.dc.html','7 All set')]
boards={}
for i,(f,t) in enumerate(titles):
    boards[f]=dict(x=(i%4)*960,y=(i//4)*740,w=880,h=580,title=t,is_interactive=True,radius=14)
json.dump({"v":3,"createdOnFiles":{"v":1,"at":"2026-12-20T19:00:00Z"},"title":"Waqt onboarding redesign","launch":{"view":"canvas"},"pages":[],"boards":boards},open(os.path.join(OUT,'canvas.json'),'w'),indent=1)

# previews: substitute holes
def preview(html, vals):
    m=re.search(r'<x-dc>([\s\S]*)</x-dc>',html).group(1).replace('<helmet>','').replace('</helmet>','')
    def ifrep(mm):
        return mm.group(2) if vals.get(mm.group(1)) else ''
    m=re.sub(r'<sc-if value="\{\{(\w+)\}\}"[^>]*>([\s\S]*?)</sc-if>', ifrep, m)
    m=re.sub(r'\{\{\s*(\w+)\s*\}\}', lambda mm: str(vals.get(mm.group(1),'')), m)
    m=m.replace('src="/_blob/2b276f73625810ee3e61b264082a8ae4"','src="file:///tmp/geo/wm_t.png"')
    return '<html><body style="margin:0;background:#070907">'+m+'</body></html>'
PV={'Main':[{}],'Intro':[{}],'Location':[{'c_auto':'on'}],'Asr':[{'unpicked':True},{'c_std':'on','sh':'std','picked':True},{'c_han':'on','sh':'han','picked':True}],
    'Reminders':[{'c_prayer':'on'}],'Modules':[{'s_adhan':'on','s_media':'on'}],'Done':[{}]}
os.makedirs('/tmp/ob3/pv',exist_ok=True)
for n,vs in PV.items():
    for j,v in enumerate(vs):
        open(f'/tmp/ob3/pv/{n}{j}.html','w').write(preview(files[n+'.dc.html'],v))
print('ok')
