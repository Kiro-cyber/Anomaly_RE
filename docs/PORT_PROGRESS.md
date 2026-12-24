# Anomaly_RE Port Progress (2026-12-24)

## Merged to main
- LZO security fix + dictionary compressor
- Parallel-fix capability audit

## Local package `Anomaly_RE_port_progress/`

### HUD (`hud_weapon.patch`)
| Feature | Status |
|---------|--------|
| `anm_shots` / `anm_reload` / `anm_hide` | done |
| Aim rotation on root path | done |
| `ScriptLayer` / `ScriptLayerStack` | done (control plane) |
| Hand IK / full script animator | open |

### Net CLI (`main_net_cli.patch`)
| Flag | Status |
|------|--------|
| `--host-ipv6` | done |
| `--stun-query [server]` | done |
| `--relay-server [bind]` | done |
| STUN in session connect | open |

## Apply
```bash
git checkout -b feature/port-parity origin/main
git apply Anomaly_RE_port_progress/hud_weapon.patch
git apply Anomaly_RE_port_progress/main_net_cli.patch
```

## Do not merge
`feature/hud-action-motion-aliases` — corrupted `game_loop.rs`.
