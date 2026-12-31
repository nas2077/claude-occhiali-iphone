# Le tre icone dell'app (chiara, scura, da colorare) e la prova a grandezza vera sulla schermata Home.
import asyncio, base64, pathlib, json
from playwright.async_api import async_playwright
QUI = pathlib.Path(__file__).parent
DOVE = QUI.parent.parent / 'ios/Lens/Resources/Assets.xcassets/AppIcon.appiconset'

def segno(ink, verde):
    # Gli occhiali veri visti di fronte: lenti larghe quasi quadrate, ponte alto, cerniere ai lati, e una riga accesa nella lente.
    lente = 'M{a} 402 H{b} C{b2} 402 {c} 424 {c} 470 V560 C{c} 628 {d} 664 {e} 664 H{f} C{g} 664 {h} 628 {h} 560 V470 C{h} 424 {i} 402 {a} 402 Z'
    def l(x):  # x: bordo sinistro; larga 292
        return (f'M{x+62} 392 H{x+230} C{x+274} 392 {x+296} 416 {x+296} 460 V556 C{x+296} 624 {x+260} 660 {x+194} 660 '
                f'H{x+102} C{x+36} 660 {x} 624 {x} 556 V460 C{x} 416 {x+20} 392 {x+62} 392 Z')
    return f'''<g fill="none" stroke="{ink}" stroke-width="44" stroke-linecap="round" stroke-linejoin="round">
      <path d="{l(170)}"/><path d="{l(558)}"/><path d="M466 462 C482 432 542 432 558 462"/>
      <path d="M170 446 H122"/><path d="M854 446 H902"/></g>
      <g stroke="{verde}" stroke-width="30" stroke-linecap="round"><path d="M636 500 H776"/><path d="M636 562 H722"/></g>'''

def svg(alto, basso, ink, verde, fondo=True):
    f = f'<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop stop-color="{alto}"/><stop offset="1" stop-color="{basso}"/></linearGradient></defs><rect width="1024" height="1024" fill="url(#g)"/>' if fondo else ''
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{f}<g transform="translate(0 -14)">{segno(ink, verde)}</g></svg>'

TRE = {'icon-1024': svg('#FBFAF9', '#E4E2E1', '#161618', '#1F9D57'),
       'icon-scura': svg('#2B2C31', '#141418', '#F3F1F5', '#4FD98A'),
       'icon-tinta': svg('#000', '#000', '#fff', '#9a9a9a')}

async def main():
    async with async_playwright() as p:
        b = await p.chromium.launch()
        pag = await b.new_page(viewport={'width': 1024, 'height': 1024})
        for nome, s in TRE.items():
            await pag.set_content(f'<body style="margin:0">{s}')
            await pag.screenshot(path=DOVE / f'{nome}.png')
        img = {n: 'data:image/png;base64,' + base64.b64encode((DOVE / f'{n}.png').read_bytes()).decode() for n in TRE}
        await pag.set_viewport_size({'width': 900, 'height': 380})
        def fila(n): return ''.join(f'<img src="{img[n]}" style="width:{w}px;height:{w}px;border-radius:{w*.225}px;margin:14px">' for w in (240, 120, 60, 40, 29))
        await pag.set_content(f'<body style="margin:0;display:grid;grid-template-columns:1fr 1fr"><div style="background:linear-gradient(#777,#111)">{fila("icon-scura")}</div><div style="background:#9ab">{fila("icon-1024")}</div>')
        await pag.screenshot(path=QUI / 'prova.png')
        await b.close()
    (DOVE / 'Contents.json').write_text(json.dumps({'images': [
        {'filename': 'icon-1024.png', 'idiom': 'universal', 'platform': 'ios', 'size': '1024x1024'},
        {'appearances': [{'appearance': 'luminosity', 'value': 'dark'}], 'filename': 'icon-scura.png', 'idiom': 'universal', 'platform': 'ios', 'size': '1024x1024'},
        {'appearances': [{'appearance': 'luminosity', 'value': 'tinted'}], 'filename': 'icon-tinta.png', 'idiom': 'universal', 'platform': 'ios', 'size': '1024x1024'}],
        'info': {'author': 'xcode', 'version': 1}}, indent=1))
asyncio.run(main())
