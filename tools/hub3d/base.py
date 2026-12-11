"""The MasterHUB Base (M0x64), modelled from 300 dpi flatbed scans of all six sides.

blender -b -P tools/hub3d/base.py -- [out.glb] [render.png]

Top view as in the scan (landscape, 6 × 4 cells, the VERTICAL/HORIZONTAL print bottom left):
X right, Y away. Positions are millimetres from the centre of the top surface.
"""

import math
import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

# ─── measurements (mm) ───
W, D, H = 6 * c.CELL, 4 * c.CELL, 13.0  # 189.9 × 126.6 × 13
CORNER = 6.0  # plan-view corner radius
EDGE = 1.3  # chamfer-like round on the top and bottom edges

# Socket pads (2×2 pogo contacts in a small recessed square), scan y flipped to +Y away.
PADS = [
    (25.9, -46.1), (89.4, -46.4), (-89.5, -14.1), (-26.0, -14.2), (25.8, -14.5), (37.4, -14.6),
    (89.3, -14.5), (-47.5, -4.3), (15.8, -4.6), (79.0, -4.7), (25.8, 17.3), (89.3, 17.1),
    (15.9, 27.2), (79.0, 27.0), (-89.6, 49.2), (-58.0, 49.2), (-26.2, 49.2), (5.6, 49.0),
    (25.7, 48.8), (37.3, 48.8), (89.2, 48.9), (-79.6, 59.2), (-47.9, 59.2), (-16.1, 59.0),
    (15.4, 58.9), (47.2, 58.9), (78.9, 58.8),
]
PADS = [(x, -y) for x, y in PADS]
PAD = 6.4  # pad square (caliper)
PAD_DEPTH = 2.0  # socket well depth (caliper 2.01-2.03)
PIN_PITCH = 2.5  # 2 x 2 spring pins (scan: 2.54 x 2.51)
PIN_D = 0.5
PIN_TOP = -1.0  # free spring-pin tips stand 1 mm above the well floor
PAD10 = ((-37.1, 34.2), (19.6, 6.4))  # the 2 × 6 connector: centre, size

# Locating domes: a checkerboard of cell centres (caliper: Ø3.5, 1.85 tall; 10 mm from a socket centre).
DOME_D, DOME_H = 3.5, 1.85


def hole_centres():
    out = []
    for row in range(4):
        cols = (1, 3, 5) if row % 2 == 0 else (0, 2, 4)
        for col in cols:
            out.append((-W / 2 + (col + 0.5) * c.CELL, D / 2 - (row + 0.5) * c.CELL))
    return out


# Centre emblem: a thin raised hexagon line and a small glossy hex window (the logo LED).
BIG_HEX = [(21.9, 44.0), (-21.9, 44.0), (-35.6, 0.0), (-21.9, -44.0), (21.9, -44.0), (35.6, 0.0)]
SMALL_HEX = [(6.0, 13.2), (-6.0, 13.2), (-11.2, 0.0), (-6.0, -13.2), (6.0, -13.2), (11.2, 0.0)]

# Two pairs of USB-C sockets, both by the back-left corner: on the back edge near its left end and
# on the left edge near its front end. In each pair the "DisplayPort" one is nearer the corner.
PORTS = [
    ('back', -W / 2 + 22.9, 'port_back_displayport'),
    ('back', -W / 2 + 36.3, 'port_back_usb'),
    ('left', -D / 2 + 23.0, 'port_left_displayport'),
    ('left', -D / 2 + 36.3, 'port_left_usb'),
]
PORT_Z = -4.0


def on_edge(side, u, z, depth):
    """A point `depth` mm inside an edge, `u` along it, at height z."""
    return (u, D / 2 - depth, z) if side == 'back' else (-W / 2 + depth, u, z)

# Bottom: six round feet and two long grooves that hold the magnetic rubber stand (positions in
# top-view coordinates; which side each groove sits on is still to be confirmed).
FEET = [(x, y) for x in (-86.0, 0.0, 86.0) for y in (-54.0, 54.0)]
STAND_GROOVES = [((-1.5, 43.0), (97.0, 6.8)), ((-66.0, -2.0), (8.0, 97.0))]
GROOVE_DEPTH = 1.5


def load_font():
    """Archivo SemiBold (OFL, already an app dependency) for the lettering; Blender's own font otherwise."""
    p = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../app/node_modules/@fontsource/archivo/files/archivo-latin-600-normal.woff')
    try:
        return bpy.data.fonts.load(os.path.abspath(p))
    except Exception:
        return None


FONT = None


def main():
    global FONT
    argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    out = argv[0] if argv else os.path.join(os.path.dirname(__file__), '../../app/src/assets/hub3d/base.glb')
    render = argv[1] if len(argv) > 1 else None

    c.reset()
    FONT = load_font()
    print('font', FONT)
    m_body = c.material('hub_body', (0.018, 0.018, 0.02), rough=0.62)
    m_pad = c.material('hub_socket', (0.03, 0.03, 0.033), rough=0.5)
    m_print = c.material('hub_print', (0.09, 0.09, 0.095), rough=0.7)
    m_pin = c.material('hub_pin', (1.0, 0.72, 0.36), rough=0.28, metal=1.0)
    m_logo = c.material('hub_logo_window', (0.01, 0.01, 0.012), rough=0.08, coat=1.0, emit=((0.0, 0.0, 0.0), 0.0))
    m_ridge = c.material('hub_ridge', (0.03, 0.03, 0.034), rough=0.4)
    m_rubber = c.material('hub_rubber', (0.012, 0.012, 0.012), rough=0.92)
    m_port = c.material('hub_port', (0.55, 0.55, 0.58), rough=0.35, metal=1.0)

    root = c.empty('base', (0, 0, 0))

    # Body: rounded slab, top and bottom edges rounded.
    body = c.prism('base_body', c.rounded_poly(W, D, CORNER, seg=16), -H, 0, m_body, root)
    c.bevel(body, EDGE, seg=4, angle=40)
    c.apply_mods(body)

    cuts = []
    for i, (x, y) in enumerate(PADS):
        cuts.append(c.cutter(f'cut_pad{i}', c.rounded_poly(PAD, PAD, 0.5, 2, x, y), -PAD_DEPTH, 1))
    (px, py), (pw, ph) = PAD10
    cuts.append(c.cutter('cut_pad10', c.rounded_poly(pw, ph, 0.6, 2, px, py), -0.5, 1))
    logo = c.rounded_hex(SMALL_HEX, 2.2)
    cuts.append(c.cutter('cut_logo', c.offset(logo, 1.1), -0.6, 1))
    for side, u, _ in PORTS:
        cut = c.cutter('cut_port', c.rounded_poly(8.9, 3.2, 1.55, 6, u, PORT_Z), 0, 1)
        for v in cut.data.vertices:
            v.co = on_edge(side, v.co.x, v.co.y, -2 + 9 * v.co.z)
        cuts.append(cut)
    for (x, y), (w, h) in STAND_GROOVES:
        g = c.cutter('cut_groove', c.rounded_poly(w, h, min(w, h) / 2, 8, x, y), -H - 1, -H + GROOVE_DEPTH)
        c.bevel(g, 1.2, seg=4, angle=40)  # rounded floor
        c.apply_mods(g)
        cuts.append(g)
    c.boolean(body, cuts)

    # Locating domes, joined into base_domes below.
    for i, (x, y) in enumerate(hole_centres()):
        d = c.prism(f'dome_{i:02d}', c.circle(DOME_D / 2, 32, x, y), -0.1, DOME_H, m_body, root)
        c.bevelled(d, 0.9, seg=4)

    # Socket pads: dark floor with four gold contacts each.
    for i, (x, y) in enumerate(PADS):
        c.prism(f'socket_{i:02d}', c.rounded_poly(PAD, PAD, 0.5, 2, x, y), -PAD_DEPTH - 0.2, -PAD_DEPTH, m_pad, root)
        for dx in (-PIN_PITCH / 2, PIN_PITCH / 2):
            for dy in (-PIN_PITCH / 2, PIN_PITCH / 2):
                c.prism(f'socket_{i:02d}_pin', c.circle(PIN_D / 2, 16, x + dx, y + dy), -PAD_DEPTH, PIN_TOP, m_pin, root)
    c.prism('connector_12', c.rounded_poly(pw, ph, 0.6, 2, px, py), -0.7, -0.5, m_pad, root)
    for k in range(6):
        for dy in (-1.2, 1.2):
            c.prism('connector_12_pin', c.rounded_poly(1.5, 0.7, 0.3, 3, px - 7.3 + k * 2.92, py + dy), -0.5, -0.3, m_pin, root)

    # Logo window (glossy, lights with the Base LED) and its rim; the large hexagon is a thin ridge.
    c.prism('base_led_logo', c.offset(logo, 1.1), -0.6, -0.5, m_logo, root)
    c.ring('base_logo_rim', logo, c.offset(logo, 1.1), 0, 0.25, m_ridge, root)
    big = c.rounded_hex(BIG_HEX, 5.0, 10)
    c.ring('base_emblem', c.offset(big, -0.3), c.offset(big, 0.3), 0, 0.22, m_ridge, root)

    # USB-C tongues inside the port openings.
    for side, u, name in PORTS:
        t = c.prism(name, c.rounded_poly(6.6, 0.7, 0.3, 3, u, PORT_Z), 0, 1, m_port, root)
        for v in t.data.vertices:
            v.co = on_edge(side, v.co.x, v.co.y, 1.0 + 5.5 * v.co.z)
        t.data.update()

    # MASTER HUB emboss, centred on both long edges.
    # The letters are outlines: a raised letter with an inset copy cut out of it.
    for side, y, rz in (('front', -D / 2, 0.0), ('back', D / 2, math.pi)):
        face = [y - 0.03, y + 0.03][side == "back"]
        parts = []
        for kind, off, ext in (('outer', 0.0, 0.1), ('inner', -0.32, 0.4)):
            bpy.ops.object.text_add(location=(0, 0, 0))
            tx = bpy.context.object
            tx.name = f'base_label_{side}' if kind == 'outer' else 'cut_label'
            tx.data.body = 'MASTER HUB'
            if FONT:
                tx.data.font = FONT
            tx.data.resolution_u = 3
            tx.data.align_x = 'CENTER'
            tx.data.align_y = 'CENTER'
            tx.data.size = 5.9
            tx.data.space_character = 1.25
            tx.data.offset = off
            tx.data.extrude = ext
            tx.rotation_euler = (math.radians(90), 0, rz)
            tx.location = (0, face, -H / 2)
            bpy.ops.object.convert(target='MESH')
            parts.append(tx)
        outer, inner = parts
        outer.data.materials.append(m_ridge)
        c.boolean(outer, [inner])
        outer.parent = root

    # Orientation print around the bottom-left hole: VERTICAL / HORIZONTAL and a quarter fan.
    hx, hy = hole_centres()[-3]
    for k, r in enumerate((2.6, 4.2, 5.8, 7.4, 9.0, 10.6, 12.2)):
        arc = [(hx + (r + dr) * math.cos(math.radians(a)), hy + (r + dr) * math.sin(math.radians(a))) for dr in (0.4, -0.4) for a in (range(0, 91, 5) if dr > 0 else range(90, -1, -5))]
        c.prism(f'base_print_arc{k}', arc, -0.02, 0.03, m_print, root)
    for text, loc, rz in (('VERTICAL', (hx - 5.0, hy + 3.6), math.pi / 2), ('HORIZONTAL', (hx + 2.8, hy - 6.0), 0.0)):
        bpy.ops.object.text_add(location=(*loc, 0.0))
        tx = bpy.context.object
        tx.name = f'base_print_{text.lower()}'
        tx.data.body = text
        if FONT:
            tx.data.font = FONT
        tx.data.resolution_u = 3
        tx.data.align_x = 'CENTER'
        tx.data.align_y = 'CENTER'
        tx.data.size = 3.2
        tx.data.extrude = 0.025
        tx.data.materials.append(m_print)
        tx.rotation_euler = (0, 0, rz)
        bpy.ops.object.convert(target='MESH')
        tx.parent = root

    # Light strip around the sides near the bottom (the Base ARGB LEDs).
    m_led = c.material('base_led_edge', (0.6, 0.55, 0.9), rough=0.4, emit=((0.55, 0.45, 1.0), 3.0))
    strip = c.ring('base_led_edge', c.rounded_poly(W + 0.12, D + 0.12, CORNER + 0.06, 16), c.rounded_poly(W - 1.2, D - 1.2, CORNER - 0.6, 16), -11.4, -10.6, m_led, root)
    strip['led'] = 'base'

    # Bottom: rubber feet.
    for i, (x, y) in enumerate(FEET):
        circ = [(x + 2.5 * math.cos(a * math.pi / 12), y + 2.5 * math.sin(a * math.pi / 12)) for a in range(24)]
        c.prism(f'base_foot_{i}', circ, -H - 0.8, -H + 0.2, m_rubber, root)

    # Anchors for the app: the top-left of the socket grid and the logo LED.
    c.empty('anchor_grid_origin', (-W / 2, D / 2, 0), root)

    for ob in root.children:
        if ob.type == 'MESH':
            c.smooth(ob, 35)

    # The small parts (116 pins alone) as one mesh per material: the app draws each mesh separately.
    keep = {'base_body', 'base_led_logo', 'base_led_edge'}
    for mat, name in ((m_body, 'base_domes'), (m_pin, 'base_pins'), (m_pad, 'base_sockets'), (m_port, 'base_ports'), (m_rubber, 'base_feet'), (m_print, 'base_print'), (m_ridge, 'base_ridge')):
        c.join(name, [ob for ob in root.children if ob.type == 'MESH' and ob.name not in keep and ob.data.materials[:1] == [mat]])

    root.scale = (0.001, 0.001, 0.001)  # mm → m in the GLB
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    c.export_glb(os.path.abspath(out))
    root.scale = (1, 1, 1)
    print('exported', os.path.abspath(out))

    if render:
        do_render(render)


def do_render(path):
    import mathutils

    s = bpy.context.scene
    s.render.engine = 'CYCLES'
    s.cycles.device = 'CPU'
    s.cycles.samples = 48
    s.render.resolution_x, s.render.resolution_y = 1600, 1100
    s.render.film_transparent = False
    world = bpy.data.worlds.new('w')
    s.world = world
    world.use_nodes = True
    world.node_tree.nodes['Background'].inputs['Color'].default_value = (0.5, 0.5, 0.52, 1)
    world.node_tree.nodes['Background'].inputs['Strength'].default_value = 0.6

    for name, loc, energy, size in (('key', (-150, -200, 300), 2.0e6, 200), ('rim', (250, 250, 120), 8.0e5, 150)):
        ld = bpy.data.lights.new(name, 'AREA')
        ld.energy = energy
        ld.size = size
        lo = bpy.data.objects.new(name, ld)
        lo.location = loc
        lo.rotation_euler = (mathutils.Vector((0, 0, 0)) - mathutils.Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
        s.collection.objects.link(lo)

    cam = bpy.data.cameras.new('cam')
    cam.lens = 60
    cam.clip_start = 1
    cam.clip_end = 5000
    co = bpy.data.objects.new('cam', cam)
    s.collection.objects.link(co)
    s.camera = co

    base, ext = os.path.splitext(path)
    shots = {
        'persp': ((-170, -330, 260), (0, 0, -6)),
        'side': ((-60, -420, 30), (-40, 0, -6)),
        'back': ((-150, 280, 60), (-70, 63, -6)),
        'corner': ((-190, 150, 25), (-95, 63, -6)),
        'bottom': ((-120, -200, -260), (0, 0, -8)),
    }
    for tag, (loc, target) in shots.items():
        co.location = loc
        co.rotation_euler = (mathutils.Vector(target) - mathutils.Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
        cam.type = 'PERSP'
        s.render.filepath = f'{base}_{tag}{ext}'
        bpy.ops.render.render(write_still=True)
    # Orthographic top view at the scan's scale for an overlay comparison.
    cam.type = 'ORTHO'
    cam.ortho_scale = W + 10
    s.render.resolution_x = int((W + 10) / 25.4 * 150)
    s.render.resolution_y = int((D + 10) / 25.4 * 150)
    co.location = (0, 0, 400)
    co.rotation_euler = (0, 0, 0)
    s.render.filepath = f'{base}_top{ext}'
    bpy.ops.render.render(write_still=True)


main()
