# Anomaly_RE Port Progress (2026-12-24)

## Merged to main
- LZO security fix + dictionary compressor
- Parallel-fix capability audit

## Branch `feature/port-parity`

### HUD (`crates/xray-engine/src/hud_weapon.rs`)
| Feature | Status |
|---------|--------|
| Action motions (shots/reload/hide) | done |
| Aim rotation on root path | done |
| Script layer `.anm` + pivot + L/R paths | done |
| Hand IK two-bone + reload magazine grab | done |
| PlayBlendAnm / StopBlendAnm API | done |
| Aim+walk locomotion aliases | done |
| HUD fill light + muzzle flash bundle | done |

### Net (`crates/xray-engine/src/main.rs`)
| `--host-ipv6` / `--stun-query` / `--relay-server` / STUN on connect | done |

### Render (`crates/xray-engine/src/render_bridge.rs`)
| HUD dynamic lights into deferred pass | done |

## Apply locally (if needed)
Full sources also in project package `Anomaly_RE_port_progress/`.

```bash
cargo test -p xray-engine script_layer hand_ik reload_enables
```
