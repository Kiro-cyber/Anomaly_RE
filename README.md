# Anomaly_RE

[English](README.md) | [Русский](README.ru.md)

**A clean-room Rust port of the S.T.A.L.K.E.R. Anomaly X-Ray runtime.**

Anomaly_RE aims to run the original Anomaly game data on an independent Rust engine, without relying on the original C++ X-Ray runtime. The project targets Anomaly 1.5.3 and a compatibility set of 22 mods.

**DirectX 12 is the only supported graphics backend. DX11 is out of scope.**

Repository: https://github.com/Kiro-cyber/Anomaly_RE

> **Project status:** active development. Existing subsystems and APIs do not imply complete game compatibility. Features marked as planned or incomplete below must not be considered production-ready.

## Current status

| Subsystem | Status |
|---|---|
| Rust workspace and engine runtime | Core crates and runtime are present; integration continues |
| VFS and LTX | Archive and loose-file mounting is implemented; full compatibility with real installations still needs validation |
| X-Ray formats | Parsers for several formats (including OGF/OMF/ANM) exist; format coverage is incomplete |
| LZO decompression | Bounds/length safety fixes are present |
| DX12 renderer | Main and only graphics backend; scene/rendering parity validation remains |
| Renderer-neutral API | Contracts and DX12 adapter exist; UI producer and runtime integration are incomplete |
| World/level loading | Loaders and data structures exist; complete loading of original levels is not yet verified |
| LuaJIT 5.1 | Embedded runtime exists; full X-Ray/Anomaly API and script parity are incomplete |
| HUD, gameplay, network and audio | Partial implementations; parity work remains |
| Mod support | VFS mounting exists; full mod compatibility, DLTX and runtime hooks require further work |
| Standalone Launcher | Planned; not yet considered complete |
| ModDB integration | Planned for the STALKER Anomaly addons/downloads catalog |
| Standalone packaging | Not ready for release |

Port completion is tracked by [RUST_EDITION_MIGRATION.md](docs/RUST_EDITION_MIGRATION.md) and [REQUIREMENTS_MATRIX.md](docs/REQUIREMENTS_MATRIX.md). A successful build or the presence of a backend alone does not mean the port is complete.

## Project goals

- Run original Anomaly data through the Rust runtime.
- Mount original `.db*` and `.xdb*` archives, loose `gamedata/` files and mod overlays through VFS.
- Load real levels, geometry, collision, models, textures, sounds, configuration and environment data.
- Complete the DX12 mesh, shader, material, texture, lighting, shadow, sky/weather, particle and post-processing pipelines.
- Finish a renderer-neutral UI contract and migrate HUD, inventory, PDA, menus and other screens to it.
- Expand LuaJIT 5.1 bindings and gameplay-system compatibility.
- Provide mod and build-profile management integrated with VFS.
- Deliver a separate graphical launcher that starts `xray-engine.exe`, not the original `AnomalyDX*.exe`.

## Original game data

Anomaly_RE is intended to use an existing Anomaly installation, for example:

```text
D:\Games\Anomaly
```

The original game archives should remain in the game directory; they do not need to be copied into this repository or duplicated in the engine distribution. The VFS is intended to read numbered `.db*` / `.xdb*` archives and loose files directly from the installation.

Example runtime invocation on Windows:

```powershell
.\xray-engine.exe -fsltx "D:\Games\Anomaly\fsgame.ltx" -level l01_escape
```

A running process is not proof that a level has loaded correctly. Acceptance requires verified world loading, resource availability, a functioning game loop and visible DX12 output on real game data.

## Graphics and UI

DX12 is the sole graphics target. The intended renderer includes:

- X-Ray mesh and model rendering;
- shader and material pipelines;
- texture resources, mipmaps and samplers;
- lighting, shadows and environment rendering;
- sky, weather, particles and visual effects;
- transparency and post-processing;
- GPU resource lifetime and synchronization;
- UI rendering through the shared renderer-neutral API.

The UI contract is intended to serve HUD, inventory, PDA, main/pause menus, dialogs, trading and settings. Screens are complete only when connected to actual game state, input/navigation and the DX12 renderer.

## Anomaly RE Launcher (planned)

The standalone graphical launcher is intended to run outside the IDE and launch the Rust engine. Planned features:

- detect and validate the original Anomaly installation;
- choose levels and launch options;
- install, remove, enable and disable mods;
- manage load order and report file conflicts;
- create, import, export and switch mod/build profiles;
- display runtime logs and diagnostics;
- provide separate Mods, Builds, ModDB Downloads, Settings and Logs sections.

The planned distribution directory is `D:\Anomaly_RE`, separate from the original game directory. Large original archives should not be duplicated.

## Mods and ModDB

The mod catalog is specifically for **S.T.A.L.K.E.R. Anomaly**:

- [STALKER Anomaly on ModDB](https://www.moddb.com/mods/stalker-anomaly)
- [Anomaly Addons](https://www.moddb.com/mods/stalker-anomaly/addons)
- [Anomaly Downloads](https://www.moddb.com/mods/stalker-anomaly/downloads)

The launcher should display addon metadata and source links and integrate enabled mods with VFS overlays and profiles. Downloads must use officially permitted access methods. It must not bypass authentication, CAPTCHA or other site restrictions; when automated download is unavailable, it should open the original ModDB page.

The 22-mod set is a compatibility target for testing, not a claim that all 22 mods are already supported.

## Development roadmap

1. **VFS and formats:** validate archive reading against a full Anomaly installation and close format-compatibility gaps.
2. **World loading:** load a real level and its geometry, collision, environment, objects and gameplay data.
3. **DX12 scene renderer:** complete mesh/material/texture/shader pipelines, followed by lighting, shadows, sky/weather, particles and post-processing.
4. **UI integration:** complete the neutral contract and connect HUD, inventory, PDA and menus.
5. **Gameplay and scripting:** expand LuaJIT bindings and game-system/script compatibility.
6. **Mods:** complete overlays, load order, conflict reporting, DLTX/runtime hooks and compatibility validation.
7. **Launcher:** implement runtime launch, settings, logs, mod management and profiles.
8. **ModDB catalog:** implement Anomaly-specific addon discovery and safe download handoff.
9. **End-to-end validation:** verify Launcher → EngineRuntime → VFS → WorldLoader → DX12 → UI using original game data.

## Requirements

| Component | Target |
|---|---|
| OS | Windows 10/11 x64 |
| Graphics | DirectX 12 |
| Rust | 1.85+ (edition 2024) |
| Game data | An installed S.T.A.L.K.E.R. Anomaly copy |

## Build

```powershell
git clone https://github.com/Kiro-cyber/Anomaly_RE.git
cd Anomaly_RE
cargo build --release --manifest-path crates/Cargo.toml -p xray-engine
```

## Run

```powershell
crates\target\release\xray-engine.exe -fsltx "D:\Games\Anomaly\fsgame.ltx" -level l01_escape
```

Useful runtime options include `-fsltx`, `-level`, `-save`, `-connect`, `--host`, `--nickname`, `--width`, `--height`, `--no-vsync`, `--headless` and `--max-frames`. Run `xray-engine.exe --help` for the current CLI.

## Tests and validation

Run from the repository root:

```powershell
cargo fmt --manifest-path crates/Cargo.toml --all -- --check
cargo test --manifest-path crates/Cargo.toml --workspace --all-targets
cargo clippy --manifest-path crates/Cargo.toml --workspace --all-targets
```

Full workspace validation should follow the main integration audit. Release acceptance additionally requires Windows/DX12 testing against an actual Anomaly installation, including archive mounting, level loading, visible rendering, UI interaction, launcher startup and mod profiles.

## Workspace layout

```text
crates/
  xray-core          # LTX/DLTX and shared engine primitives
  xray-vfs           # Game archives, loose files and mod overlays
  xray-formats       # OGF / OMF / ANM / other X-Ray formats
  xray-render-api    # Renderer-neutral contracts
  xray-render-dx12   # Sole graphics backend
  xray-scripting     # Embedded LuaJIT host and game bindings
  xray-audio
  xray-net
  xray-engine        # Runtime and game loop
```

The original C++ sources under `src/` are reference material for compatibility work, not a runtime dependency of the Rust engine.

## Clean-room and game data

- The Rust runtime is intended to avoid a dependency on the original C++ X-Ray runtime.
- Original game assets are not distributed in this repository.
- S.T.A.L.K.E.R. / Anomaly names and game data remain the property of their respective rights holders.

See [RUST_EDITION_MIGRATION.md](docs/RUST_EDITION_MIGRATION.md), [REQUIREMENTS_MATRIX.md](docs/REQUIREMENTS_MATRIX.md) and [License.txt](License.txt).
