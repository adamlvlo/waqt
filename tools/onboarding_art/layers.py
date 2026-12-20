import re, sys
sys.argv=['x']
exec(open('gen.py').read().split("files={'Main.dc.html'")[0])
FONTS='<link href="https://fonts.googleapis.com/css2?family=Noto+Sans+Arabic:wght@600&display=swap" rel="stylesheet">'
def doc(inner): return f'<html><head>{FONTS}<style>html,body{{margin:0;background:transparent}}.art{{position:absolute;inset:0}}</style></head><body><div style="position:relative;width:880px;height:580px">{inner}</div></body></html>'
L={}
L['welcome']=waves('w',0)+'''<div lang="ar" dir="rtl" style="position:absolute;left:0;right:0;top:190px;text-align:center;font-family:'Noto Sans Arabic',sans-serif;font-weight:600;font-size:46px;line-height:1.3;color:#F4F7F1">وقت</div>'''
L['done']=waves('d',1)
L['mosque']=mosque_scene()
g=globe()
g_no_land=re.sub(r'<g transform="translate[\s\S]*?</g>\n','',g,count=1)
pin_i=g_no_land.index('<circle cx="'+f'{772-150*182/150+G["pin"][0]*182/150:.1f}')
g_no_pin=g_no_land[:pin_i]+'</svg>'
ocean_end=g_no_pin.index('<g clip-path="url(#gc)">')
L['globe_under']=g_no_pin[:ocean_end]+'</svg>'
L['globe_over']=g_no_pin[:g_no_pin.index('<circle cx="772" cy="262" r="212"')]+g_no_pin[ocean_end:].replace('<g clip-path="url(#gc)">\n','<g clip-path="url(#gc)">\n',1)
# drop the ocean circle from over
L['globe_over']=L['globe_over'].replace(f'<circle cx="772" cy="262" r="182" fill="url(#ocean)"></circle>','')
a=asr_scene()
sh0=a.index('<!-- shadow -->'); mn0=a.index('<!-- minaret -->')
tail=a[a.index('</g>\n</g>\n</svg>'):]  # close mask group + svg
L['plaza']=a[:sh0]+'</g>\n</svg>'
L['minaret']=a[:a.index('<g mask="url(#am)">')]+'<g mask="url(#am)">'+a[mn0:]
for k,v in L.items(): open(f'layers/{k}.html','w').write(doc(v))
print(list(L))
