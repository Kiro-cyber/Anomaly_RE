# S.T.A.L.K.E.R. Anomaly 1.5.3 — Rust Edition Migration Plan

## Accepted project decisions

- Target game: original S.T.A.L.K.E.R. Anomaly installation, preserving compatibility with its existing data, scripts, configs, archives and third-party mods.
- Initial compatibility baseline: Anomaly 1.5.3 and the user's documented 22-mod set. This list is a regression baseline, **not a maximum supported mod count or a whitelist**.
- Renderer policy: **DirectX 12 is the sole supported graphics backend**. DirectX 11 is out of scope and must not remain as a workspace member, engine dependency, or runtime path. Keep renderer-neutral contracts where they reduce coupling, but do not build a second graphics backend.
- Script runtime: **LuaJIT 5.1**, with an Anomaly/X-Ray compatibility API.
- Distribution target: a standalone `Anomaly.exe`-style launcher/runtime that reads an existing game installation. Original game assets are not bundled or modified.
- Compatibility goal: preserve existing game data and mods wherever possible; document unavoidable exceptions rather than silently emulating them.

## Verified state of the supplied repository snapshot

The supplied archive is a Rust workspace with these crates:

- `xray-core`: LTX/DLTX parsing and configuration resolution.
- `xray-vfs`: `.db*` / `.xdb*` virtual filesystem and game-data layering.
- `xray-formats`: parsers/codecs for a range of X-Ray asset and save formats.
- `xray-render-api`: renderer-neutral frame, mesh, material, light and UI contracts.
- `xray-render-dx12`: the sole DirectX 12 renderer crate.
- `xray-audio`: audio decoding/mixing and Windows WASAPI output.
- `xray-net`: networking.
- `xray-engine`: runtime, gameplay systems, UI and the renderer bridge.

Important verified gaps:

1. `crates/xray-engine/Cargo.toml` depends directly on `xray-render-dx12`.
2. `crates/xray-engine/src/game_loop.rs` stores `Option<Dx12Renderer>` and constructs `Dx12Renderer` directly.
3. `crates/xray-engine/src/render_bridge.rs` imports DX12-specific resource types and accepts `&mut Dx12Renderer` throughout its rendering methods.
4. `camera.rs`, `hud_weapon.rs`, `ui_inventory.rs`, `ui_pda.rs`, `ui_pause.rs`, `ui_pause/layout.rs`, `loading_screen.rs`, and `level_transition.rs` also expose DX12-specific types.
5. `xray-scripting` embeds LuaJIT 5.1 through `mlua` with vendored LuaJIT. `ScriptHost` executes loaded chunks in a persistent VM; full X-Ray/Anomaly globals, userdata, callbacks and game-runtime wiring remain incomplete. `.scoc` parsing/marshalling remains separate from Lua execution.
6. The repository README documents the DX12/Shader Model 6.6 renderer. DX11 scaffolding was incomplete and has been removed from the supported workspace.

The engine currently constructs DX12 directly. The remaining renderer work is to complete the DX12 frame, resource and UI paths; DX11 is intentionally not part of the target architecture.

## Required target workspace

### Renderer

Retain and complete `xray-render-dx12` and its `Dx12Renderer` implementation as the sole graphics backend. Keep renderer-neutral contracts where practical, with DX12-specific implementation details contained behind the engine rendering boundary.

Do not implement or reintroduce a DX11 backend. Concentrate renderer work on completing DX12 scene, material, texture, animation, lighting, post-processing and UI paths.

Keep DX12-native concepts (descriptor heaps, command lists and resource barriers) inside the DX12 backend; do not expose them through renderer-neutral gameplay and UI contracts.

### Renderer-neutral engine boundary

Preserve and extend renderer-neutral data contracts alongside the DX12-specific bridge:

- camera matrices and frame constants;
- mesh/vertex/index data;
- material and texture descriptions;
- world, dynamic-entity, particle, wallmark and UI draw packets;
- resize, begin-frame, submit-frame and present lifecycle.

Engine/gameplay code should depend on these contracts where backend independence is required. Backend adapters may use `Dx12Renderer`, `DescriptorIndex`, DX12 resource handles and DX12 push-constant structures internally; those types should not leak into renderer-neutral gameplay contracts.

### LuaJIT

The existing `xray-scripting` crate embeds LuaJIT 5.1 and must complete:

- VM lifecycle and script search paths through the game VFS (implemented: persistent VM, VFS discovery and preload of the script tree);
- X-Ray/Anomaly global tables and userdata bindings (registration seam exists; domain bindings remain incomplete);
- callback registration and dispatch;
- error reporting with script path and useful Lua diagnostics;
- deterministic teardown/reload boundaries;
- compatibility tests using unmodified scripts from a legally supplied Anomaly installation.\n\n`EngineRuntime` exposes native-global registration, individual script execution and ordered execution of the available core bootstrap chunks. Bootstrap execution remains explicit until required engine globals are registered.

The `.scoc` serializer/parser remains a separate persistence concern; it must not be mistaken for a script VM.

### Compatibility layers

Keep these separate so each can be tested:

1. `xray-vfs`: file lookup, archive mounting, `$game_*` aliases and mod priority.
2. `xray-core`: LTX/DLTX parsing, include handling and override semantics.
3. `xray-formats`: binary asset codecs.
4. `xray-scripting`: LuaJIT and X-Ray/Anomaly script API.
5. `xray-engine`: gameplay behavior and runtime orchestration.
6. `xray-render-dx12`: primary rendering backend.
7. `xray-render-dx12`: sole rendering backend.

## Migration sequence and acceptance gates

### Gate 0 — Baseline and reproducibility

- Preserve the supplied archive as an untouched baseline.
- Build/test the original workspace on Windows x64 with the documented Rust/MSVC toolchain.
- Record exact failing tests and missing runtime assets.

### Gate 1 — Renderer backend bring-up

- Preserve and validate the existing DX12 device/queue/swapchain path.
- Validate the DX12 device, queues, swap chain, resize, frame lifecycle and presentation path.
- Verify each supported backend on Windows; do not claim scene rendering at this gate.

### Gate 2 — Renderer-neutral interface

- Move camera/frame/mesh/material/UI packet types out of DX12 crate.
- Port the engine bridge and UI callers to the neutral interface.
- Keep backend-specific DX12 resource operations inside the render bridge; migrate gameplay/UI packet production to renderer-neutral contracts where practical.

### Gate 3 — Scene rendering

- Implement and validate complete scene rendering on the sole supported backend: DX12.
- Implement vertex/index buffers, textures, depth, rasterizer/blend states, shaders, render targets and basic world mesh rendering.
- Then add skeletal meshes, HUD weapon, particles, wallmarks, weather, shadows and post-processing.

### Gate 4 — LuaJIT and script API

- Embed LuaJIT 5.1 and implement API coverage incrementally against Anomaly 1.5.3 scripts.
- A VM that merely executes Lua syntax is insufficient; X-Ray globals, callbacks, userdata and expected semantics are required.

### Gate 5 — Original Anomaly and mod compatibility

- Preserve compatibility with an unmodified, legally supplied original Anomaly installation and its normal mod-loading workflows.
- Validate the documented 22-mod baseline, then expand coverage to third-party Anomaly mods beyond that list.
- Do not impose a fixed mod-count ceiling or infer compatibility from a mod name alone.
- Maintain a growing test matrix with mod/version, dependencies, scripts/configs/assets exercised, and pass/partial/blocked/not-yet-tested states.

### Gate 6 — Standalone packaging

- Provide `Anomaly.exe` (or a renamed runtime executable), first-run game-folder selection, path validation, logs and non-destructive loading of the original installation.
- Do not redistribute the game's proprietary assets.

## User's enabled mod test set (22 entries)

1. Anomaly Radio Revamp
2. MCM_
3. Boomsticks_and_Sharpsticks_
4. Vagon HUD
5. BHS_reworked_
6. Animated_Campfire_Ignition
7. FDDA
8. Persistent_PDA_Radio_v
9. JSRS_Port_
10. Immersion Body Sounds
11. Breath of the Zone - Ambience Control 4.0
12. Enhanced_NPC_Death_Sounds
13. stories_from_the_zone
14. Outfit Animations
15. T.H.A.P. Rework 2.3
16. swm_visible_body
17. KVMA HD MR2.2
18. Spatial
19. HD_Models_Icon_compatibility_DLTX
20. Project INVERNO
21. [ Relax'ing ] The Movement Sound [ RMS ]
22. SNOW_GEAR

This list is the compatibility target, not proof that any of these mods currently work in the supplied runtime.

## Current implementation status

- [x] Decisions recorded: DX12-only renderer, LuaJIT 5.1, Anomaly 1.5.3 baseline.
- [x] Supplied workspace structure and renderer/script gaps audited.
- [ ] Windows baseline build/test recorded.
- [ ] DX12 primary backend validated on Windows.
- [ ] Renderer-neutral API extracted.
- [ ] Engine migrated off DX12-specific types.
- [ ] LuaJIT VM and Anomaly API implemented.
- [ ] 22-mod baseline compatibility suite passed; broader third-party mod coverage tracked separately.
- [ ] Standalone packaging completed.

## Tooling limitation for this audit session

The current execution environment does not have `rustc` or `cargo` installed and is not a Windows/MSVC environment. Source-level changes can be prepared here, but Windows compilation, D3D11 runtime validation and GPU testing must be performed on a Windows development machine. No build or runtime success is claimed in this document.
