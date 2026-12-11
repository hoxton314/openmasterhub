# MasterHUB 3D models

Parametric Blender scripts that build the hub for the app's 3D view. They write GLBs to
`app/src/assets/hub3d/` and, optionally, Cycles renders for checking against the reference scans
and photos.

```sh
blender -b --factory-startup -P tools/hub3d/base.py    -- app/src/assets/hub3d/base.glb [render.png]
blender -b --factory-startup -P tools/hub3d/modules.py -- all app/src/assets/hub3d [render dir]
blender -b --factory-startup -P tools/hub3d/preview.py -- [render dir]   # the GLBs assembled on the Base
```

- Measurements come from 300 dpi flatbed scans of every side (checked against a ruler) and
  product photos; millimetres in the scripts, metres in the GLB. One socket cell is 31.65 mm
  (`CELL`); a module's footprint is cells × `CELL` less a 0.6 mm gap, its chassis 12.8 mm tall.
- Blender axes: X right, Y away, Z up, Z = 0 on the Base's top surface. Every GLB is centred on
  its footprint. The Base is modelled as it lies in the scan (landscape, VERTICAL/HORIZONTAL print
  bottom left); modules in the app's natural orientation (`lib/geometry.ts`).
- Lettering uses Archivo (OFL), read from `app/node_modules/@fontsource/archivo`; run `npm ci`
  in `app/` first or the scripts fall back to Blender's own font.
- The fader cap is a CAD model (`fader_cap.obj`, millimetres, Y up) imported as is.
- Never commit the reference scans: they show serial numbers.

## Node names (the contract with the app)

Controls carry `extras.control` (and `index` or `side`); LED parts carry `extras.led`.

| GLB | Nodes |
|---|---|
| base | `base_body`, `base_domes` (locating domes), `base_led_logo` (glossy hex window), `base_led_edge` (side strip), `anchor_grid_origin`; the small parts are one mesh per material (`base_pins`, `base_sockets`, `base_ports`, `base_feet`, `base_print`, `base_ridge`) |
| keypad | `key_00…14` (clear caps, row-major from top left), each with a `key_NN_screen` child: 15 mm square, UV 0..1, image top at +Y |
| fader | `fader_0…4` caps (move along local Y by `extras.travel_mm`, 100 % at +Y), `fader_N_led` slot light |
| knob | `knob_0…2` (pivot on the knob axis; 0 and 1 below, 2 above), `knob_N_led` rings |
| dial | `dial_ring` (pivot at the centre), `dial_glass`, `dial_screen` (33 mm disc, UV 0..1) |
| roller | `roller_left`, `roller_right` (pivot on the roller axis, along X) |

The app's 3D view (`app/src/lib/hub3d/scene.ts`) finds controls by these extras and the
screens and LEDs by these names; keep them stable when changing the models.

Materials the app recolours or retextures: `screen` (keys and dial), `led`, `base_led_edge`,
`hub_logo_window`.
