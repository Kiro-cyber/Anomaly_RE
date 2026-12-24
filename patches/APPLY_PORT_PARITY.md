# Apply port-parity

Branch: `feature/port-parity`

```bash
git fetch origin
git checkout feature/port-parity
cargo test -p xray-engine script_layer hand_ik reload_enables
```

Or from the local package:
```bash
cp Anomaly_RE_port_progress/hud_weapon.rs crates/xray-engine/src/
cp Anomaly_RE_port_progress/main.rs crates/xray-engine/src/
cp Anomaly_RE_port_progress/render_bridge.rs crates/xray-engine/src/
```
