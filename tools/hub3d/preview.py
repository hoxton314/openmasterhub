"""Assemble the exported GLBs on the Base and render, to check them together (and the GLBs themselves).

blender -b -P tools/hub3d/preview.py -- [render dir]
"""

import math
import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, '../../app/src/assets/hub3d')
W, D = 6 * c.CELL, 4 * c.CELL

# (module, col, row, rotation°) on the landscape Base, cells from the top-left.
LAYOUTS = {
    'desk': [('keypad', 0, 0, 0), ('roller', 0, 3, 0), ('knob', 4, 0, 0), ('dial', 4, 2, 0)],
    'mixer': [('fader', 0, 0, 0), ('roller', 0, 2, 0), ('knob', 4, 0, 0), ('dial', 4, 2, 0)],
}
FOOT = {'keypad': (4, 3), 'fader': (4, 2), 'knob': (2, 2), 'dial': (2, 2), 'roller': (4, 1)}


def load(kind):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(os.path.join(ASSETS, f'{kind}.glb')))
    new = [o for o in bpy.data.objects if o not in before]
    roots = [o for o in new if o.parent is None]
    holder = bpy.data.objects.new(f'{kind}_holder', None)
    bpy.context.collection.objects.link(holder)
    for r in roots:
        r.parent = holder
    # The importer converts the GLB metres to the scene unit (mm) by itself.
    return holder


def main():
    argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    out = argv[0] if argv else '/tmp'
    for name, layout in LAYOUTS.items():
        c.reset()
        load('base')
        for kind, col, row, rot in layout:
            w, h = FOOT[kind]
            if rot % 180:
                w, h = h, w
            m = load(kind)
            m.location = (-W / 2 + (col + w / 2) * c.CELL, D / 2 - (row + h / 2) * c.CELL, 0)
            m.rotation_euler = (0, 0, -math.radians(rot))
        c.render_views(
            os.path.join(out, f'hub_{name}.png'),
            {'persp': ((-150, -300, 260), (0, 0, 0)), 'low': ((-260, -220, 90), (0, 0, 0))},
            size=(1600, 1100),
            samples=48,
        )


main()
