"""Shared helpers for the MasterHUB model scripts (run inside Blender, see README.md).

Units are millimetres in the scripts; export scales to metres. Blender axes: X right, Y away
from the viewer (the Base's far edge), Z up, with the top surface of the Base at Z = 0.
"""

import math

import bmesh
import bpy

# One socket cell, measured on the Base scan (300 dpi, checked against a ruler).
CELL = 31.65


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.unit_settings.system = 'METRIC'
    s.unit_settings.scale_length = 0.001
    s.unit_settings.length_unit = 'MILLIMETERS'


def material(name, color, rough=0.5, metal=0.0, emit=None, coat=0.0):
    m = bpy.data.materials.get(name) or bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes['Principled BSDF']
    b.inputs['Base Color'].default_value = (*color, 1)
    b.inputs['Roughness'].default_value = rough
    b.inputs['Metallic'].default_value = metal
    if coat:
        b.inputs['Coat Weight'].default_value = coat
    if emit:
        b.inputs['Emission Color'].default_value = (*emit[0], 1)
        b.inputs['Emission Strength'].default_value = emit[1]
    return m


def rounded_poly(w, h, r, seg=12, cx=0.0, cy=0.0):
    """Corner points of a w×h rounded rectangle, counter-clockwise."""
    r = min(r, w / 2, h / 2)
    pts = []
    for qx, qy, a0 in ((1, 1, 0), (-1, 1, 90), (-1, -1, 180), (1, -1, 270)):
        ox, oy = cx + qx * (w / 2 - r), cy + qy * (h / 2 - r)
        for i in range(seg + 1):
            a = math.radians(a0 + 90 * i / seg)
            pts.append((ox + r * math.cos(a), oy + r * math.sin(a)))
    return pts


def rounded_hex(pts, r, seg=8):
    """Round the corners of a convex polygon with radius r."""
    out = []
    n = len(pts)
    for i in range(n):
        p0, p1, p2 = pts[i - 1], pts[i], pts[(i + 1) % n]
        v1 = (p0[0] - p1[0], p0[1] - p1[1])
        v2 = (p2[0] - p1[0], p2[1] - p1[1])
        l1, l2 = math.hypot(*v1), math.hypot(*v2)
        u1, u2 = (v1[0] / l1, v1[1] / l1), (v2[0] / l2, v2[1] / l2)
        ang = math.acos(max(-1, min(1, u1[0] * u2[0] + u1[1] * u2[1])))
        d = r / math.tan(ang / 2)
        a = (p1[0] + u1[0] * d, p1[1] + u1[1] * d)
        b = (p1[0] + u2[0] * d, p1[1] + u2[1] * d)
        bis = (u1[0] + u2[0], u1[1] + u2[1])
        bl = math.hypot(*bis)
        c = (p1[0] + bis[0] / bl * r / math.sin(ang / 2), p1[1] + bis[1] / bl * r / math.sin(ang / 2))
        a0 = math.atan2(a[1] - c[1], a[0] - c[0])
        a1 = math.atan2(b[1] - c[1], b[0] - c[0])
        da = (a1 - a0 + math.pi) % (2 * math.pi) - math.pi
        for k in range(seg + 1):
            t = a0 + da * k / seg
            out.append((c[0] + r * math.cos(t), c[1] + r * math.sin(t)))
    return out


def prism(name, pts, z0, z1, mat=None, parent=None):
    """Extrude a 2D outline (counter-clockwise) from z0 up to z1."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    bot = [bm.verts.new((x, y, z0)) for x, y in pts]
    top = [bm.verts.new((x, y, z1)) for x, y in pts]
    bm.faces.new(list(reversed(bot)))
    bm.faces.new(top)
    n = len(pts)
    for i in range(n):
        j = (i + 1) % n
        bm.faces.new((bot[i], bot[j], top[j], top[i]))
    bm.normal_update()
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    bpy.context.collection.objects.link(ob)
    if mat:
        me.materials.append(mat)
    if parent:
        ob.parent = parent
    return ob


def ring(name, outer, inner, z0, z1, mat=None, parent=None):
    """A band between two outlines with the same number of points."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    ob_, ot_ = [bm.verts.new((x, y, z0)) for x, y in outer], [bm.verts.new((x, y, z1)) for x, y in outer]
    ib_, it_ = [bm.verts.new((x, y, z0)) for x, y in inner], [bm.verts.new((x, y, z1)) for x, y in inner]
    n = len(outer)
    for i in range(n):
        j = (i + 1) % n
        bm.faces.new((ot_[i], ot_[j], it_[j], it_[i]))
        bm.faces.new((ob_[j], ob_[i], ib_[i], ib_[j]))
        bm.faces.new((ob_[i], ob_[j], ot_[j], ot_[i]))
        bm.faces.new((ib_[j], ib_[i], it_[i], it_[j]))
    bm.normal_update()
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    bpy.context.collection.objects.link(ob)
    if mat:
        me.materials.append(mat)
    if parent:
        ob.parent = parent
    return ob


def offset(pts, d):
    """Offset a convex counter-clockwise outline inwards by d (positive = smaller)."""
    cx = sum(p[0] for p in pts) / len(pts)
    cy = sum(p[1] for p in pts) / len(pts)
    out = []
    n = len(pts)
    for i in range(n):
        p0, p1, p2 = pts[i - 1], pts[i], pts[(i + 1) % n]
        t = (p2[0] - p0[0], p2[1] - p0[1])
        tl = math.hypot(*t) or 1
        nx, ny = -t[1] / tl, t[0] / tl  # left normal = inwards for CCW
        if (cx - p1[0]) * nx + (cy - p1[1]) * ny < 0:
            nx, ny = -nx, -ny
        out.append((p1[0] + nx * d, p1[1] + ny * d))
    return out


def cutter(name, pts, z0, z1):
    ob = prism(name, pts, z0, z1)
    ob.display_type = 'WIRE'
    ob.hide_render = True
    return ob


def boolean(target, cutters, op='DIFFERENCE'):
    """Apply one boolean per collection of cutters, then delete the cutters."""
    col = bpy.data.collections.new(f'{target.name}_cut')
    bpy.context.scene.collection.children.link(col)
    for c in cutters:
        for uc in list(c.users_collection):
            uc.objects.unlink(c)
        col.objects.link(c)
    mod = target.modifiers.new('cut', 'BOOLEAN')
    mod.operation = op
    mod.operand_type = 'COLLECTION'
    mod.collection = col
    mod.solver = 'MANIFOLD' if 'MANIFOLD' in mod.bl_rna.properties['solver'].enum_items.keys() else 'EXACT'
    apply_mods(target)
    for c in cutters:
        bpy.data.objects.remove(c)
    bpy.data.collections.remove(col)


def apply_mods(ob):
    bpy.ops.object.select_all(action='DESELECT')
    bpy.context.view_layer.objects.active = ob
    ob.select_set(True)
    for m in list(ob.modifiers):
        bpy.ops.object.modifier_apply(modifier=m.name)


def bevel(ob, width, seg=3, angle=30):
    m = ob.modifiers.new('bevel', 'BEVEL')
    m.width = width
    m.segments = seg
    m.limit_method = 'ANGLE'
    m.angle_limit = math.radians(angle)
    m.harden_normals = False
    return m


def smooth(ob, angle=35):
    """Smooth shading with sharp edges kept (by angle)."""
    bpy.context.view_layer.objects.active = ob
    for p in ob.data.polygons:
        p.use_smooth = True
    try:
        bpy.ops.object.select_all(action='DESELECT')
        ob.select_set(True)
        bpy.ops.object.shade_smooth_by_angle(angle=math.radians(angle))
    except Exception:
        pass


def empty(name, loc, parent=None, size=2.0):
    e = bpy.data.objects.new(name, None)
    e.empty_display_size = size
    e.location = loc
    bpy.context.collection.objects.link(e)
    if parent:
        e.parent = parent
    return e


def join(name, obs):
    """Join meshes into one object: one draw call in the app instead of one each."""
    bpy.ops.object.select_all(action='DESELECT')
    for ob in obs:
        ob.select_set(True)
    bpy.context.view_layer.objects.active = obs[0]
    bpy.ops.object.join()
    obs[0].name = obs[0].data.name = name
    return obs[0]


def export_glb(path):
    # Only the screens are textured; UVs anywhere else are dead weight in the file.
    for ob in bpy.data.objects:
        if ob.type == 'MESH' and not ob.name.endswith('_screen'):
            while ob.data.uv_layers:
                ob.data.uv_layers.remove(ob.data.uv_layers[0])
    bpy.ops.export_scene.gltf(
        filepath=path,
        export_format='GLB',
        export_apply=True,
        export_yup=True,
        export_extras=True,
        export_cameras=False,
        export_lights=False,
    )


# ─── shapes shared by the modules ───

GAP = 0.6  # between neighbouring modules
MODULE_H = 12.8  # chassis height above the Base


def circle(r, n=48, cx=0.0, cy=0.0, a0=0.0):
    return [(cx + r * math.cos(a0 + 2 * math.pi * i / n), cy + r * math.sin(a0 + 2 * math.pi * i / n)) for i in range(n)]


def teeth(r_out, r_in, n, cx=0.0, cy=0.0, top=0.45):
    """A toothed outline: n trapezoid teeth between radii r_in and r_out (top = tooth top share)."""
    pts = []
    for i in range(n):
        a = 2 * math.pi * i / n
        da = 2 * math.pi / n
        for f, r in ((0.0, r_in), ((1 - top) / 2 * 0.8, r_in), ((1 - top) / 2, r_out), ((1 + top) / 2, r_out), (1 - (1 - top) / 2 * 0.8, r_in)):
            pts.append((cx + r * math.cos(a + f * da), cy + r * math.sin(a + f * da)))
    return pts


def bevelled(ob, width, seg=3, angle=40):
    bevel(ob, width, seg, angle)
    apply_mods(ob)
    return ob


def chassis(name, cells_w, cells_h, inset, recess=0.8, corner=5.0, mat=None, panel_mat=None, parent=None, cuts=(), panel_dy=0.0):
    """A module body: rounded slab centred on the origin, sitting on Z = 0, with a recessed top panel.
    `cuts` are extra cutter objects (slots, holes) applied in the same boolean. Faces of the panel
    floor get `panel_mat`."""
    w, h = cells_w * CELL - GAP, cells_h * CELL - GAP
    body = prism(name, rounded_poly(w, h, corner, 12), 0, MODULE_H, mat, parent)
    bevelled(body, 2.2, seg=5, angle=40)
    pw, ph = w - 2 * inset, h - 2 * inset
    pc = cutter(f'{name}_panel', rounded_poly(pw, ph, max(corner - inset / 2, 2.0), 10, 0, panel_dy), MODULE_H - recess, MODULE_H + 2)
    bevelled(pc, min(0.6, recess * 0.7), seg=2)
    boolean(body, [pc, *cuts])
    # The boolean gives cut faces the cutters' (empty) slot: everything is body, then the panel floor.
    for p in body.data.polygons:
        p.material_index = 0
    if panel_mat:
        body.data.materials.append(panel_mat)
        k = len(body.data.materials) - 1
        floor = MODULE_H - recess
        for p in body.data.polygons:
            if p.normal.z > 0.95 and abs(p.center.z - floor) < 0.05:
                p.material_index = k
    return body, (pw, ph)


def place(ob, x, y, z=0.0):
    """Put geometry built around the local origin at (x, y, z) (rotations then pivot there)."""
    ob.location = (x, y, z)
    return ob


def lathe_disc(name, r, z0, z1, n=64, mat=None, parent=None, cx=0.0, cy=0.0):
    return prism(name, circle(r, n, cx, cy), z0, z1, mat, parent)


def planar_uv(ob, x0, y0, size_x, size_y):
    """UVs in 0..1 over a box in local XY, image top towards +Y (away)."""
    me = ob.data
    uv = me.uv_layers.new(name='UVMap')
    for loop in me.loops:
        v = me.vertices[loop.vertex_index].co
        uv.data[loop.index].uv = ((v.x - x0) / size_x, (v.y - y0) / size_y)


def text_mesh(name, body, size, mat, font=None, loc=(0, 0, 0), rot=(0, 0, 0), extrude=0.02, spacing=1.0, parent=None):
    bpy.ops.object.text_add(location=loc)
    tx = bpy.context.object
    tx.name = name
    tx.data.body = body
    if font:
        tx.data.font = font
    tx.data.resolution_u = 3
    tx.data.align_x = 'CENTER'
    tx.data.align_y = 'CENTER'
    tx.data.size = size
    tx.data.space_character = spacing
    tx.data.extrude = extrude
    tx.data.materials.append(mat)
    tx.rotation_euler = rot
    bpy.ops.object.convert(target='MESH')
    if parent:
        tx.parent = parent
    return tx


def load_font():
    """Archivo SemiBold (OFL, already an app dependency); None falls back to Blender's own font."""
    import os
    p = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../app/node_modules/@fontsource/archivo/files/archivo-latin-600-normal.woff')
    try:
        return bpy.data.fonts.load(os.path.abspath(p))
    except Exception:
        return None


def render_views(path, shots, ortho=None, size=(1600, 1100), samples=48):
    """Cycles CPU renders: shots = {tag: (camera location, target)}; ortho = (scale, height) for a top view."""
    import os

    import mathutils

    s = bpy.context.scene
    s.render.engine = 'CYCLES'
    s.cycles.device = 'CPU'
    s.cycles.samples = samples
    s.render.resolution_x, s.render.resolution_y = size
    if not s.world:
        s.world = bpy.data.worlds.new('w')
        s.world.use_nodes = True
        bg = s.world.node_tree.nodes['Background']
        bg.inputs['Color'].default_value = (0.5, 0.5, 0.52, 1)
        bg.inputs['Strength'].default_value = 0.6
        for name, loc, energy, sz in (('key', (-150, -200, 300), 2.0e6, 200), ('rim', (250, 250, 120), 8.0e5, 150)):
            ld = bpy.data.lights.new(name, 'AREA')
            ld.energy = energy
            ld.size = sz
            lo = bpy.data.objects.new(name, ld)
            lo.location = loc
            lo.rotation_euler = (-mathutils.Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
            s.collection.objects.link(lo)
    cam = bpy.data.cameras.get('cam') or bpy.data.cameras.new('cam')
    cam.lens = 60
    cam.clip_start = 1
    cam.clip_end = 5000
    co = bpy.data.objects.get('cam') or bpy.data.objects.new('cam', cam)
    if co.name not in s.collection.objects:
        s.collection.objects.link(co)
    s.camera = co
    base, ext = os.path.splitext(path)
    for tag, (loc, target) in shots.items():
        cam.type = 'PERSP'
        co.location = loc
        co.rotation_euler = (mathutils.Vector(target) - mathutils.Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
        s.render.filepath = f'{base}_{tag}{ext}'
        bpy.ops.render.render(write_still=True)
    if ortho:
        scale, (w, h) = ortho
        cam.type = 'ORTHO'
        cam.ortho_scale = scale
        s.render.resolution_x, s.render.resolution_y = w, h
        co.location = (0, 0, 400)
        co.rotation_euler = (0, 0, 0)
        s.render.filepath = f'{base}_top{ext}'
        bpy.ops.render.render(write_still=True)
