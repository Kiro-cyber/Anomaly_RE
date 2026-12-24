# Anomaly_RE Port Progress (2026-12-24)

## Merged to main
- LZO length-run overflow fix (`checked_len_add`)
- Full LZO dictionary compressor
- Parallel-fix capability audit report

## Ready to apply (local package `Anomaly_RE_port_progress/`)

### HUD (`hud_weapon.patch`)
1. Action motions: `anm_shots` / `anm_reload` / `anm_hide` (+ empty)
2. Aim rotation: `aim_hud_offset_rot` / `aim_hud_offset_pos` on fallback root path
3. `prepare_action_playback` from `collect_hud_draw_parts`

### Net CLI (`main_net_cli.patch`)
```
--host-ipv6              Bind co-op host on IPv6
--stun-query [server]    One-shot STUN public address query (then exit)
```

## Remaining
- Script layers / hand IK
- HUD lighting
- STUN hole-punch in session connect path
- XRRL relay CLI
- Live visual parity checks

## Broken remote branch
Do **not** merge `feature/hud-action-motion-aliases` (corrupted `game_loop.rs`).
