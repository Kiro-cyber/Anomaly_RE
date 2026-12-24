# Gate 4 — LuaJIT scripting

## Runtime foundation

- mlua is configured for vendored LuaJIT 5.1 and enabled by default.
- ScriptHost::do_file executes loaded source in one persistent Lua state.
- Runtime errors include the VFS script path.
- UTF-8/BOM and Windows-1251 source decoding is retained.

## Remaining compatibility work

- Register the full Anomaly/X-Ray Lua API and native libraries (level, game, alife, db, xr_effects, bind_* and others).
- Implement VFS-backed require/module loading and original bootstrap execution order.
- Reproduce required standard libraries and LuaJIT settings used by Anomaly and popular mods.
- Validate against original installed game scripts and mod scripts; interpreter availability alone does not establish compatibility.
