# Cockpit displays (Guition ESP32-P4)

ESPHome configs for Guition's ESP32-P4 touch panels (ESP32-C6 for Wi-Fi). They read the
bridge's retained MQTT topics directly, so they work without Home Assistant. Home Assistant
manages the display itself (backlight, co-processor firmware) through the ESPHome API.

| Device file | Board | Screen | Layout |
|---|---|---|---|
| `sc-cockpit-7in.yaml` | JC1060P470 | 7", 1024x600 | full, landscape |
| `sc-cockpit-10in.yaml` | JC8012P4A1 | 10.1", 1280x800 (panel turned to landscape) | complete HUD, three pages |
| `sc-cockpit-4in.yaml` | JC4880P443 | 4.3", 480x800 | compact, portrait |

**Complete HUD (10.1"):** nearly every field of the SDK catalog, on three pages chosen
automatically from the telemetry:

- **Flight** (seated in a spaceship): flight instruments, shields and hull, quantum travel and
  fuels, pilot vitals; IFCS, power, systems and weapons tiles; warnings; FLIGHT READY, MODE,
  QUANTUM, ATC and DOCKING buttons.
- **Driving** (seated in a ground vehicle, grav-lev or boat): speed, heading, fuel, boost,
  shields and hull, vitals; power, systems and weapons tiles; warnings.
- **On foot** (walking, EVA, or anything else): large health and oxygen, all vitals, the
  environment (gravity, pressure, temperature, radiation, breathable air), location,
  jurisdiction, CrimeStat and wallet; HELMET, FLASHLIGHT, VISOR WIPE, MOBIGLAS and STARMAP
  buttons.

Every page has a header with the ship, location, jurisdiction, an armistice badge, CrimeStat,
aUEC and the bridge status. Status tiles are blue when on, grey when off, amber while moving
(gear, VTOL), and dark when not installed or without a value. Tiles for toggleable systems are
also buttons that send the toggle action the SDK field catalog gives for that field; PWR ALL
and IFCS CORE need a long press, so a stray touch can't turn the ship off. Vitals and
environment values turn amber or red at the catalog's warning limits.

**Full layout (7"):** vehicle name and bridge status; a shield arc with the four faces; hull, speed,
quantum state and ETA; the ten annunciator tiles (grey off or no value, green nominal, amber
minor, red major); six buttons: GEAR, LIGHTS, DOORS, LOCKS, MODE (shows the master mode), ATC.

**Compact layout:** vehicle name and status, the shield arc, hull, quantum state and ETA, and
two buttons: GEAR and LIGHTS.

A button is highlighted while its state is on in the game (gear deployed, lights on, doors open,
doors locked). "-" means the game has no value (not in a seat, no vehicle).

## Files

- `common/base.yaml`: network, API, OTA and MQTT, plus the colours.
- `boards/`: hardware only (display, touch, backlight, Wi-Fi co-processor).
- `ui/hud.yaml`, `ui/full.yaml`, `ui/compact.yaml`: the screens. Sizes are relative, so a layout fits any
  screen of the same orientation. The device files set the fonts and the arc size.
- `tools/`: the scripts that wrote the screens (`gen_hud.py` for `ui/hud.yaml`, `gen_ui.py` for the other two).

## Setup

1. ESPHome is pinned in `mise.toml` in this folder: `cd esphome && mise install`.
2. `cp secrets.example.yaml secrets.yaml` and fill it in. The displays share one broker user;
   on EMQX, give it these rules: subscribe `sc/#`, publish `sc/cmd/trigger`, publish
   `sc-display/#`.
3. Connect the board over USB-C and run `esphome run sc-cockpit-7in.yaml` (or `-10in`, `-4in`).
   After that, updates go over Wi-Fi.
4. Add the display in Home Assistant (it is discovered over the ESPHome API, with the
   `api_key`). Install the "Wi-Fi co-processor firmware" update if it offers one: the C6's
   firmware must match ESPHome's.
5. For the buttons, set `SCB_ENABLE_COMMANDS=true` on the bridge and enable trigger actions in
   the game's telemetry options.

Each command is sent with `source` set to `<device name>/<button>` (for example
`sc-cockpit-7in/gear`), and the bridge logs it. If the bridge uses another base topic, set
`base` under `substitutions` in the device file.

## Board revisions

- **JC1060P470:** boards with "V2" after the material number (2026 batches) need
  `display_model: JC1060P470-V2` in the device file's substitutions. The wrong model gives a
  white or noisy screen.
- **JC8012P4A1:** batch 2624 or later needs `display_model: JC8012P4A1-V2`. The wrong model shows
  horizontal lines. Set `rotation: "270"` if the image is upside down for how it is mounted.
- **Older ESP32-P4 chips:** if flashing reports `ESP32-P4 (revision v1.x)`, uncomment
  `engineering_sample: true` in `boards/guition-p4-common.yaml`.

Pins come from Guition's demo code and the community configs of
[agillis/esphome-modular-lvgl-buttons](https://github.com/agillis/esphome-modular-lvgl-buttons)
(MIT).

## Changing the screens

`ui/hud.yaml`, `ui/full.yaml` and `ui/compact.yaml` are plain ESPHome YAML: edit them directly. To add a value,
subscribe to its topic (`sc/state/<field_id>`, field ids in `PLAN.md` section 4 and the SDK
catalog) and update a widget from it.

The screens were generated by the scripts in `tools/`, which avoid repeating the same blocks by
hand. For a change that touches many widgets, edit the script and run it
(`python3 esphome/tools/gen_hud.py`); it overwrites the YAML, so carry over any hand edits first.

## The rule

The buttons send a command only when they are tapped. Never make a display (or anything else)
send a command in reaction to telemetry: Star Citizen's Developer Terms forbid automated game
actions. Eject, self-destruct and the other destructive actions are deliberately left off; if
you add one, the bridge requires `"confirmed": true`, which should only be sent after a long
press or a confirmation step.
