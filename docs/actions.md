# Triggerable actions

The game actions a telemetry client may send with `TriggerGameAction`: 193 actions in
17 categories, 7 of them holdable.

Source: the snapshot of `ListTriggerableActions` in CIG's StarDeck plugin
([cig-oss/sc-stardeck-plugin](https://github.com/cig-oss/sc-stardeck-plugin) `actions.toml`, StarDeck
v1.0.1, commit `8e7c47f`). Its field catalog is identical to the one in our SDK pin (`sc-5.0.4`), so
the snapshot matches this game version. Labels and the confirm flag come from the plugin's
`assets.toml`; "Mirrors field" is the `sc-field-catalog` field whose state the action toggles.

The game is the authority: at run time the bridge only sends actions that the game's own
`ListTriggerableActions` returns. Check this list against the game with
`sc-bridge actions --format markdown -o actions.md` after each game update.

**Live check (2026-12-19, game `sc-5.0.4`):** the game listed the same 191 actions at the main
menu and in the universe, matching this snapshot exactly (name, category, holdable). The two
push-to-talk actions, `foip_pushtotalk` and `foip_pushtotalk_proximity`, were in neither list:
the game does not offer them through the API, so the bridge cannot send them. They are kept
below, marked *not offered*, in case a later game version adds them.

**Live check (2026-12-24, after a game patch, SDK still `sc-5.0.4`):** in the universe the game
listed the same 191 actions, with the same 5 holdable ones (the 7 above minus the two
push-to-talk actions). There is still no radar or sensor power action; `pwr_sensors` is
read-only.

- **Holdable**: accepts `hold_ms` (up to 10 s).
- **Confirm**: StarDeck treats these as destructive and only fires them after a 1.5 s hold.
  Any button for them (ESP32, HA) should require the same deliberate confirmation.
- Actions are only ever sent from a deliberate player input, never from telemetry
  (PLAN.md section 6).

## lights_controller

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_lights` | LIGHTS |  |  | `lights` |
| `v_lights_off` | LGT OFF |  |  |  |
| `v_lights_on` | LGT ON |  |  |  |

## player

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `mobiglas` | MOBIGLAS |  |  |  |
| `toggleEquipHelmet` | HELMET |  |  |  |
| `toggle_flashlight` | FLASHLT |  |  |  |
| `v_starmap` | STARMAP |  |  |  |
| `visor_wipe` | WIPE |  |  |  |

## player_choice

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `pc_pit_inventory` | INVENTRY |  |  |  |

## player_emotes

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `emote_agree` | AGREE |  |  |  |
| `emote_angry` | ANGRY |  |  |  |
| `emote_atease` | AT EASE |  |  |  |
| `emote_attention` | ATTENTN |  |  |  |
| `emote_blah` | BLAH |  |  |  |
| `emote_bored` | BORED |  |  |  |
| `emote_bow` | BOW |  |  |  |
| `emote_burp` | BURP |  |  |  |
| `emote_cheer` | CHEER |  |  |  |
| `emote_chicken` | CHICKEN |  |  |  |
| `emote_clap` | CLAP |  |  |  |
| `emote_come` | COME |  |  |  |
| `emote_cry` | CRY |  |  |  |
| `emote_dance` | DANCE |  |  |  |
| `emote_disagree` | DISAGREE |  |  |  |
| `emote_failure` | FAILURE |  |  |  |
| `emote_flex` | FLEX |  |  |  |
| `emote_flirt` | FLIRT |  |  |  |
| `emote_gasp` | GASP |  |  |  |
| `emote_gloat` | GLOAT |  |  |  |
| `emote_greet` | GREET |  |  |  |
| `emote_laugh` | LAUGH |  |  |  |
| `emote_launch` | LAUNCH |  |  |  |
| `emote_point` | POINT |  |  |  |
| `emote_rude` | RUDE |  |  |  |
| `emote_salute` | SALUTE |  |  |  |
| `emote_sit` | SIT |  |  |  |
| `emote_sleep` | SLEEP |  |  |  |
| `emote_smell` | SMELL |  |  |  |
| `emote_taunt` | TAUNT |  |  |  |
| `emote_threaten` | THREATEN |  |  |  |
| `emote_wait` | WAIT |  |  |  |
| `emote_wave` | WAVE |  |  |  |
| `emote_whistle` | WHISTLE |  |  |  |

## player_input_optical_tracking

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `foip_cyclechannel` | CHANNEL |  |  |  |
| `foip_pushtotalk` (*not offered*) | PTT | yes |  |  |
| `foip_pushtotalk_proximity` (*not offered*) | PTT PROX | yes |  |  |
| `foip_viewownplayer` | SELF CAM | yes |  |  |
| `headtrack_enabled` | HEADTRK |  |  |  |
| `headtrack_recenter_device` | HT RECTR |  |  |  |
| `hmd_recenter` | VR RECTR |  |  |  |
| `hmd_theater_mode_toggle` | THEATER |  |  |  |
| `hmd_toggle` | VR ON |  |  |  |

## seat_general

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_close_all_doors` | SHUT DRS |  |  |  |
| `v_eject` | EJECT |  | yes |  |
| `v_emergency_exit` | EXT SEAT |  | yes |  |
| `v_enter_remote_turret_1` | TURRET 1 |  |  |  |
| `v_enter_remote_turret_2` | TURRET 2 |  |  |  |
| `v_enter_remote_turret_3` | TURRET 3 |  |  |  |
| `v_light_amplification_off` | LAMP OFF |  |  |  |
| `v_light_amplification_on` | LAMP ON |  |  |  |
| `v_light_amplification_toggle` | LAMP |  |  | `light_amp` |
| `v_lock_all_doors` | LOCK DRS |  |  |  |
| `v_lock_all_ports` | LOCK PRT |  |  |  |
| `v_open_all_doors` | OPEN DRS |  |  |  |
| `v_operator_mode_cycle_back` | OPS PREV |  |  |  |
| `v_operator_mode_cycle_forward` | OPS NEXT |  |  |  |
| `v_set_flight_mode` | FLIGHT |  |  |  |
| `v_set_guns_mode` | GUNS |  |  |  |
| `v_set_mining_mode` | MINING |  |  |  |
| `v_set_quantum_mode` | QUANTUM |  |  |  |
| `v_set_refuel_mode` | REFUEL |  |  |  |
| `v_set_salvage_mode` | SALVAGE |  |  |  |
| `v_set_scan_mode` | SCANNING |  |  |  |
| `v_toggle_all_doorlocks` | DR LOCKS |  |  | `doors_lock` |
| `v_toggle_all_doors` | DOORS |  |  | `doors_open` |
| `v_toggle_all_portlocks` | PRT LOCK |  |  |  |
| `v_unlock_all_doors` | UNLK DRS |  |  |  |
| `v_unlock_all_ports` | UNLK PRT |  |  |  |

## spaceship_docking

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_toggle_docking_request` | DOCKING |  |  |  |

## spaceship_general

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_flightready` | FLT RDY |  |  |  |
| `v_self_destruct` | DESTRUCT |  | yes |  |

## spaceship_mining

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_jettison_volatile_cargo` | JETTISON |  | yes |  |
| `v_mining_use_consumable1` | MODULE 1 |  |  |  |
| `v_mining_use_consumable2` | MODULE 2 |  |  |  |
| `v_mining_use_consumable3` | MODULE 3 |  |  |  |
| `v_mining_use_permanent_modifier` | PERM MOD |  |  |  |
| `v_toggle_mining_laser_type` | FRAC/EXT |  |  |  |

## spaceship_movement

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_atc_loading_area_request` | ATC CRGO |  |  |  |
| `v_atc_request` | ATC |  |  |  |
| `v_deploy_landing_system` | GEAR DN |  |  |  |
| `v_flight_advanced_hud_off` | HUD OFF |  |  |  |
| `v_flight_advanced_hud_on` | HUD ON |  |  |  |
| `v_flight_advanced_hud_toggle` | ADV HUD |  |  |  |
| `v_ifcs_command_off` | CMD OFF |  |  |  |
| `v_ifcs_command_on` | CMD ON |  |  |  |
| `v_ifcs_command_toggle` | CMD |  |  | `ifcs_command_behaviour` |
| `v_ifcs_core_off` | IFCS OFF |  |  |  |
| `v_ifcs_core_on` | IFCS ON |  |  |  |
| `v_ifcs_core_toggle` | IFCS |  |  | `ifcs_core` |
| `v_ifcs_gravity_compensation_off` | GRV OFF |  |  |  |
| `v_ifcs_gravity_compensation_on` | GRV ON |  |  |  |
| `v_ifcs_gravity_compensation_toggle` | GRAVCOMP |  |  | `ifcs_gravity_comp` |
| `v_ifcs_gsafe_off` | G-SF OFF |  |  |  |
| `v_ifcs_gsafe_on` | G-SF ON |  |  |  |
| `v_ifcs_proximity_assist_off` | PROX OFF |  |  |  |
| `v_ifcs_proximity_assist_on` | PROX ON |  |  |  |
| `v_ifcs_proximity_assist_toggle` | PROX |  |  | `ifcs_prox_assist` |
| `v_ifcs_reset_gmeter_max` | G RESET |  |  |  |
| `v_ifcs_speed_limiter_down` | LIM DN | yes |  |  |
| `v_ifcs_speed_limiter_off` | LIM OFF |  |  |  |
| `v_ifcs_speed_limiter_on` | LIM ON |  |  |  |
| `v_ifcs_speed_limiter_toggle` | SPD LIM |  |  | `ifcs_speed_limiter` |
| `v_ifcs_speed_limiter_up` | LIM UP | yes |  |  |
| `v_ifcs_stability_off` | STAB OFF |  |  |  |
| `v_ifcs_stability_on` | STAB ON |  |  |  |
| `v_ifcs_stability_toggle` | STAB |  |  | `ifcs_stability` |
| `v_ifcs_throttle_set_normal` | NORMAL |  |  |  |
| `v_ifcs_throttle_set_sticky` | STICKY |  |  |  |
| `v_ifcs_throttle_swap_mode` | SWAP THR |  |  | `ifcs_cruise` |
| `v_ifcs_toggle_esp` | ESP |  |  | `ifcs_esp` |
| `v_ifcs_toggle_gforce_safety` | G-SAFE |  |  | `ifcs_g_safe` |
| `v_ifcs_vector_decoupling_off` | COUPLED |  |  |  |
| `v_ifcs_vector_decoupling_on` | DECPL ON |  |  |  |
| `v_ifcs_vector_decoupling_toggle` | DECOUPLE |  |  |  |
| `v_ifcs_wind_compensation_off` | WIND OFF |  |  |  |
| `v_ifcs_wind_compensation_on` | WIND ON |  |  |  |
| `v_ifcs_wind_compensation_toggle` | WINDCOMP |  |  | `ifcs_wind_comp` |
| `v_master_mode_cycle` | MODE |  |  |  |
| `v_master_mode_set_nav` | NAV |  |  |  |
| `v_master_mode_set_scm` | SCM |  |  |  |
| `v_retract_landing_system` | GEAR UP |  |  |  |
| `v_toggle_landing_system` | GEAR |  |  | `gear` |
| `v_transform_cycle` | XFORM |  |  |  |
| `v_transform_deploy` | XFRM OUT |  |  |  |
| `v_transform_retract` | XFRM IN |  |  |  |
| `v_vtol_off` | VTOL OFF |  |  |  |
| `v_vtol_on` | VTOL ON |  |  |  |
| `v_vtol_toggle` | VTOL |  |  | `vtol` |

## spaceship_power

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_power_set_off` | PWR OFF |  |  |  |
| `v_power_set_on` | PWR ON |  |  |  |
| `v_power_set_shields_off` | SHLD OFF |  |  |  |
| `v_power_set_shields_on` | SHLD ON |  |  |  |
| `v_power_set_thrusters_off` | THRSTOFF |  |  |  |
| `v_power_set_thrusters_on` | THRST ON |  |  |  |
| `v_power_set_weapons_off` | WPN OFF |  |  |  |
| `v_power_set_weapons_on` | WPN ON |  |  |  |
| `v_power_toggle` | POWER |  |  | `pwr_all` |
| `v_power_toggle_shields` | SHIELDS |  |  | `pwr_shields` |
| `v_power_toggle_thrusters` | THRUST |  |  | `pwr_engines` |
| `v_power_toggle_weapons` | WEAPONS |  |  | `pwr_weapons` |

## spaceship_quantum

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_toggle_qdrive_engagement` | QT DRIVE |  |  |  |

## spaceship_radar

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_invoke_ping` | PING | yes |  |  |

## spaceship_salvage

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `tractor_beam_vehicle_decrease_distance` | TRCT IN |  |  |  |
| `tractor_beam_vehicle_increase_distance` | TRCT OUT |  |  |  |
| `v_salvage_cycle_modifiers_focused` | MOD FOC |  |  |  |
| `v_salvage_cycle_modifiers_left` | MOD L |  |  |  |
| `v_salvage_cycle_modifiers_right` | MOD R |  |  |  |
| `v_salvage_cycle_modifiers_structural` | MOD STR |  |  |  |
| `v_salvage_decrease_beam_spacing` | SPACE - |  |  |  |
| `v_salvage_focus_all_heads` | FOC ALL |  |  |  |
| `v_salvage_focus_disintegrate` | SLV DIS |  |  |  |
| `v_salvage_focus_fracture` | SLV FRAC |  |  |  |
| `v_salvage_focus_left` | FOC L |  |  |  |
| `v_salvage_focus_right` | FOC R |  |  |  |
| `v_salvage_increase_beam_spacing` | SPACE + |  |  |  |
| `v_salvage_reset_gimbal` | GMB RST |  |  |  |
| `v_salvage_toggle_beam_spacing_axis` | AXIS |  |  |  |
| `v_salvage_toggle_gimbal_mode` | SLV GMBL |  |  |  |

## spaceship_scanning

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_dec_scan_focus_level` | FOCUS - |  |  |  |
| `v_inc_scan_focus_level` | FOCUS + |  |  |  |
| `v_scanning_trigger_scan` | SCAN | yes |  |  |

## spaceship_target_hailing

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_target_hail` | HAIL |  |  |  |

## spaceship_weapons

| Action | Label | Holdable | Confirm | Mirrors field |
|---|---|---|---|---|
| `v_weapon_gimbals_state_set_locked` | GMB LOCK |  |  |  |
| `v_weapon_gimbals_state_set_unlocked` | GMB FREE |  |  |  |
| `v_weapon_gimbals_state_toggle` | GIMBAL |  |  |  |
| `v_weapon_pip_combination_type_set_combined_weapon_group` | PIP GRP |  |  |  |
| `v_weapon_pip_combination_type_set_single` | PIP ONE |  |  |  |
| `v_weapon_pip_combination_type_toggle` | PIP MODE |  |  | `wpn_single_pip` |
| `v_weapon_pip_fade_off` | FADE OFF |  |  |  |
| `v_weapon_pip_fade_on` | FADE ON |  |  |  |
| `v_weapon_pip_fade_toggle` | PIP FADE |  |  | `wpn_pip_fade` |
| `v_weapon_pip_prec_line_off` | PREC OFF |  |  |  |
| `v_weapon_pip_prec_line_on` | PREC ON |  |  |  |
| `v_weapon_pip_prec_line_toggle` | PREC LN |  |  | `wpn_prec_lines` |
| `v_weapon_pip_set_lag` | PIP LAG |  |  |  |
| `v_weapon_pip_set_lead` | PIP LEAD |  |  |  |
| `v_weapon_pip_toggle_lead_lag` | LEAD/LAG |  |  | `wpn_lag_pip` |
| `v_weapon_staggered_fire_off` | STGR OFF |  |  |  |
| `v_weapon_staggered_fire_on` | STGR ON |  |  |  |
| `v_weapon_staggered_fire_toggle` | STAGGER |  |  | `wpn_stagger` |
| `v_weapon_ui_scale_off` | MAG OFF |  |  |  |
| `v_weapon_ui_scale_on` | MAG ON |  |  |  |
| `v_weapon_ui_scale_toggle` | MAGNIFY |  |  | `wpn_magnified` |
