"""DataBridge v2 icon family, drawn from scratch — classic outline style.

Family contract (proposed):
- Canvas 20×20, live area 2.75..17.25 (round shapes may touch 2.5..17.5).
- Paint: one stroke, 1.5 units (1.2 px at 16 px use size), round caps and joins,
  no fills. Dots are zero-length strokes 2.2 wide.
- Corners: outer radius 2 on boxes, 1.5 on small parts. Geometry on 0/45/90°.
- Objects are tinted by meaning (table blue, view green …), actions use muted.
The earlier two-tone set is kept in icongen_duotone.py.
"""
import math, os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "icons2")


def gear():
    pts = []
    for i in range(8):
        a = i * math.pi / 4
        for da, r in ((-0.2, 5.6), (-0.13, 7.25), (0.13, 7.25), (0.2, 5.6)):
            pts.append((10 + r * math.cos(a + da), 10 + r * math.sin(a + da)))
    return '<path d="M' + "L".join(f"{x:.2f} {y:.2f}" for x, y in pts) + 'Z"/>'


DOT = 'stroke-width="2.2"'
ICONS = {
    # ---- objects
    "table": '<rect x="2.75" y="3.75" width="14.5" height="12.5" rx="2"/>'
             '<path d="M2.75 8h14.5M2.75 12.1h14.5M8 8v8.25"/>',
    "view": '<path d="M2 10s2.9-5.25 8-5.25S18 10 18 10s-2.9 5.25-8 5.25S2 10 2 10Z"/>'
            '<circle cx="10" cy="10" r="2.25"/>',
    "function": '<path d="M13 3.25h-.9a2.2 2.2 0 0 0-2.2 1.95l-1.3 9.6a2.2 2.2 0 0 1-2.2 1.95H5.5"/>'
                '<path d="M6.5 8.25h6"/>',
    "schema": '<path d="M2.75 6.25a1.5 1.5 0 0 1 1.5-1.5h3.2l1.8 1.8h6.5a1.5 1.5 0 0 1 1.5 1.5v6.7'
              'a1.5 1.5 0 0 1-1.5 1.5H4.25a1.5 1.5 0 0 1-1.5-1.5Z"/>',
    "database": '<ellipse cx="10" cy="5" rx="6.25" ry="2.25"/>'
                '<path d="M3.75 5v10c0 1.24 2.8 2.25 6.25 2.25s6.25-1 6.25-2.25V5"/>'
                '<path d="M3.75 10c0 1.24 2.8 2.25 6.25 2.25s6.25-1 6.25-2.25"/>',
    "key": '<circle cx="6.25" cy="10" r="3.25"/><path d="M9.5 10h7.75M14.75 10v2.75M17.25 10v2"/>',
    # filled: the AI mark and "run" read as the two primary accents of the app
    "sparkle": '<path fill="currentColor" d="M8.5 3c.4 3.2 2.3 5.1 5.5 5.5-3.2.4-5.1 2.3-5.5 5.5'
               '-.4-3.2-2.3-5.1-5.5-5.5C6.2 8.1 8.1 6.2 8.5 3Z"/>'
               '<path fill="currentColor" d="M15 12c.2 1.5.9 2.3 2.5 2.5-1.6.2-2.3 1-2.5 2.5'
               '-.2-1.5-.9-2.3-2.5-2.5 1.6-.2 2.3-1 2.5-2.5Z"/>',
    # outlined circle, filled triangle
    "play": '<circle cx="10" cy="10" r="7.25"/>'
            '<path fill="currentColor" d="M8.5 7.1v5.8l4.6-2.9Z"/>',
    "history": '<circle cx="10" cy="10" r="7.25"/><path d="M10 6.25V10l2.5 1.6"/>',
    "export": '<path d="M10 3v9M6.5 8.75 10 12.25l3.5-3.5"/>'
              '<path d="M3.5 13.25v1.5a1.5 1.5 0 0 0 1.5 1.5h10a1.5 1.5 0 0 0 1.5-1.5v-1.5"/>',
    "warning": '<path d="M8.7 3.5a1.5 1.5 0 0 1 2.6 0l5.9 10.25a1.5 1.5 0 0 1-1.3 2.25H4.1'
               'a1.5 1.5 0 0 1-1.3-2.25Z"/><path d="M10 7.75v3"/>'
               f'<path {DOT} d="M10 13.4h.01"/>',
    "check-circle": '<circle cx="10" cy="10" r="7.25"/><path d="M7 10.25l2 2 4-4.25"/>',
    # ---- data types (grid headers)
    "t-number": '<path d="M8.25 3.75 6.75 16.25M13.25 3.75l-1.5 12.5M4.25 7.75h11.5M3.75 12.25h11.5"/>',
    "t-text": '<path d="M4.5 5.75v-1.5h11v1.5M10 4.25v11.5M8 15.75h4"/>',
    "t-bool": '<rect x="2.75" y="6" width="14.5" height="8" rx="4"/><circle cx="13.25" cy="10" r="2"/>',
    "t-date": '<rect x="3" y="4.25" width="14" height="12.5" rx="2"/><path d="M3 8.25h14M7 2.75v3M13 2.75v3"/>',
    "t-decimal": f'<path {DOT} d="M5 15.25h.01"/><rect x="9" y="4.5" width="6.5" height="11" rx="3.25"/>',
    # ---- actions
    "plus": '<path d="M10 4v12M4 10h12"/>',
    "x": '<path d="m5 5 10 10M15 5 5 15"/>',
    "ellipsis": f'<path {DOT} d="M4.5 10h.01M10 10h.01M15.5 10h.01"/>',
    "chevron-down": '<path d="m5.5 8 4.5 4.5L14.5 8"/>',
    "chevron-right": '<path d="m8 5.5 4.5 4.5L8 14.5"/>',
    "chevron-left": '<path d="M12 5.5 7.5 10l4.5 4.5"/>',
    "chevrons-up-down": '<path d="M6.5 7.5 10 4l3.5 3.5M6.5 12.5 10 16l3.5-3.5"/>',
    "sort": '<path d="M6.5 16V4M3.75 6.75 6.5 4l2.75 2.75M13.5 4v12m-2.75-2.75L13.5 16l2.75-2.75"/>',
    "arrow-up": '<path d="M10 16V4M5.5 8.5 10 4l4.5 4.5"/>',
    "refresh": '<path d="M16.25 10a6.25 6.25 0 1 1-1.83-4.42L16.25 7.25"/><path d="M16.25 3.5v3.75H12.5"/>',
    "pencil": '<path d="M13.2 3.8a1.8 1.8 0 0 1 2.55 2.55L7 15.1l-3.5.9.9-3.5Z"/><path d="m11.75 5.25 2.5 2.5"/>',
    "trash": '<path d="M3.5 5.5h13M8 5.5V4a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.5"/>'
             '<path d="m5 5.5.75 10.1a1.5 1.5 0 0 0 1.5 1.4h5.5a1.5 1.5 0 0 0 1.5-1.4L15 5.5"/>'
             '<path d="M8.5 8.75v5M11.5 8.75v5"/>',
    "chart": '<path d="M3.5 16.5h13M5.75 13.5v-3M10 13.5v-8M14.25 13.5v-5"/>',
    "filter": '<path d="M3 4h14l-5.5 6.5v5l-3 1.5v-6.5Z"/>',
    "search": '<circle cx="8.75" cy="8.75" r="5.25"/><path d="m12.5 12.5 4 4"/>',
    "settings": gear() + '<circle cx="10" cy="10" r="2.5"/>',
    "copy": '<rect x="7" y="7" width="10" height="10" rx="2"/>'
            '<path d="M13 7V4.75A1.75 1.75 0 0 0 11.25 3h-6.5A1.75 1.75 0 0 0 3 4.75v6.5A1.75 1.75 0 0 0 4.75 13H7"/>',
    "insert": '<path d="M16 4v6.5a2 2 0 0 1-2 2H5"/><path d="m8 9.5-3 3 3 3"/>',
    "panel": '<rect x="2.75" y="3.75" width="14.5" height="12.5" rx="2"/><path d="M12.25 3.75v12.5"/>',
    "palette": '<path d="M10 2.75a7.25 7.25 0 0 0 0 14.5c1 0 1.5-.6 1.5-1.4 0-.9-.8-1.3-.8-2.1'
               ' 0-.8.6-1.25 1.4-1.25h1.9a3.25 3.25 0 0 0 3.25-3.25C17.25 5.6 14 2.75 10 2.75Z"/>'
               f'<path {DOT} d="M6.25 9.25h.01M8.25 6h.01M12 6h.01"/>',
    "keyboard": '<rect x="2.5" y="5" width="15" height="10" rx="2"/>'
                f'<path {DOT} d="M6 8.25h.01M9 8.25h.01M12 8.25h.01M15 8.25h.01"/>'
                '<path d="M6.75 11.75h6.5"/>',
    "monitor": '<rect x="2.75" y="3.5" width="14.5" height="10" rx="2"/><path d="M7 16.5h6M10 13.5v3"/>',
    # ---- used by the app beyond the mockup
    "check": '<path d="m4.5 10.5 3.5 3.5 7.5-8"/>',
    "chevron-up": '<path d="m5.5 12 4.5-4.5 4.5 4.5"/>',
    "ellipsis-vertical": f'<path {DOT} d="M10 4.5v.01M10 10v.01M10 15.5v.01"/>',
    "arrow-down": '<path d="M10 4v12M5.5 11.5 10 16l4.5-4.5"/>',
    "arrow-right": '<path d="M4 10h12M11.5 5.5 16 10l-4.5 4.5"/>',
    "arrow-left": '<path d="M16 10H4M8.5 5.5 4 10l4.5 4.5"/>',
    "circle-x": '<circle cx="10" cy="10" r="7.25"/><path d="m7.5 7.5 5 5M12.5 7.5l-5 5"/>',
    "circle-alert": '<circle cx="10" cy="10" r="7.25"/><path d="M10 6.5v4"/>'
                    f'<path {DOT} d="M10 13.4h.01"/>',
    "info": '<circle cx="10" cy="10" r="7.25"/><path d="M10 9.25v4.5"/>'
            f'<path {DOT} d="M10 6.6h.01"/>',
    "minus": '<path d="M4 10h12"/>',
    "query": '<rect x="2.75" y="3.75" width="14.5" height="12.5" rx="2"/>'
             '<path d="m6 8 2.5 2L6 12M10.5 12.5h3.5"/>',
    "unplug": '<path d="M7.25 3v3.25M12.75 3v3.25M5 6.25h10v3a5 5 0 0 1-10 0ZM10 14.25V17"/>'
              '<path d="m3 3 14 14"/>',
    "collapse-all": '<path d="m6.5 3.5 3.5 3.5 3.5-3.5M6.5 16.5 10 13l3.5 3.5M4 10h12"/>',
    "redo": '<path d="M15.5 7.5H8a4 4 0 0 0 0 8h3M12.5 4.5l3 3-3 3"/>',
    "undo": '<path d="M4.5 7.5H12a4 4 0 0 1 0 8H9M7.5 4.5l-3 3 3 3"/>',
    "column": '<rect x="2.75" y="3.75" width="14.5" height="12.5" rx="2"/>'
              '<path d="M7.75 3.75v12.5M12.25 3.75v12.5"/>',
    "braces": '<path d="M7 3.5H6a1.75 1.75 0 0 0-1.75 1.75v2.5L3 10l1.25 2.25v2.5A1.75 1.75 0 0 0 6 16.5h1'
              'M13 3.5h1a1.75 1.75 0 0 1 1.75 1.75v2.5L17 10l-1.25 2.25v2.5A1.75 1.75 0 0 1 14 16.5h-1"/>',
    "send": '<path d="M17 3 9.25 10.75M17 3l-4.75 14-3-6.25L3 7.75Z"/>',
    "stop": '<rect x="4.5" y="4.5" width="11" height="11" rx="2"/>',
}


def write():
    os.makedirs(OUT, exist_ok=True)
    for name, body in ICONS.items():
        open(os.path.join(OUT, name + ".svg"), "w").write(
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" '
            'stroke="currentColor" stroke-width="1.5" stroke-linecap="round" '
            f'stroke-linejoin="round">{body}</svg>\n')
    print(len(ICONS), "icons")


if __name__ == "__main__":
    write()
