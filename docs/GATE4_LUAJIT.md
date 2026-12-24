# Gate 4 — LuaJIT scripting

## Done (host layer)

- `ScriptHost` + `ScriptHostConfig`
- VFS discovery of Anomaly bootstrap scripts
- Binding registry (`level`, `xr_effects`, `bind_stalker`, …)
- Staged `do_file` without runtime
- Feature flag `lua` reserved for mlua/LuaJIT link

## Next

- Embed Lua 5.1 / LuaJIT (`mlua` or `luajit-src`)
- Register X-Ray C API surface used by Anomaly scripts
- Load `gamedata/scripts` from game install
