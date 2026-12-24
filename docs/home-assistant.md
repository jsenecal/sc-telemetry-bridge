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
| `sensor.sc_contract_title`, `sensor.sc_contract_objective`, `sensor.sc_contract_progress` | the tracked contract: title, current objective, objectives done/total (also `sc_contract_giver`, `sc_contract_id`) |
| `sensor.sc_contract_ends_at` | the tracked contract's deadline (timestamp; unknown without a time limit) |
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

The examples use `light.office` (the room) and `light.desk_strip` (an LED strip, e.g. WLED);
replace them with your own. They only read telemetry: none of them sends anything to the game.

### Quantum jump: the room holds its breath

The lights dim while the drive spools, drop to a faint starlight during the jump and come back
on arrival. One automation follows every state change, so an aborted jump restores the room too.

```yaml
alias: "Star Citizen: quantum jump"
mode: queued
triggers:
  - trigger: state
    entity_id: sensor.sc_qt_state
actions:
  - choose:
      - conditions:
          - condition: template
            value_template: "{{ trigger.to_state.state == 'ALIGNING' and trigger.from_state.state not in ['ALIGNING', 'TRAVELING', 'COOLDOWN'] }}"
        sequence:
          - action: scene.create
            data:
              scene_id: sc_before_jump
              snapshot_entities: [light.office, light.desk_strip]
          - action: light.turn_on
            target:
              entity_id: [light.office, light.desk_strip]
            data:
              brightness_pct: 30
              transition: 5
      - conditions:
          - condition: template
            value_template: "{{ trigger.to_state.state == 'TRAVELING' }}"
        sequence:
          - action: light.turn_off
            target:
              entity_id: light.office
            data:
              transition: 1
          - action: light.turn_on
            target:
              entity_id: light.desk_strip
            data:
              rgb_color: [170, 190, 255]
              brightness_pct: 6
              transition: 1
      - conditions:
          - condition: template
            value_template: "{{ trigger.from_state.state in ['ALIGNING', 'TRAVELING', 'COOLDOWN'] and trigger.to_state.state not in ['ALIGNING', 'TRAVELING', 'COOLDOWN'] }}"
        sequence:
          - action: scene.turn_on
            target:
              entity_id: scene.sc_before_jump
            data:
              transition: 4
```

### Hull damage: the strip bleeds red

The strip follows the hull: warm white when it's whole, a deeper red as it's lost. Leaving the
seat (the hull becomes *unknown*) hands the strip back to the gaming scene.

```yaml
alias: "Star Citizen: hull damage"
mode: restart
triggers:
  - trigger: state
    entity_id: sensor.sc_hull
actions:
  - if:
      - condition: numeric_state
        entity_id: sensor.sc_hull
        below: 95
    then:
      - action: light.turn_on
        target:
          entity_id: light.desk_strip
        data:
          rgb_color: >
            {% set h = states('sensor.sc_hull') | float(100) / 100 %}
            [255, {{ (40 + 140 * h) | int }}, {{ (120 * h) | int }}]
          brightness_pct: 80
          transition: 1
    else:
      - action: scene.turn_on
        target:
          entity_id: scene.gaming
```

### Missile lock: strobe

The strip runs a strobe effect while the missile warning is lit, then goes back to what it was.

```yaml
alias: "Star Citizen: missile warning"
mode: single
triggers:
  - trigger: state
    entity_id: sensor.sc_ann_misl
    to: [MAJOR_FLASHING, MAJOR_ON]
actions:
  - action: scene.create
    data:
      scene_id: sc_before_missile
      snapshot_entities: [light.desk_strip]
  - action: light.turn_on
    target:
      entity_id: light.desk_strip
    data:
      effect: Strobe Mega
      rgb_color: [255, 60, 0]
  - wait_for_trigger:
      - trigger: state
        entity_id: sensor.sc_ann_misl
        not_to: [MAJOR_FLASHING, MAJOR_ON]
    timeout: "00:02:00"
  - action: scene.turn_on
    target:
      entity_id: scene.sc_before_missile
```

### Mining: work lights

Amber light on the desk while the seat is in mining mode.

```yaml
alias: "Star Citizen: mining"
mode: restart
triggers:
  - trigger: state
    entity_id: sensor.sc_operator_mode
    to: MINING
    id: start
  - trigger: state
    entity_id: sensor.sc_operator_mode
    from: MINING
    id: stop
actions:
  - if:
      - condition: trigger
        id: start
    then:
      - action: light.turn_on
        target:
          entity_id: light.desk_strip
        data:
          rgb_color: [255, 140, 20]
          brightness_pct: 100
          transition: 2
    else:
      - action: scene.turn_on
        target:
          entity_id: scene.gaming
        data:
          transition: 2
```

### Dehydrated: a nudge for the pilot too

```yaml
alias: "Star Citizen: thirsty"
mode: single
triggers:
  - trigger: numeric_state
    entity_id: sensor.sc_thirst
    below: 15
actions:
  - action: notify.notify
    data:
      title: Star Citizen
      message: "Your character is dehydrated. Grab a glass of water yourself while you're at it."
```

### In the verse: do not disturb

While the game is in a session: the gaming scene, the robot vacuum goes back to its dock, and a
`input_boolean.do_not_disturb` other automations can check (doorbell chime, notifications).
A minute after the game or the bridge goes away, the evening scene comes back.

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
          - action: vacuum.return_to_base
            target:
              entity_id: vacuum.robot
          - action: input_boolean.turn_on
            target:
              entity_id: input_boolean.do_not_disturb
      - conditions:
          - condition: trigger
            id: stop
        sequence:
          - action: input_boolean.turn_off
            target:
              entity_id: input_boolean.do_not_disturb
          - action: scene.turn_on
            target:
              entity_id: scene.evening
```

### Time in the verse

Not an automation: a `history_stats` sensor in `configuration.yaml` counts the hours played today,
for a dashboard or a weekly graph.

```yaml
sensor:
  - platform: history_stats
    name: Star Citizen today
    entity_id: sensor.sc_game_state
    state: IN_GAME
    type: time
    start: "{{ today_at() }}"
    end: "{{ now() }}"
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
