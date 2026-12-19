"""Writes esphome/ui/full.yaml (7") and esphome/ui/compact.yaml (4.3").

Run from anywhere: python3 esphome/tools/gen_ui.py
"""
import re
from pathlib import Path

UI = Path(__file__).resolve().parent.parent / "ui"
DASH = 'x == "none" ? std::string("-") : '

def sub(id_, topic, actions):
    return f"""  - platform: mqtt_subscribe
    id: {id_}
    topic: ${{base}}/{topic}
    on_value:
{actions}"""

def label(id_, expr):
    return f"""      - lvgl.label.update:
          id: {id_}
          text: !lambda '{expr}'
"""

def checked(id_, cond):
    return f"""      - lvgl.widget.update:
          id: {id_}
          state:
            checked: !lambda 'return {cond};'
"""

def ann_paint(tile):
    return f"""      - lvgl.widget.update:
          id: {tile}
          bg_color: !lambda |-
            if (x == "NOMINAL") return lv_color_hex(${{c_ok}});
            if (x.rfind("MINOR", 0) == 0) return lv_color_hex(${{c_warn}});
            if (x.rfind("MAJOR", 0) == 0) return lv_color_hex(${{c_bad}});
            return lv_color_hex(${{c_dim}});
"""

HEADER = """# {title}
# Needs the substitutions font_small, font_big and arc_size (see the device files).
# Every value comes from the bridge's retained topics; "-" means no value (not in a seat, no
# vehicle). Buttons publish a command only when tapped, never in reaction to telemetry
# (Star Citizen Developer Terms); they need SCB_ENABLE_COMMANDS=true on the bridge.

"""

def common_sensors():
    s = []
    s.append(sub("bridge_status", "bridge/status", label("lbl_status", 'return x == "online" ? std::string("") : x;')))
    s.append(sub("veh_name", "state/veh_name", label("lbl_vehicle", f'return {DASH}x;')))
    s.append(sub("shields", "state/shields",
        """      - lvgl.arc.update:
          id: arc_shields
          value: !lambda 'return parse_number<float>(x).value_or(0);'
""" + label("lbl_shields", f'return {DASH}x + "%";')))
    s.append(sub("hull", "state/hull",
        """      - lvgl.bar.update:
          id: bar_hull
          value: !lambda 'return parse_number<float>(x).value_or(0);'
""" + label("lbl_hull", f'return "HULL " + ({DASH}x + "%");')))
    s.append(sub("qt_state", "state/qt_state", label("lbl_qt", f'return "QT " + ({DASH}x);')))
    s.append(sub("qt_eta", "state/qt_eta", """      - lvgl.label.update:
          id: lbl_eta
          text: !lambda |-
            auto s = parse_number<int>(x);
            if (!s.has_value() || *s <= 0) return std::string("");
            char buf[24];
            snprintf(buf, sizeof(buf), "ETA %d:%02d", *s / 60, *s % 60);
            return std::string(buf);
"""))
    s.append(sub("gear", "state/gear", checked("btn_gear", 'x == "DEPLOYED"')))
    s.append(sub("lights", "state/lights", checked("btn_lights", 'x == "ON"')))
    return s

def button(id_, text, action, extra_label_id=None):
    lbl = f"{{ id: {extra_label_id}, text: {text}, align: CENTER }}" if extra_label_id else f"{{ text: {text}, align: CENTER }}"
    return f"""            - button:
                id: {id_}
                styles: cmd_button
                flex_grow: 1
                height: 100%
                widgets: [label: {lbl}]
                on_click:
                  - mqtt.publish:
                      topic: ${{base}}/cmd/trigger
                      payload: '{{"action":"{action}","source":"${{source}}/{id_[4:]}"}}'
"""

STYLES = """  style_definitions:
    - id: panel
      bg_color: ${c_panel}
      bg_opa: COVER
      border_width: 0
      radius: 8
      pad_all: 8
      pad_row: 6
      pad_column: 8
    - id: bare
      bg_opa: TRANSP
      border_width: 0
      pad_all: 0
      pad_row: 8
      pad_column: 8
    - id: tile
      bg_color: ${c_dim}
      bg_opa: COVER
      border_width: 0
      radius: 6
      pad_all: 0
      text_color: ${c_text}
    - id: cmd_button
      bg_color: 0x1B2430
      radius: 10
      text_color: ${c_text}
  theme:
    button:
      checked:
        bg_color: ${c_accent}
"""

ARC = """                - arc:
                    id: arc_shields
                    align: CENTER
                    width: ${arc_size}
                    height: ${arc_size}
                    min_value: 0
                    max_value: 100
                    value: 0
                    adjustable: false
                    arc_width: 14
                    arc_color: 0x1B2430
                    indicator:
                      arc_width: 14
                      arc_color: ${c_accent}
                    knob:
                      bg_opa: TRANSP
                - label: { id: lbl_shields, align: CENTER, text: "-", text_font: ${font_big}, text_color: ${c_text} }
"""

def full():
    out = [HEADER.format(title="Full cockpit, landscape: 7\" (1024x600) and 10.1\" (1280x800).")]
    s = common_sensors()
    for face, letter in [("front","F"),("back","B"),("left","L"),("right","R")]:
        s.append(sub(f"shield_{face}", f"state/shield_{face}", label(f"lbl_s{letter.lower()}", f'return "{letter} " + ({DASH}x);')))
    s.append(sub("speed", "state/speed", label("lbl_speed", f'return {DASH}x + " km/h";')))
    s.append(sub("master_mode", "state/master_mode", label("lbl_mode", 'if (x == "none") return std::string("MODE"); if (x == "NAVIGATION") return std::string("NAV"); return x;')))
    s.append(sub("doors_open", "state/doors_open", checked("btn_doors", 'x == "OPENED"')))
    s.append(sub("doors_lock", "state/doors_lock", checked("btn_locks", 'x == "LOCKED"')))
    anns = ["pwr","wpn","thr","shld","cool","qdrv","radr","prox","hit","misl"]
    for a in anns:
        s.append(sub(f"ann_{a}", f"state/ann_{a}", ann_paint(f"tile_{a}")))
    out.append("text_sensor:\n" + "\n".join(s))
    tiles = "".join(f"""            - obj: {{ id: tile_{a}, styles: tile, flex_grow: 1, height: 100%, widgets: [label: {{ text: {a.upper()}, align: CENTER, text_font: ${{font_small}} }}] }}
""" for a in anns)
    out.append(f"""
lvgl:
  default_font: ${{font_small}}
{STYLES}  pages:
    - id: cockpit
      bg_color: ${{c_bg}}
      pad_all: 0
      widgets:
        - obj:
            styles: bare
            width: 100%
            height: 100%
            pad_all: 10
            layout: {{ type: flex, flex_flow: COLUMN }}
            widgets:
              # Vehicle and bridge status
              - obj:
                  styles: bare
                  width: 100%
                  height: SIZE_CONTENT
                  layout: {{ type: flex, flex_flow: ROW, flex_align_main: SPACE_BETWEEN }}
                  widgets:
                    - label: {{ id: lbl_vehicle, text: "-", text_color: ${{c_text}} }}
                    - label: {{ id: lbl_status, text: "offline", text_color: ${{c_warn}} }}
              # Shields | faces | flight
              - obj:
                  styles: bare
                  width: 100%
                  flex_grow: 3
                  layout: {{ type: flex, flex_flow: ROW }}
                  widgets:
                    - obj:
                        styles: panel
                        flex_grow: 2
                        height: 100%
                        widgets:
{indent(ARC, 8)}                    - obj:
                        styles: panel
                        flex_grow: 1
                        height: 100%
                        layout: {{ type: flex, flex_flow: COLUMN, flex_align_main: SPACE_EVENLY }}
                        widgets:
                          - label: {{ text: SHIELDS, text_color: ${{c_accent}} }}
                          - label: {{ id: lbl_sf, text: "F -", text_font: ${{font_big}}, text_color: ${{c_text}} }}
                          - label: {{ id: lbl_sb, text: "B -", text_font: ${{font_big}}, text_color: ${{c_text}} }}
                          - label: {{ id: lbl_sl, text: "L -", text_font: ${{font_big}}, text_color: ${{c_text}} }}
                          - label: {{ id: lbl_sr, text: "R -", text_font: ${{font_big}}, text_color: ${{c_text}} }}
                    - obj:
                        styles: panel
                        flex_grow: 2
                        height: 100%
                        layout: {{ type: flex, flex_flow: COLUMN, flex_align_main: SPACE_EVENLY }}
                        widgets:
                          - label: {{ id: lbl_hull, text: "HULL -", text_color: ${{c_text}} }}
                          - bar: {{ id: bar_hull, width: 100%, height: 14, min_value: 0, max_value: 100, value: 0 }}
                          - label: {{ id: lbl_speed, text: "- km/h", text_font: ${{font_big}}, text_color: ${{c_text}} }}
                          - label: {{ id: lbl_qt, text: "QT -", text_color: ${{c_text}} }}
                          - label: {{ id: lbl_eta, text: "", text_font: ${{font_big}}, text_color: ${{c_accent}} }}
              # Annunciators: grey off or no value, green nominal, amber minor, red major
              - obj:
                  styles: bare
                  width: 100%
                  flex_grow: 1
                  layout: {{ type: flex, flex_flow: ROW }}
                  widgets:
{indent(tiles, 6)}              # Commands
              - obj:
                  styles: bare
                  width: 100%
                  flex_grow: 2
                  layout: {{ type: flex, flex_flow: ROW }}
                  widgets:
{indent(button("btn_gear","GEAR","v_toggle_landing_system") + button("btn_lights","LIGHTS","v_lights") + button("btn_doors","DOORS","v_toggle_all_doors") + button("btn_locks","LOCKS","v_toggle_all_doorlocks") + button("btn_mode","MODE","v_master_mode_cycle","lbl_mode") + button("btn_atc","ATC","v_atc_request"), 6)}""")
    return "".join(out)

def compact():
    out = [HEADER.format(title="Compact cockpit, portrait: 4.3\" (480x800). Shields, hull, quantum, gear and lights only.")]
    out.append("text_sensor:\n" + "\n".join(common_sensors()))
    out.append(f"""
lvgl:
  default_font: ${{font_small}}
{STYLES}  pages:
    - id: cockpit
      bg_color: ${{c_bg}}
      pad_all: 0
      widgets:
        - obj:
            styles: bare
            width: 100%
            height: 100%
            pad_all: 12
            layout: {{ type: flex, flex_flow: COLUMN }}
            widgets:
              - label: {{ id: lbl_vehicle, text: "-", text_color: ${{c_text}} }}
              - label: {{ id: lbl_status, text: "offline", text_color: ${{c_warn}} }}
              - obj:
                  styles: panel
                  width: 100%
                  flex_grow: 3
                  widgets:
{indent(ARC, 4)}              - obj:
                  styles: panel
                  width: 100%
                  flex_grow: 2
                  layout: {{ type: flex, flex_flow: COLUMN, flex_align_main: SPACE_EVENLY }}
                  widgets:
                    - label: {{ id: lbl_hull, text: "HULL -", text_color: ${{c_text}} }}
                    - bar: {{ id: bar_hull, width: 100%, height: 14, min_value: 0, max_value: 100, value: 0 }}
                    - label: {{ id: lbl_qt, text: "QT -", text_font: ${{font_big}}, text_color: ${{c_text}} }}
                    - label: {{ id: lbl_eta, text: "", text_font: ${{font_big}}, text_color: ${{c_accent}} }}
              - obj:
                  styles: bare
                  width: 100%
                  flex_grow: 1
                  layout: {{ type: flex, flex_flow: ROW }}
                  widgets:
{indent(button("btn_gear","GEAR","v_toggle_landing_system") + button("btn_lights","LIGHTS","v_lights"), 8)}""")
    return "".join(out)

def indent(text, n):
    pad = " " * n
    return "".join(pad + l if l.strip() else l for l in text.splitlines(True))


(UI / "full.yaml").write_text(full())
(UI / "compact.yaml").write_text(compact())

for p in (UI / "full.yaml", UI / "compact.yaml"):
    out = []
    for line in open(p):
        if re.search(r':\s*\{', line) and '${' in line:
            line = re.sub(r'(?<!["\w/])(\$\{\w+\})', r'"\1"', line)
        out.append(line)
    open(p, "w").write("".join(out))
