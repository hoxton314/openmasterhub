# Hardware investigations

Open questions about the MasterHUB hardware that the USB protocol doesn't answer: what each
connector on the Base does, whether Bases can be chained, and what a custom module would need.
Anything marked "verified" was checked on hardware. The rest is a hypothesis or a plan.

## Connectors on the Base

Each Base has four USB-C ports, two on each of two edges, so a cable fits whichever way the Base
is turned:

| Label | Count | What it does |
|---|---|---|
| (none / USB) | 2 | Connection to the PC. Feeds the Prolific hub tree and powers the Base and modules |
| DisplayPort | 2 | Unknown. See below |

Some reviews call the "DisplayPort" ports mini-DisplayPort. On our unit they are USB-C. Cooler
Master has never said what they are for. Reviews guess "for future display modules".

## The "DisplayPort" USB-C port

### What we know (verified 2026-12-07)

The tests used a Linux laptop with a Thunderbolt/DisplayPort-capable USB-C port and a
Thunderbolt cable that drives an external monitor from the same laptop. The laptop side was read
with [`tools/typec-probe.sh`](../tools/typec-probe.sh) (the same sysfs files).

| Test | Result |
|---|---|
| Laptop → DisplayPort port, Base connected to the PC | The laptop sees a USB-C partner that speaks USB PD. Laptop is host and source, the Base a sink |
| Alt modes offered by the Base | **None** (`number_of_alternate_modes: 0`), so no DisplayPort (`ff01`). The laptop's own port does offer `ff01` |
| Discover Identity | No reply (no `identity/` in sysfs) |
| USB data | None: `usb_communication_capable=0`, nothing new on the laptop or on the PC's MasterHUB tree |
| Display | No DRM connector changed to `connected`, no Thunderbolt link |
| Laptop only, Base's main cable unplugged | Base and modules stay **dark**: the port doesn't power the Base |
| Same, read on the laptop | `port0-partner` is **still present**: the PD controller behind the port runs on that port's own VBUS |

The PD data the laptop reported for the partner looked wrong and shouldn't be trusted until it is
sniffed on the wire:
- Sink capabilities: one fixed PDO of 12.75 V / 7.69 A. That's outside the PD spec (5 A at most,
  12.75 V isn't a standard fixed voltage), so it's a garbled reply or a UCSI decoding problem.
- Source capabilities: 5/9/15 V at 3 A, 20 V at 5 A and a 5–16 V PPS range. That's the profile
  of a 100 W charger, probably left over from an earlier partner on the laptop's port. The
  partner's `usb_power_delivery_revision` was `0.0`.

### What we know about the rest of the Base (verified)

- The whole Base USB tree is **USB 2.0**: nine Prolific `067b:2586` hubs, modules at 480 or
  12 Mbit/s, no SuperSpeed companion hub. Video can't go over the USB side.
- Every downstream port of the hub tree is accounted for by the 27 module sockets and the Base
  MCU (`app-architecture.md` §2.2). There's no spare hub port for another USB-C output.
- A USB stick on the **second main USB-C port** (the first one connected to the PC) did not
  enumerate and caused no kernel events. The second main port isn't a downstream port.
- Nothing in the vendor app or SDK (`docs/protocol-*.md`) mentions DisplayPort or video.

### Hypotheses, most likely first

1. **A video and power input for a display module that was never released.** The PD controller
   would offer DisplayPort alt mode only when such a module sits in a socket, and route the
   high-speed lanes (and maybe VBUS) to the module socket contacts. This fits all the tests.
2. **The feature was dropped.** The PD controller is populated (or required by the connector) but
   nothing is routed behind it.
3. **A video output.** Unlikely: the Base has no video source, and the USB side is USB 2.0.

### Plan

The steps go from safe to invasive. None of them sends anything to the modules, so the
hardware-mode rule (`docs/PROTOCOL.md`) doesn't come into play.

Safety for all steps:
- Don't connect two PCs to the two main ports at once, and don't connect the main port of one
  Base to the main port of another.
- Use a current-limited source (a USB-C meter or a bench supply with a PD trigger) when
  feeding the DisplayPort port anything other than a laptop. We don't know what is behind VBUS.
- Keep serial numbers out of captures and photos that get committed.

**1. Continuity map (multimeter, everything unplugged).** Needs a USB-C breakout board (plug, all
24 pins on pads) and a multimeter in continuity/diode mode.
- Map every pin of the DisplayPort port (A1–A12, B1–B12) to the contacts of each module
  socket. Note which ones are shorted, which ones show a diode drop, and which are open. The
  high-speed pairs (TX1± A2/A3, RX1± B11/B10, TX2± B2/B3, RX2± A11/A10) and SBU1/2 (A8/B8)
  matter most. Reaching a socket means the port was wired for a module.
- Check whether the two DisplayPort ports are wired in parallel.
- Check whether D+/D− (A6/A7, B6/B7) of the two main ports are wired in parallel. If they are,
  that confirms they are alternative connections to the PC (see *Several Bases* below).
- Note how many contacts a socket has and which of them a module actually uses. The modules'
  own contacts (with the module off the Base) show the minimum: GND, VBUS, D+, D−. Contacts that
  no shipping module uses are candidates for the display lanes.

**2. PD on the wire.** Needs a PD sniffer between the source and the Base, e.g. a ChromeOS
Twinkie, a POWER-Z KM003C or a Cynthion. Capture:
- the full contract: Source_Capabilities, Request, Accept/PS_RDY. That replaces the doubtful
  UCSI numbers above.
- whether the Base answers Discover Identity / SVIDs / Modes at all, and with what VID/PID.
  That identifies the PD controller and maybe the intended product.
- the same with the Base's main cable connected or not, and with each module type in the
  sockets nearest the port. If the answer changes with a module attached, the controller
  is checking for a display module.

On the laptop, run `tools/typec-probe.sh <label> > probe-<label>.txt` for each variation so the
runs can be compared.

**3. Teardown.** Opening the Base settles it. Look for:
- the PD controller part number, and its datasheet (alt-mode support? firmware or fixed
  config?).
- a DisplayPort mux, redriver or bridge (a chip between the connector and the sockets), or
  traces that run directly to socket contacts.
- unpopulated footprints next to the DisplayPort ports, and where the ports' VBUS goes.
- how the main ports reach the top Prolific hub (a mux, or wired in parallel).

Photograph both sides of the board and the socket contacts. Don't commit photos that show serial
labels.

**4. Write it down.** Update this file with the pin map, the PD capture summary and the part
numbers, and move confirmed facts into *What we know*.

## Several Bases

The vendor app supports several Bases at once (it shows one at a time). `masterhubd` drives
several: each module belongs to the Base whose USB port path is a prefix of its own (on the same
controller), and the app draws every Base side by side. Bases are ordered by USB bus and port;
the first is the main one (its tilt sensor turns modules whose own Base has none). Identical
modules show the same controls unless a profile gives one its own (`[[profile.module]]`).

**Chaining Bases probably doesn't work:**
- The second main port isn't a downstream port (the USB stick test above), and the hub tree has
  no spare port. Connecting the main port of one Base to the main port of another would join
  two upstream sides, which doesn't enumerate.
- USB allows at most 5 hub levels between the host and a device. A Base already uses 3 (top
  hub, second level, the hub at the socket). A second Base behind the first would put its
  modules 5–6 levels deep, at or over the limit.
- One PC port would power every module of both Bases. The keypad and the dial each ask for
  288 mA.

**What works:** each Base on its own cable to the PC, or behind a powered USB hub (one more hub
level, 4 in total).

## Custom modules

A module is a plain USB 2.0 device on one of the Base's hub ports. Nothing in the protocol ties
a module to the Base: there's no handshake, and `masterhubd` works out the socket from the USB
port path. So a custom module would be:
- **Electronics:** a microcontroller with USB device support (RP2040, ESP32-S3 with TinyUSB)
  wired to the socket's GND, VBUS, D+ and D−. It must use its own USB VID/PID, not Cooler
  Master's `2516`.
- **Software:** a new module kind in `masterhub-proto` and `masterhubd`, and a widget in the
  app. The vendor app will ignore it.
- **Mechanics, the hard part:** the socket pinout (step 1 above maps it), matching the contacts
  (spring pins) and magnets, and a case that matches the shipping modules' grid unit so it fits
  next to them (measure a module; the app's 129 px cells in `app-architecture.md` §2.3 are
  screen pixels, not millimetres).
- **Power:** stay within what a hub port gives; the shipping display modules ask for 288 mA.

### Module socket (measured 2026-12-11, caliper + multimeter)

- **Socket:** a 6.4 × 6.4 mm well, 2.0 mm deep, with four spring pins (Ø0.5) on a 2.5 mm grid.
  Its centre is 10 mm from a locating dome (Ø3.5, 1.85 tall) at a cell centre. Domes sit on a
  checkerboard of cell centres; cell 31.65 mm, a 1 × 1 module is 31 × 31 mm.
- **Module:** a 5.56 × 5.56 mm boss, 2.05 mm tall, with four round contacts (Ø1.5, 2.5 mm grid).
  Every cell has a dimple (Ø3.55, 2.3 deep) for the dome.
- **Pinout, top view of the Base, socket seen from its dome:** of the two pins nearer the dome,
  the one on the left is **VBUS (+5 V, always on, even with no module)** and the one on the right
  is **GND** (continuity to the USB-C shell). The two pins away from the dome are D+ and D−
  (which is which not yet known). Checked on two sockets with their domes on opposite sides: the
  second is the first turned 180°.
- **Why modules work in any of four orientations:** nothing is switched. Turning a module moves
  its boss to a different socket around the same dome, and every socket is turned to face its
  dome, so the module always sees the same pinout.
