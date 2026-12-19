# Home Assistant

With `SCB_HA_DISCOVERY=true` (the default), the bridge announces every field through MQTT
discovery. Home Assistant shows them as one device, **Star Citizen**, with no YAML needed.

## Broker permissions

Home Assistant's own MQTT user needs to read more than the discovery topics:

- subscribe `homeassistant/#`: the discovery configs;
- subscribe `sc/#`: the states and `sc/bridge/status`;
- publish `sc/cmd/#`: the action buttons (only with `SCB_ENABLE_COMMANDS=true` on the bridge).

If HA can read discovery but not `sc/#`, every entity appears but stays *unavailable*: the
entities wait for `sc/bridge/status` to read `online`. Brokers such as EMQX drop a denied
subscription silently, so HA logs nothing. After fixing the rules, reload the MQTT
integration so HA subscribes again.

## Entities

Entity ids are `sc_<field_id>`, using the field ids of the SDK's field catalog (the same ones
as the MQTT topics):

| Entity | What it is |
|---|---|
| `sensor.sc_bridge_status` | `online`, `game_offline`, `auth_failed`, `offline` (always available) |
| `sensor.sc_game_state` | `FRONT_END`, `LOADING`, `IN_GAME` |
| `sensor.sc_shields`, `sensor.sc_shield_front` ... | shield level, % |
| `sensor.sc_hull` | hull health |
| `sensor.sc_qt_state` | `OFF`, `IDLE`, `ALIGNING`, `TRAVELING`, `COOLDOWN` |
| `sensor.sc_qt_eta` | quantum travel time left, s |
| `sensor.sc_ann_shld`, `sensor.sc_ann_misl`, `sensor.sc_ann_hit` ... | annunciators: `NOMINAL`, `OFF`, `MINOR_FLASHING`, `MINOR_ON`, `MAJOR_FLASHING`, `MAJOR_ON` |
| `binary_sensor.sc_lights`, `binary_sensor.sc_armistice_zone` ... | on/off values |
| `sensor.sc_oxygen_alert`, `sensor.sc_health_alert` ... | `normal`, `warning`, `danger`, `critical` from the catalog's limits |

All of them except the bridge status are *unavailable* while the bridge or the game is down,
and *unknown* when the game has no value (not in a seat, no vehicle). Automations therefore
don't fire on stale values. A Home Assistant install that already knew these entities under
other ids keeps those ids; rename them in the entity settings if needed.

## The rule

Star Citizen's Developer Terms allow a display or a lamp to react to telemetry, but **no
automation may trigger a game action in response to telemetry**. The bridge gives Home
Assistant sensors only, no buttons or switches, so automations have nothing to press. Do not add
an automation, script or MQTT publish to `sc/cmd/trigger`: game actions must come from a
deliberate player input (a physical or touch button).

## Example automations

The examples use `light.desk_lamp`; replace it with your own light. Each one saves the lamp's
state in a scene first and restores it afterwards, so the lamp returns to what it was.

### Shields failing: red

```yaml
alias: "Star Citizen: shields failing"
mode: single
triggers:
  - trigger: state
    entity_id: sensor.sc_ann_shld
    to: [MAJOR_FLASHING, MAJOR_ON]
actions:
  - action: scene.create
    data:
      scene_id: sc_before_shields
      snapshot_entities: [light.desk_lamp]
  - action: light.turn_on
    target:
      entity_id: light.desk_lamp
    data:
      color_name: red
      brightness_pct: 100
  - wait_for_trigger:
      - trigger: state
        entity_id: sensor.sc_ann_shld
        not_to: [MAJOR_FLASHING, MAJOR_ON]
    timeout: "00:10:00"
  - action: scene.turn_on
    target:
      entity_id: scene.sc_before_shields
```

### Quantum travel: blue while traveling

```yaml
alias: "Star Citizen: quantum travel"
mode: single
triggers:
  - trigger: state
    entity_id: sensor.sc_qt_state
    to: TRAVELING
actions:
  - action: scene.create
    data:
      scene_id: sc_before_quantum
      snapshot_entities: [light.desk_lamp]
  - action: light.turn_on
    target:
      entity_id: light.desk_lamp
    data:
      rgb_color: [40, 90, 255]
      brightness_pct: 60
      transition: 2
  - wait_for_trigger:
      - trigger: state
        entity_id: sensor.sc_qt_state
        not_to: TRAVELING
    timeout: "01:00:00"
  - action: scene.turn_on
    target:
      entity_id: scene.sc_before_quantum
    data:
      transition: 2
```

### Incoming missile: flash

```yaml
alias: "Star Citizen: missile warning"
mode: single
triggers:
  - trigger: state
    entity_id: sensor.sc_ann_misl
    to: [MAJOR_FLASHING, MAJOR_ON, MINOR_FLASHING, MINOR_ON]
actions:
  - action: light.turn_on
    target:
      entity_id: light.desk_lamp
    data:
      color_name: orange
      flash: short
```

### Oxygen or health critical: phone notification

```yaml
alias: "Star Citizen: vitals critical"
mode: single
triggers:
  - trigger: state
    entity_id: [sensor.sc_oxygen_alert, sensor.sc_health_alert]
    to: critical
actions:
  - action: notify.notify
    data:
      title: Star Citizen
      message: "{{ trigger.to_state.name }} is critical"
```

### Game session: a gaming scene

```yaml
alias: "Star Citizen: in the verse"
mode: restart
triggers:
  - trigger: state
    entity_id: sensor.sc_game_state
    to: IN_GAME
    id: start
  - trigger: state
    entity_id: sensor.sc_bridge_status
    from: online
    for: "00:01:00"
    id: stop
actions:
  - choose:
      - conditions:
          - condition: trigger
            id: start
        sequence:
          - action: scene.turn_on
            target:
              entity_id: scene.gaming
      - conditions:
          - condition: trigger
            id: stop
        sequence:
          - action: scene.turn_on
            target:
              entity_id: scene.evening
```

## Dashboard

A small card for a wall tablet:

```yaml
type: entities
title: Star Citizen
entities:
  - sensor.sc_bridge_status
  - sensor.sc_veh_name
  - sensor.sc_shields
  - sensor.sc_hull
  - sensor.sc_qt_state
  - sensor.sc_qt_eta
  - sensor.sc_oxygen_alert
  - sensor.sc_location
```
