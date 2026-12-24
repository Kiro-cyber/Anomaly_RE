# Anomaly_RE Port Progress (2026-12-24)

## Merged to main earlier
- LZO length-run overflow fix (`checked_len_add`)
- Full LZO dictionary compressor
- Parallel-fix capability audit report

## In progress (local package `Anomaly_RE_port_progress/`)

### 1. HUD action motions + aim rotation
- `anm_shots` / `anm_reload` / `anm_hide` (+ empty variants)
- One-shot bone palette playback during Firing/Reloading/Holstering
- `prepare_action_playback` from `collect_hud_draw_parts`
- **Aim rotation**: `aim_hud_offset_rot` / `aim_hud_offset_pos` on the fallback HUD root path

### 2. Co-op IPv6 host CLI
```
--host-ipv6    Bind co-op host on IPv6 (use with --host)
```

## Remaining parity
- Script layers / independent hand IK
- HUD lighting
- STUN hole-punch CLI (`--stun`)
- XRRL relay CLI flag
- Visual comparison vs Monolith with live assets

## Do not merge
`feature/hud-action-motion-aliases` — `game_loop.rs` corrupted by placeholder commit.
