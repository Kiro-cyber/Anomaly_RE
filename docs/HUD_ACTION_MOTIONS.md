# HUD Action Motion Aliases

## What this does
Plays Monolith-style one-shot HUD animations during combat:
- `anm_shots` / `anm_shots_empty` while firing
- `anm_reload` / `anm_reload_empty` while reloading
- `anm_hide` / `anm_hide_empty` while holstering

Loaded from the weapon HUD LTX section (same CSV format as locomotion aliases).
Bone palettes drive hands + item; timers extend to cover clip duration.

## Apply (from repo root)

```bash
git apply patches/hud_action_motion_aliases.patch
# or copy the full file from the local package Anomaly_RE_hud_action/hud_weapon.rs
```

`game_loop.rs` does **not** need changes — `prepare_action_playback` is called
from `collect_hud_draw_parts` when VFS is available.

## GitHub branches
- **Use:** `feature/hud-action-motions` (this branch, clean from main).
- **Avoid:** `feature/hud-action-motion-aliases` — intermediate commits corrupted `game_loop.rs`.
