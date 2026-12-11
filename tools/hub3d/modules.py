"""The MasterHUB modules: keypad (M4315), faders (M005S), knobs (M003), dial (M131E), rollers (M002).

blender -b -P tools/hub3d/modules.py -- [keypad,fader,knob,dial,roller|all] [out dir] [render dir]

Each module is modelled in the app's natural orientation (as `lib/geometry.ts` draws it: keypad
label at the bottom, two knobs below and one above, fader slots vertical with 100 % at the top),
centred on its footprint, standing on Z = 0 (the Base's top surface). Measurements come from the
300 dpi scans; the modules were scanned upside down, so scan positions are turned 180°.
"""

import math
import os
import sys

import bpy
from mathutils import Matrix

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

H = c.MODULE_H


def mats():
    return {
        'body': c.material('module_body', (0.012, 0.012, 0.014), rough=0.22, coat=0.6),
        'panel': c.material('module_panel', (0.02, 0.02, 0.023), rough=0.5),
        'dark': c.material('module_trim', (0.006, 0.006, 0.007), rough=0.35),
        'cap': c.material('key_cap', (0.9, 0.92, 0.95), rough=0.04),
        'screen': c.material('screen', (0.0, 0.0, 0.0), rough=0.3, emit=((0.02, 0.02, 0.025), 1.0)),
        'glass': c.material('dial_glass', (0.004, 0.004, 0.005), rough=0.03, coat=1.0),
        'rubber': c.material('knurl', (0.02, 0.02, 0.022), rough=0.55),
        'metal': c.material('machined_metal', (0.75, 0.75, 0.78), rough=0.22, metal=1.0),
        'led': c.material('led', (0.9, 0.9, 0.95), rough=0.4, emit=((0.55, 0.45, 1.0), 2.0)),
        'print': c.material('print', (0.5, 0.5, 0.52), rough=0.6),
        'contact': c.material('contact', (1.0, 0.72, 0.36), rough=0.28, metal=1.0),
        'gunmetal': c.material('fader_cap', (0.045, 0.045, 0.05), rough=0.38, metal=0.85),
    }


def glass_cap(m):
    """Clear key caps: glTF transmission in the app."""
    b = m.node_tree.nodes['Principled BSDF']
    b.inputs['Transmission Weight'].default_value = 1.0
    b.inputs['IOR'].default_value = 1.49


# ───────────────────────────── keypad ─────────────────────────────

KEY = 17.1
KEY_PITCH = (19.7, 19.6)
KEYS_CY = 1.9  # key grid centre above the module centre
PANEL_DY = -0.95  # the keypad panel sits a little low: 8.0 mm rim below, 9.9 mm above
LABEL_CY = -47.18 + 8.0 + 3.9  # COOLER MASTER bar, flush with the bottom of the panel
KEY_TOP = 2.7  # caps stand this far above the chassis top


def keypad(m, root, font):
    cuts = []
    for i in range(15):
        x, y = key_xy(i)
        cuts.append(c.cutter(f'cut_key{i}', c.rounded_poly(KEY + 0.5, KEY + 0.5, 2.4, 4, x, y), H - 2.5, H + 2))
    cuts.append(c.cutter('cut_label', c.rounded_poly(97.0, 7.8, 0.8, 3, 0, LABEL_CY), H - 1.3, H + 2))
    body, _ = c.chassis('keypad_body', 4, 3, inset=8.95, mat=m['body'], panel_mat=m['panel'], parent=root, cuts=cuts, panel_dy=PANEL_DY)

    floor = H - 0.8
    for i in range(15):
        x, y = key_xy(i)
        cap = c.prism(f'key_{i:02d}', c.rounded_poly(KEY, KEY, 2.2, 4), floor - 1.5, H + KEY_TOP, m['cap'], root)
        c.bevelled(cap, 1.1, seg=4)
        c.place(cap, x, y)
        cap['control'] = 'key'
        cap['index'] = i
        scr = c.prism(f'key_{i:02d}_screen', c.rounded_poly(15.0, 15.0, 1.2, 3), floor + 0.3, floor + 0.35, m['screen'], cap)
        c.planar_uv(scr, -7.5, -7.5, 15.0, 15.0)
    # Label bar: dark strip with spaced lettering.
    c.prism('keypad_label', c.rounded_poly(97.0, 7.8, 0.8, 3, 0, LABEL_CY), H - 1.3, H - 1.0, m['dark'], root)
    c.text_mesh('keypad_label_text', 'COOLER MASTER', 2.6, m['print'], font, (0, LABEL_CY, H - 1.0), extrude=0.02, spacing=1.9, parent=root)
    return body


def key_xy(i):
    col, row = i % 5, i // 5
    return ((col - 2) * KEY_PITCH[0], KEYS_CY + (1 - row) * KEY_PITCH[1])


# ───────────────────────────── faders ─────────────────────────────

FADER_PITCH = 20.95
SLOT = (3.1, 39.5)
TRAVEL = 27.0
# Cap: the CAD model in fader_cap.obj (15 × 15 × 10 mm, a rounded plate with an arch on it, the
# arch facing the user), centred on the stem and floating just above the panel.
CAP_OBJ = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'fader_cap.obj')
CAP_Z = H + 0.2
LED_INSET = 0.2


def fader(m, root, _font):
    cuts = [c.cutter(f'cut_slot{i}', c.rounded_poly(*SLOT, 1.5, 4, fader_x(i), 0), H - 4, H + 2) for i in range(5)]
    body, _ = c.chassis('fader_body', 4, 2, inset=5.8, mat=m['body'], panel_mat=m['panel'], parent=root, cuts=cuts)
    for i in range(5):
        x = fader_x(i)
        # The slot lights from its bottom (user) end up to the cap, like a level meter: the strip's
        # origin is at that end, the app scales it along Y (`length_mm` is the full strip).
        length = SLOT[1] - 2 * LED_INSET
        led = c.prism(f'fader_{i}_led', c.rounded_poly(SLOT[0] - 0.4, length, 1.3, 4, 0, length / 2), H - 3.6, H - 3.3, m['led'], root)
        c.place(led, x, -SLOT[1] / 2 + LED_INSET)
        led['led'] = 'fader'
        led['index'] = i
        led['length_mm'] = length
        cap = fader_cap(f'fader_{i}', m)
        cap.parent = root
        c.place(cap, x, 0)
        cap['control'] = 'fader'
        cap['index'] = i
        cap['travel_mm'] = TRAVEL  # the cap moves along local Y, ±travel/2, 100 % at +Y
    return body


def fader_x(i):
    return (i - 2) * FADER_PITCH


def fader_cap(name, m):
    before = set(bpy.data.objects)
    bpy.ops.wm.obj_import(filepath=CAP_OBJ, forward_axis='NEGATIVE_Z', up_axis='Y')
    cap = next(o for o in bpy.data.objects if o not in before)
    cap.name = name
    me = cap.data
    me.transform(cap.matrix_basis)  # the importer's axis conversion
    cap.matrix_basis = Matrix.Identity(4)
    xs, ys, zs = zip(*(v.co[:] for v in me.vertices))
    me.transform(Matrix.Translation((-(min(xs) + max(xs)) / 2, -(min(ys) + max(ys)) / 2, CAP_Z - min(zs))))
    for u in list(cap.users_collection):
        u.objects.unlink(cap)
    bpy.context.collection.objects.link(cap)
    me.materials.clear()
    me.materials.append(m['gunmetal'])
    stem = c.prism(f'{name}_stem', c.rounded_poly(2.2, 5.0, 0.6, 2), H - 3.0, CAP_Z + 0.2, m['dark'], cap)
    stem.parent = cap
    return cap


# ───────────────────────────── knobs ─────────────────────────────

# Two below, one above (index order of KNOB_CENTERS in lib/geometry.ts).
KNOBS = [(-14.9, -13.2), (14.9, -13.2), (0.0, 10.6)]
KNOB_R = 7.15
KNOB_H = 15.5


def knob(m, root, _font):
    cuts = [c.cutter(f'cut_knob{i}', c.circle(KNOB_R + 0.5, 64, x, y), H - 2, H + 2) for i, (x, y) in enumerate(KNOBS)]
    body, _ = c.chassis('knob_body', 2, 2, inset=5.7, mat=m['body'], panel_mat=m['panel'], parent=root, cuts=cuts)
    floor = H - 0.8
    for i, (x, y) in enumerate(KNOBS):
        ring = c.ring(f'knob_{i}_led', c.circle(10.6, 64, x, y), c.circle(KNOB_R + 0.4, 64, x, y), floor - 0.3, floor + 0.3, m['led'], root)
        ring['led'] = 'knob'
        ring['index'] = i
        k = c.prism(f'knob_{i}', c.teeth(KNOB_R, KNOB_R - 0.35, 60), floor - 1.0, floor + KNOB_H * 0.62, m['rubber'], root)
        top = c.prism(f'knob_{i}_top', c.circle(KNOB_R, 64), floor + KNOB_H * 0.62, floor + KNOB_H, m['metal'], k)
        c.bevelled(top, 0.5, seg=2)
        c.place(k, x, y)
        k['control'] = 'knob'
        k['index'] = i
    return body


# ───────────────────────────── dial ─────────────────────────────

DIAL_R = (26.45, 25.5)  # tooth tips, roots
DIAL_IN = 23.9  # glass radius
DIAL_TOP = 8.0  # ring height above the chassis top
SCREEN_R = 16.5  # 1.3" round 240 × 240 LCD


def dial(m, root, _font):
    cuts = [c.cutter('cut_dial', c.circle(DIAL_R[0] + 0.6, 96), H - 2, H + 2)]
    body, _ = c.chassis('dial_body', 2, 2, inset=3.5, mat=m['body'], panel_mat=m['panel'], parent=root, cuts=cuts)
    floor = H - 0.8
    ring = c.ring('dial_ring', c.teeth(DIAL_R[0], DIAL_R[1], 64), c.circle(DIAL_IN, 320), floor - 1.0, H + DIAL_TOP, m['rubber'], root)
    ring['control'] = 'dial'
    lip = c.ring('dial_ring_top', c.circle(DIAL_R[1] - 0.2, 128), c.circle(DIAL_IN, 128), H + DIAL_TOP - 0.01, H + DIAL_TOP + 0.4, m['dark'], ring)
    lip.parent = ring
    glass = c.prism('dial_glass', c.circle(DIAL_IN, 128), floor - 1.0, H + DIAL_TOP - 1.0, m['glass'], root)
    glass['control'] = 'dial'
    # Clear of the glass top by a fraction of a millimetre: coplanar faces flicker in the app.
    scr = c.prism('dial_screen', c.circle(SCREEN_R, 128), H + DIAL_TOP - 0.8, H + DIAL_TOP - 0.7, m['screen'], root)
    c.planar_uv(scr, -SCREEN_R, -SCREEN_R, 2 * SCREEN_R, 2 * SCREEN_R)
    return body


# ───────────────────────────── rollers ─────────────────────────────

ROLL_R = 6.0
ROLL_LEN = 42.3
ROLL_MID = 10.6
ROLL_END = 7.0
ROLL_Z = H - 1.5  # axis height: the rollers stand well proud of the top (photos)
ROLL_RIBS, ROLL_RIB_D = 24, 0.85


def ribbed(r, n, depth, steps=8):
    """Roller section: rounded ribs all round with narrow grooves between them."""
    pts = []
    for k in range(n * steps):
        a = 2 * math.pi * k / (n * steps)
        g = ((1 - math.cos(n * a)) / 2) ** 3  # 0 on a rib, 1 at the bottom of a groove
        rr = r - depth * g
        pts.append((rr * math.cos(a), rr * math.sin(a)))
    return pts


def roller(m, root, _font):
    total = 2 * ROLL_LEN + ROLL_MID + 2 * ROLL_END
    trough = c.cutter('cut_trough', c.rounded_poly(total + 2.0, 2 * ROLL_R + 2.4, ROLL_R + 1.2, 10), ROLL_Z - ROLL_R - 1.2, H + 2)
    c.bevelled(trough, 2.5, seg=4)
    body, _ = c.chassis('roller_body', 4, 1, inset=3.0, recess=0.4, corner=4.0, mat=m['body'], panel_mat=m['panel'], parent=root, cuts=[trough])
    for side, sx in (('left', -1), ('right', 1)):
        x = sx * (ROLL_MID + ROLL_LEN) / 2
        r = cylinder_x(f'roller_{side}', ribbed(ROLL_R, ROLL_RIBS, ROLL_RIB_D), ROLL_LEN - 0.4, m['rubber'])
        r.parent = root
        c.place(r, x, 0, ROLL_Z)
        r['control'] = 'roller'
        r['side'] = side
        e = cylinder_x(f'roller_{side}_end', c.circle(ROLL_R + 0.2, 48), ROLL_END - 0.6, m['dark'])
        e.parent = root
        c.place(e, sx * (ROLL_MID / 2 + ROLL_LEN + ROLL_END / 2), 0, ROLL_Z)
    mid = cylinder_x('roller_divider', c.circle(ROLL_R + 0.3, 48), ROLL_MID - 0.6, m['dark'])
    mid.parent = root
    c.place(mid, 0, 0, ROLL_Z)
    for dx in (-2.2, 2.2):
        g = cylinder_x('roller_divider_ring', c.circle(ROLL_R + 0.45, 48), 0.8, m['metal'])
        g.parent = mid
        g.location = (dx, 0, 0)
    return body


def cylinder_x(name, outline, length, mat):
    """A prism along X centred on its origin, from a YZ outline."""
    ob = c.prism(name, outline, -length / 2, length / 2, mat)
    for v in ob.data.vertices:
        y, z, x = v.co
        v.co = (x, y, z)
    ob.data.update()
    return ob


BUILDERS = {'keypad': keypad, 'fader': fader, 'knob': knob, 'dial': dial, 'roller': roller}
FOOT = {'keypad': (4, 3), 'fader': (4, 2), 'knob': (2, 2), 'dial': (2, 2), 'roller': (4, 1)}


# Contact boss on the underside: a 5.56 mm square, 2.05 mm tall, with four round contacts (Ø1.5,
# 2.5 mm grid) that the Base's spring pins press on. Measured on the bottom scan: every module has
# one, by the bottom edge near the right corner (the roller: centred, near its right end), which
# matches the Base's socket offsets within a cell. Positions are the centre in the natural frame.
BOSS = 5.56
BOSS_H = 2.05
CONTACT_D, CONTACT_PITCH = 1.5, 2.5
# Locating dimples for the Base's domes: one under every cell centre (caliper: Ø3.55, 2.3 deep).
DIMPLE_D, DIMPLE_DEPTH = 3.55, 2.3


def dimples(kind, root):
    body = next(o for o in root.children if o.name == f'{kind}_body')
    cw, ch = FOOT[kind]
    cuts = [c.cutter('cut_dimple', c.circle(DIMPLE_D / 2, 32, (i - (cw - 1) / 2) * c.CELL, (j - (ch - 1) / 2) * c.CELL), -1, DIMPLE_DEPTH)
            for i in range(cw) for j in range(ch)]
    c.boolean(body, cuts)


def boss_centre(kind):
    w, h = (n * c.CELL - c.GAP for n in FOOT[kind])
    if kind == 'roller':
        return (w / 2 - 3.8, 0.0)
    return (w / 2 - 13.8, -h / 2 + 5.2)


def contact_boss(kind, m, root):
    x, y = boss_centre(kind)
    c.prism('contact_boss', c.rounded_poly(BOSS, BOSS, 0.4, 3, x, y), -BOSS_H, 0.01, m['dark'], root)
    for dx in (-CONTACT_PITCH / 2, CONTACT_PITCH / 2):
        for dy in (-CONTACT_PITCH / 2, CONTACT_PITCH / 2):
            c.prism('contact', c.circle(CONTACT_D / 2, 24, x + dx, y + dy), -BOSS_H - 0.03, -BOSS_H + 0.01, m['contact'], root)


def build(kind, font):
    m = mats()
    glass_cap(m['cap'])
    root = c.empty(kind, (0, 0, 0))
    root['module'] = kind
    root['cells'] = list(FOOT[kind])
    BUILDERS[kind](m, root, font)
    contact_boss(kind, m, root)
    dimples(kind, root)
    for ob in [o for o in bpy.data.objects if o.type == 'MESH']:
        c.smooth(ob, 35)
    return root


def main():
    argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    kinds = list(BUILDERS) if not argv or argv[0] == 'all' else argv[0].split(',')
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.abspath(argv[1] if len(argv) > 1 else os.path.join(here, '../../app/src/assets/hub3d'))
    render_dir = argv[2] if len(argv) > 2 else None
    os.makedirs(out_dir, exist_ok=True)
    for kind in kinds:
        c.reset()
        font = c.load_font()
        root = build(kind, font)
        root.scale = (0.001,) * 3
        c.export_glb(os.path.join(out_dir, f'{kind}.glb'))
        root.scale = (1,) * 3
        print('exported', kind)
        if render_dir:
            w, h = FOOT[kind]
            span = max(w, h) * c.CELL
            d = span * 2.2
            c.render_views(
                os.path.join(render_dir, f'{kind}.png'),
                {'persp': ((-0.45 * d, -0.85 * d, 0.8 * d), (0, 0, H)), 'low': ((-0.2 * d, -1.0 * d, 0.25 * d), (0, 0, H + 3))},
                ortho=(span + 10, (1000, int(1000 * (h * c.CELL + 10) / (w * c.CELL + 10)))),
                size=(1200, 800),
                samples=32,
            )


main()
