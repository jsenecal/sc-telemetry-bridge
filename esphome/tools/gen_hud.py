"""Writes esphome/ui/hud.yaml: the 10.1" HUD with flight, driving and on-foot pages.

Run from anywhere: python3 esphome/tools/gen_hud.py
"""
import re
from pathlib import Path
from collections import defaultdict

ACTIONS = defaultdict(list)   # topic -> list of YAML action blocks (6-space indented)
ORDER = []

def on(topic, block):
    if topic not in ACTIONS:
        ORDER.append(topic)
    if block not in ACTIONS[topic]:
        ACTIONS[topic].append(block)

def indent(text, n):
    pad = " " * n
    return "".join(pad + l if l.strip() else l for l in text.splitlines(True))

def set_text(label_id, expr):
    return f"""      - lvgl.label.update:
          id: {label_id}
          text: !lambda '{expr}'
"""

def text_value(field, label_id, unit=""):
    u = f' + " {unit}"' if unit else ""
    on(f"state/{field}", set_text(label_id, f'return x == "none" ? std::string("-") : x{u};'))

def bar_value(field, bar_id):
    on(f"state/{field}", f"""      - lvgl.bar.update:
          id: {bar_id}
          value: !lambda 'return parse_number<float>(x).value_or(0);'
""")

def arc_value(field, arc_id):
    on(f"state/{field}", f"""      - lvgl.arc.update:
          id: {arc_id}
          value: !lambda 'return parse_number<float>(x).value_or(0);'
""")

def alert_colour(field, label_id):
    on(f"alert/{field}", f"""      - lvgl.label.update:
          id: {label_id}
          text_color: !lambda |-
            if (x == "warning") return lv_color_hex(${{c_warn}});
            if (x == "danger" || x == "critical") return lv_color_hex(${{c_bad}});
            return lv_color_hex(${{c_text}});
""")

def flag_colour(field, tile_id, on_values=("ON",), amber=()):
    cond = " || ".join(f'x == "{v}"' for v in on_values)
    am = "".join(f'\n            if (x == "{v}") return lv_color_hex(${{c_warn}});' for v in amber)
    on(f"state/{field}", f"""      - lvgl.widget.update:
          id: {tile_id}
          bg_color: !lambda |-
            if ({cond}) return lv_color_hex(${{c_accent}});{am}
            if (x == "NOT_INSTALLED" || x == "none") return lv_color_hex(${{c_panel}});
            return lv_color_hex(${{c_dim}});
""")

def ann_colour(field, tile_id):
    on(f"state/{field}", f"""      - lvgl.widget.update:
          id: {tile_id}
          bg_color: !lambda |-
            if (x == "NOMINAL") return lv_color_hex(${{c_ok}});
            if (x.rfind("MINOR", 0) == 0) return lv_color_hex(${{c_warn}});
            if (x.rfind("MAJOR", 0) == 0) return lv_color_hex(${{c_bad}});
            return lv_color_hex(${{c_dim}});
""")

def publish(action, source):
    return f"""- mqtt.publish:
    topic: ${{base}}/cmd/trigger
    payload: '{{"action":"{action}","source":"${{source}}/{source}"}}'
"""

# ---- widgets ---------------------------------------------------------------------------------

def lbl(id_=None, text="-", font=None, color="c_text", extra=""):
    parts = []
    if id_: parts.append(f"id: {id_}")
    parts.append(f'text: "{text}"')
    if font: parts.append(f"text_font: ${{{font}}}")
    parts.append(f"text_color: ${{{color}}}")
    if extra: parts.append(extra)
    return "- label: { " + ", ".join(parts) + " }\n"

def row(caption, value_id):
    return f"""- obj:
    styles: row
    widgets:
{indent(lbl(text=caption, color="c_muted") + lbl(value_id), 6)}"""

def bar_row(caption, bar_id):
    return lbl(text=caption, color="c_muted") + f"- bar: {{ id: {bar_id}, width: 100%, height: 10, min_value: 0, max_value: 100, value: 0 }}\n"

def panel(title, body, grow=1):
    return f"""- obj:
    styles: panel
    flex_grow: {grow}
    height: 100%
    layout: {{ type: flex, flex_flow: COLUMN, flex_align_main: SPACE_EVENLY }}
    widgets:
{indent(lbl(text=title, color="c_accent") + body, 6)}"""

def hbox(body, grow=None, height=None, align_main=None):
    size = f"flex_grow: {grow}" if grow else f"height: {height or 'SIZE_CONTENT'}"
    am = f", flex_align_main: {align_main}" if align_main else ""
    return f"""- obj:
    styles: bare
    width: 100%
    {size}
    layout: {{ type: flex, flex_flow: ROW, flex_align_cross: CENTER{am} }}
    widgets:
{indent(body, 6)}"""

def tile(page, field, text, action=None, long_press=False, on_values=("ON",), amber=()):
    tid = f"{page}_tile_{field}"
    flag_colour(field, tid, on_values, amber)
    if action is None:
        return f"""- obj: {{ id: {tid}, styles: tile, flex_grow: 1, height: 100%, widgets: [label: {{ text: "{text}", align: CENTER }}] }}
"""
    ev = "on_long_press" if long_press else "on_click"
    return f"""- button:
    id: {tid}
    styles: tile
    flex_grow: 1
    height: 100%
    widgets: [label: {{ text: "{text}", align: CENTER }}]
    {ev}:
{indent(publish(action, field), 6)}"""

def tile_row(caption, tiles, extra=""):
    return hbox(lbl(text=caption, color="c_muted", extra="width: 96") + "".join(tiles) + extra, grow=1)

def action_row(page, actions, grow=2):
    body = "".join(f"""- button:
    styles: cmd_button
    flex_grow: 1
    height: 100%
    widgets: [label: {{ text: "{t}", align: CENTER }}]
    on_click:
{indent(publish(a, s), 6)}""" for t, a, s in actions)
    return hbox(body, grow=grow)

# ---- shared blocks (one copy per page, ids prefixed) -----------------------------------------

def header(p):
    text_value("veh_manufacturer", f"{p}_mfr"); text_value("veh_name", f"{p}_vehicle")
    text_value("location", f"{p}_location"); text_value("location_system", f"{p}_system")
    text_value("jurisdiction", f"{p}_law"); text_value("crime_stat", f"{p}_cs"); text_value("uec", f"{p}_uec", "aUEC")
    on("bridge/status", set_text(f"{p}_status", 'return x == "online" ? std::string("") : x;'))
    flag_colour("armistice_zone", f"{p}_tile_armistice")
    return hbox(
        lbl(f"{p}_mfr", color="c_muted") + lbl(f"{p}_vehicle", font="font_mid")
        + "- obj: { styles: bare, flex_grow: 1, height: 1 }\n"
        + lbl(f"{p}_location") + lbl(f"{p}_system", color="c_muted") + lbl(f"{p}_law", color="c_muted")
        + f"""- obj: {{ id: {p}_tile_armistice, styles: tile, width: 110, height: 28, widgets: [label: {{ text: ARMISTICE, align: CENTER }}] }}
"""
        + lbl(text="CS", color="c_muted") + lbl(f"{p}_cs") + lbl(f"{p}_uec")
        + lbl(f"{p}_status", text="offline", color="c_warn"))

ANNS = ["pwr", "wpn", "thr", "shld", "cool", "qdrv", "radr", "prox", "hit", "misl"]

def warnings(p):
    tiles = ""
    for a in ANNS:
        ann_colour(f"ann_{a}", f"{p}_ann_{a}")
        tiles += f"""- obj: {{ id: {p}_ann_{a}, styles: tile, flex_grow: 1, height: 100%, widgets: [label: {{ text: {a.upper()}, align: CENTER }}] }}
"""
    return tile_row("WARNINGS", [tiles])

def shields_block(p, arc_size="arc_size"):
    arc_value("shields", f"{p}_arc_shields")
    on("state/shields", set_text(f"{p}_shields", 'return x == "none" ? std::string("-") : x + "%";'))
    faces = ""
    for face, letter in [("front", "F"), ("back", "B"), ("left", "L"), ("right", "R")]:
        text_value(f"shield_{face}", f"{p}_s{letter.lower()}", "%")
        faces += lbl(text=letter, color="c_muted") + lbl(f"{p}_s{letter.lower()}")
    text_value("hull", f"{p}_hull", "%"); bar_value("hull", f"{p}_bar_hull")
    return f"""- obj:
    styles: bare
    width: 100%
    flex_grow: 1
    widgets:
      - arc:
          id: {p}_arc_shields
          align: CENTER
          width: ${{{arc_size}}}
          height: ${{{arc_size}}}
          min_value: 0
          max_value: 100
          value: 0
          adjustable: false
          arc_width: 14
          arc_color: 0x1B2430
          indicator:
            arc_width: 14
            arc_color: ${{c_accent}}
          knob:
            bg_opa: TRANSP
{indent(lbl(f"{p}_shields", font="font_big", extra="align: CENTER"), 6)}""" + hbox(faces, align_main="SPACE_AROUND") + row("HULL", f"{p}_hull") + \
        f"- bar: {{ id: {p}_bar_hull, width: 100%, height: 10, min_value: 0, max_value: 100, value: 0 }}\n"

VITALS = [("health", "HEALTH", ""), ("oxygen", "OXYGEN", "%"), ("body_temp", "BODY TEMP", "C"),
          ("heart_rate", "HEART", "BPM"), ("hunger", "HUNGER", ""), ("thirst", "THIRST", ""),
          ("intoxication", "DRUGS", "")]
ENV = [("gravity", "GRAVITY", "G"), ("pressure", "PRESSURE", "hPa"), ("ext_temp", "EXT TEMP", "C"),
       ("ambient_radiation", "RADIATION", ""), ("breathable", "BREATHABLE", "")]
ALERTS = {"health", "oxygen", "body_temp", "ext_temp", "ambient_radiation"}

def rows(p, fields):
    out = ""
    for f, cap, unit in fields:
        text_value(f, f"{p}_{f}", unit)
        if f in ALERTS:
            alert_colour(f, f"{p}_{f}")
        out += row(cap, f"{p}_{f}")
    return out

def pilot_block(p, env=True):
    text_value("player_name", f"{p}_pilot"); text_value("crew_role", f"{p}_role"); text_value("seat_name", f"{p}_seat")
    return (lbl(f"{p}_pilot", font="font_mid") + row("ROLE", f"{p}_role") + row("SEAT", f"{p}_seat")
            + rows(p, VITALS + (ENV if env else [])))

def weapons_row(p):
    w = [tile(p, "wpn_gimbal", "GIMBAL", "v_weapon_gimbals_state_toggle", on_values=("OFF",)),
         tile(p, "wpn_stagger", "STAGGER", "v_weapon_staggered_fire_toggle"),
         tile(p, "wpn_prec_lines", "PREC LN", "v_weapon_pip_prec_line_toggle"),
         tile(p, "wpn_single_pip", "PIP MODE", "v_weapon_pip_combination_type_toggle"),
         tile(p, "wpn_lag_pip", "LEAD/LAG", "v_weapon_pip_toggle_lead_lag"),
         tile(p, "wpn_pip_fade", "PIP FADE", "v_weapon_pip_fade_toggle"),
         tile(p, "wpn_magnified", "MAGNIFY", "v_weapon_ui_scale_toggle")]
    for f in ["wpn_ready_count", "wpn_total_count", "wpn_decoys", "wpn_noise", "wpn_preset_name"]:
        text_value(f, f"{p}_{f}")
    extra = (lbl(text="RDY", color="c_muted") + lbl(f"{p}_wpn_ready_count") + lbl(text="/", color="c_muted")
             + lbl(f"{p}_wpn_total_count") + lbl(text="DECOY", color="c_muted") + lbl(f"{p}_wpn_decoys")
             + lbl(text="NOISE", color="c_muted") + lbl(f"{p}_wpn_noise") + lbl(f"{p}_wpn_preset_name", color="c_accent"))
    return tile_row("WEAPONS", w, extra)

def power_tiles(p, full=True):
    t = [tile(p, "pwr_all", "PWR ALL", "v_power_toggle", long_press=True),
         tile(p, "pwr_engines", "ENG", "v_power_toggle_thrusters"),
         tile(p, "pwr_weapons", "WPN", "v_power_toggle_weapons"),
         tile(p, "pwr_shields", "SHLD", "v_power_toggle_shields")]
    if full:
        t += [tile(p, "pwr_plants", "PWRPLNT"), tile(p, "pwr_coolers", "COOLERS"), tile(p, "pwr_life_support", "LIFE SUP"),
              tile(p, "pwr_gravity_gen", "GRAVGEN"), tile(p, "pwr_sensors", "SENSORS"), tile(p, "pwr_shield_emitters", "SHLD EMT")]
    return t

DEP = dict(on_values=("DEPLOYED",), amber=("DEPLOYING", "RETRACTING"))

def page(pid, body):
    return f"""    - id: page_{pid}
      bg_color: ${{c_bg}}
      pad_all: 0
      widgets:
        - obj:
            styles: page_box
            layout: {{ type: flex, flex_flow: COLUMN }}
            widgets:
{indent(body, 14)}"""

# ---- pages -----------------------------------------------------------------------------------

def flight_page():
    p = "fl"
    text_value("speed", f"{p}_speed", "km/h")
    flight = lbl(f"{p}_speed", text="- km/h", font="font_big")
    for f, cap, unit in [("alt", "ALT", "m"), ("radar_alt", "R-ALT", "m"), ("vsi", "VSI", "m/s"), ("heading", "HDG", "deg"),
                         ("g_current", "G", "G"), ("g_max", "G MAX", "G"), ("atmo_density", "ATMO", "kg/m3"), ("master_mode", "MODE", "")]:
        text_value(f, f"{p}_{f}", unit); flight += row(cap, f"{p}_{f}")
    bar_value("boost_reserves", f"{p}_bar_boost"); flight += bar_row("BOOST", f"{p}_bar_boost")

    on("state/qt_state", set_text(f"{p}_qt", 'return x == "none" ? std::string("-") : x;'))
    text_value("qt_dest", f"{p}_qt_dest"); text_value("qt_dist", f"{p}_qt_dist", "m")
    on("state/qt_eta", f"""      - lvgl.label.update:
          id: {p}_qt_eta
          text: !lambda |-
            auto s = parse_number<int>(x);
            if (!s.has_value()) return std::string("-");
            char buf[24];
            snprintf(buf, sizeof(buf), "%d:%02d", *s / 60, *s % 60);
            return std::string(buf);
""")
    quantum = lbl(f"{p}_qt", font="font_big") + row("DEST", f"{p}_qt_dest") + row("DIST", f"{p}_qt_dist") + row("ETA", f"{p}_qt_eta")
    for f, cap in [("qt_spool", "SPOOL"), ("qt_calib", "CALIBRATION"), ("qt_fuel", "Q FUEL"), ("h2_fuel", "H2 FUEL")]:
        bar_value(f, f"{p}_bar_{f}"); quantum += bar_row(cap, f"{p}_bar_{f}")

    main = hbox(panel("FLIGHT", flight) + panel("SHIELDS", shields_block(p)) + panel("QUANTUM", quantum)
                + panel("PILOT", pilot_block(p)), grow=9)
    ifcs = [tile(p, "ifcs_core", "CORE", "v_ifcs_core_toggle", long_press=True),
            tile(p, "ifcs_stability", "STAB", "v_ifcs_stability_toggle"),
            tile(p, "ifcs_coupled", "DECOUPLE", "v_ifcs_vector_decoupling_toggle", on_values=("OFF",)),
            tile(p, "ifcs_esp", "ESP", "v_ifcs_toggle_esp"),
            tile(p, "ifcs_gravity_comp", "GRAVCOMP", "v_ifcs_gravity_compensation_toggle"),
            tile(p, "ifcs_g_safe", "G-SAFE", "v_ifcs_toggle_gforce_safety"),
            tile(p, "ifcs_cruise", "CRUISE", "v_ifcs_throttle_swap_mode"),
            tile(p, "ifcs_speed_limiter", "SPD LIM", "v_ifcs_speed_limiter_toggle"),
            tile(p, "ifcs_prox_assist", "PROX", "v_ifcs_proximity_assist_toggle"),
            tile(p, "ifcs_prox_assist_landing", "PROX LND"),
            tile(p, "ifcs_wind_comp", "WINDCOMP", "v_ifcs_wind_compensation_toggle"),
            tile(p, "ifcs_command_behaviour", "SURFACES", "v_ifcs_command_toggle")]
    systems = [tile(p, "gear", "GEAR", "v_toggle_landing_system", **DEP), tile(p, "vtol", "VTOL", "v_vtol_toggle", **DEP),
               tile(p, "transformation", "XFORM", **DEP), tile(p, "lights", "LIGHTS", "v_lights"),
               tile(p, "doors_open", "DOORS", "v_toggle_all_doors", on_values=("OPENED",)),
               tile(p, "doors_lock", "LOCKS", "v_toggle_all_doorlocks", on_values=("LOCKED",)),
               tile(p, "light_amp", "LAMP", "v_light_amplification_toggle"), tile(p, "is_landed", "LANDED"),
               tile(p, "master_spooled", "SPOOLED"), tile(p, "boost_engaged", "BOOST")]
    actions = [("FLIGHT READY", "v_flightready", "flight_ready"), ("MODE", "v_master_mode_cycle", "mode"),
               ("QUANTUM", "v_toggle_qdrive_engagement", "quantum"), ("ATC", "v_atc_request", "atc"),
               ("DOCKING", "v_toggle_docking_request", "docking")]
    return page("flight", header(p) + main + tile_row("IFCS", ifcs) + tile_row("POWER", power_tiles(p))
                + tile_row("SYSTEMS", systems) + weapons_row(p) + warnings(p) + action_row(p, actions))

def drive_page():
    p = "dr"
    text_value("speed", f"{p}_speed", "km/h"); text_value("heading", f"{p}_heading", "deg")
    vehicle = lbl(f"{p}_speed", text="- km/h", font="font_big") + row("HDG", f"{p}_heading")
    for f, cap in [("h2_fuel", "FUEL"), ("boost_reserves", "BOOST")]:
        bar_value(f, f"{p}_bar_{f}"); vehicle += bar_row(cap, f"{p}_bar_{f}")
    main = hbox(panel("VEHICLE", vehicle, grow=2) + panel("SHIELDS", shields_block(p), grow=2)
                + panel("PILOT", pilot_block(p, env=False), grow=2), grow=9)
    systems = [tile(p, "lights", "LIGHTS", "v_lights"),
               tile(p, "doors_open", "DOORS", "v_toggle_all_doors", on_values=("OPENED",)),
               tile(p, "doors_lock", "LOCKS", "v_toggle_all_doorlocks", on_values=("LOCKED",)),
               tile(p, "light_amp", "LAMP", "v_light_amplification_toggle"), tile(p, "boost_engaged", "BOOST")]
    return page("drive", header(p) + main + tile_row("POWER", power_tiles(p, full=False))
                + tile_row("SYSTEMS", systems) + weapons_row(p) + warnings(p))

def foot_page():
    p = "ft"
    text_value("health", f"{p}_health_big"); alert_colour("health", f"{p}_health_big")
    on("state/oxygen", set_text(f"{p}_oxygen_big", 'return x == "none" ? std::string("-") : x + "%";')); alert_colour("oxygen", f"{p}_oxygen_big")
    big = hbox(lbl(text="HEALTH", color="c_muted") + lbl(f"{p}_health_big", font="font_big")
               + lbl(text="OXYGEN", color="c_muted") + lbl(f"{p}_oxygen_big", font="font_big"), align_main="SPACE_AROUND")
    text_value("player_name", f"{p}_pilot")
    vitals = lbl(f"{p}_pilot", font="font_mid") + big + rows(p, VITALS)
    env = rows(p, ENV)
    text_value("locomotion", f"{p}_locomotion"); text_value("location", f"{p}_where"); text_value("location_system", f"{p}_where_system")
    text_value("jurisdiction", f"{p}_where_law"); text_value("crime_stat", f"{p}_where_cs"); text_value("uec", f"{p}_where_uec", "aUEC")
    place = (lbl(f"{p}_where", font="font_mid") + row("SYSTEM", f"{p}_where_system") + row("JURISDICTION", f"{p}_where_law")
             + row("CRIMESTAT", f"{p}_where_cs") + row("WALLET", f"{p}_where_uec") + row("MOVING", f"{p}_locomotion"))
    main = hbox(panel("VITALS", vitals, grow=3) + panel("ENVIRONMENT", env, grow=2) + panel("LOCATION", place, grow=2), grow=9)
    actions = [("HELMET", "toggleEquipHelmet", "helmet"), ("FLASHLIGHT", "toggle_flashlight", "flashlight"),
               ("VISOR WIPE", "visor_wipe", "visor_wipe"), ("MOBIGLAS", "mobiglas", "mobiglas"), ("STARMAP", "v_starmap", "starmap")]
    return page("foot", header(p) + main + action_row(p, actions))

# ---- assemble --------------------------------------------------------------------------------

pages = foot_page() + flight_page() + drive_page()

# Page choice: seated in a spaceship -> flight, seated in a ground vehicle, grav-lev or boat ->
# driving, anything else (on foot, EVA, a seat outside a vehicle, no data) -> on foot.
for t in ("state/locomotion", "state/veh_type"):
    on(t, "      - script.execute: choose_page\n")

sensors = []
for t in ORDER:
    sid = "t_" + re.sub(r"\W", "_", t)
    sensors.append(f"""  - platform: mqtt_subscribe
    id: {sid}
    topic: ${{base}}/{t}
    on_value:
{"".join(ACTIONS[t])}""")

doc = f"""# Complete HUD for the 10.1" (1280x800, landscape), with one page per situation, chosen
# automatically: FLIGHT (seated in a spaceship), DRIVING (seated in a ground vehicle, grav-lev
# or boat) and ON FOOT (walking, EVA, or anything else). Changing page is a display update
# only; nothing is sent to the game.
#
# Status tiles: blue on, grey off, amber moving, dark not installed or no value. A tile with an
# action toggles its system when tapped (the action is the one the SDK field catalog gives for
# that field); PWR ALL and CORE need a long press. Buttons publish a command only when touched,
# never in reaction to telemetry (Star Citizen Developer Terms); they need
# SCB_ENABLE_COMMANDS=true on the bridge.
#
# Needs the substitutions font_tile, font_small, font_mid, font_big and arc_size.
# Generated from the field catalog; edit freely.

substitutions:
  c_muted: "0x7A8694"

text_sensor:
{chr(10).join(sensors)}
script:
  - id: choose_page
    then:
      - if:
          condition:
            lambda: 'return id(t_state_locomotion).state == "SEATED" && id(t_state_veh_type).state == "SPACESHIP";'
          then:
            - lvgl.page.show: page_flight
          else:
            - if:
                condition:
                  lambda: |-
                    const auto &t = id(t_state_veh_type).state;
                    return id(t_state_locomotion).state == "SEATED" &&
                           (t == "GROUND" || t == "GRAVLEV" || t == "BOAT");
                then:
                  - lvgl.page.show: page_drive
                else:
                  - lvgl.page.show: page_foot

lvgl:
  default_font: ${{font_small}}
  style_definitions:
    - id: page_box
      width: 100%
      height: 100%
      bg_opa: TRANSP
      border_width: 0
      pad_all: 8
      pad_row: 6
      pad_column: 6
    - id: panel
      bg_color: ${{c_panel}}
      bg_opa: COVER
      border_width: 0
      radius: 8
      pad_all: 10
      pad_row: 4
      pad_column: 8
    - id: bare
      bg_opa: TRANSP
      border_width: 0
      pad_all: 0
      pad_row: 6
      pad_column: 6
    - id: row
      width: 100%
      height: SIZE_CONTENT
      bg_opa: TRANSP
      border_width: 0
      pad_all: 0
    - id: tile
      text_font: ${{font_tile}}
      bg_color: ${{c_dim}}
      bg_opa: COVER
      border_width: 0
      radius: 6
      pad_all: 0
      text_color: ${{c_text}}
    - id: cmd_button
      bg_color: 0x1B2430
      radius: 10
      text_color: ${{c_text}}
  pages:
{pages}"""

# Rows: caption left, value right.
doc = doc.replace("    styles: row\n    widgets:", "    styles: row\n    layout: { type: flex, flex_flow: ROW, flex_align_main: SPACE_BETWEEN }\n    widgets:")

out = []
for line in doc.splitlines(True):
    if re.search(r':\s*\{', line) and '${' in line:
        line = re.sub(r'(?<!["\w/])(\$\{\w+\})', r'"\1"', line)
    out.append(line)
(Path(__file__).resolve().parent.parent / "ui" / "hud.yaml").write_text("".join(out))
