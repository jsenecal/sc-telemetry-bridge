# Cockpit display (ESP32 CYD)

`sc-cyd.yaml` is an ESPHome config for the ESP32 "Cheap Yellow Display" (ESP32-2432S028R: 2.8"
ILI9341 320x240 screen, XPT2046 resistive touch). It reads the bridge's retained MQTT topics
directly, so it doesn't depend on Home Assistant.

```
 ┌───────────────────────────────────────────┐
 │ Cutlass Black                game_offline │
 │  ╭─────╮   F 88   HULL 100%               │
 │ │  88%  │  B 92   ▓▓▓▓▓▓▓▓▓▓▓             │
 │  ╰─────╯   L 75   QT TRAVELING            │
 │            R 80   ETA 1:12                │
 │ [SHLD][PWR][THR][QDRV][MISL][HIT]         │
 │ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐       │
 │ │ GEAR │ │LIGHTS│ │DOORS │ │ NAV  │       │
 │ └──────┘ └──────┘ └──────┘ └──────┘       │
 └───────────────────────────────────────────┘
```

- Top bar: the vehicle name, and the bridge status whenever it isn't `online`.
- Shields: an arc for the overall level, plus the four faces. Hull: a bar. Quantum: state and ETA.
- Annunciator tiles: grey for off or no value, green for nominal, amber for minor, red for major.
- Buttons: landing gear, lights, all doors, master mode cycle. A button is highlighted while
  its state is on in the game (gear deployed, lights on, doors open). The mode button shows the
  current master mode.

## Setup

1. ESPHome is pinned in `mise.toml` in this folder: `cd esphome && mise install`.
2. `cp secrets.example.yaml secrets.yaml` and fill it in. The display needs its own broker
   user. On EMQX, give it these rules: subscribe `sc/#`, publish `sc/cmd/trigger`, publish
   `sc-cyd/#` (its own status).
3. Connect the board over USB and run `esphome run sc-cyd.yaml`. After that, updates go over
   Wi-Fi.
4. For the buttons, set `SCB_ENABLE_COMMANDS=true` on the bridge and enable trigger actions in
   the game's telemetry options.

If the bridge uses another base topic, change `base` under `substitutions`. Each command is
sent with `source` set to `cyd/<button>` (change the `source` substitution to name the display),
and the bridge logs it.

## Other boards

Only the `display`, `touchscreen` and `spi` blocks are board-specific:
- **Colours wrong** (blue for red, or inverted): change `color_order` or `invert_colors`. The
  two-USB 2.8" variant often needs `invert_colors: true`.
- **Image mirrored or rotated:** change the display `transform`.
- **Touch off target:** adjust the touchscreen `calibration`. ESPHome logs raw touch values at
  `DEBUG` level.
- **3.5" ESP32-3248S035:** use `model: ST7796`, 480x320, and on the capacitive version the
  `gt911` touchscreen over I²C. The layout is written for 320x240; scale the coordinates.

## The rule

The buttons send a command only when they are tapped. Never make the display (or anything
else) send a command in reaction to telemetry: Star Citizen's Developer Terms forbid automated
game actions. Eject, self-destruct and the other destructive actions are deliberately not on
the screen; if you add one, the bridge requires `"confirmed": true`, which should only be sent
after a long press or a confirmation step.
