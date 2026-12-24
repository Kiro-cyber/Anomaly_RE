#!/usr/bin/env python3
"""Apply Gate 2 engine migration: Dx12Renderer params -> Dx12Backend."""
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "crates/xray-engine/src"

def patch_file(rel, replacements):
    path = ENGINE / rel
    text = path.read_text(encoding="utf-8")
    orig = text
    for a, b in replacements:
        text = text.replace(a, b)
    if text != orig:
        path.write_text(text, encoding="utf-8")
        print("patched", rel)
    else:
        print("skip", rel)

common = [
    ("use xray_render_dx12::Dx12Renderer;", "use xray_render_dx12::Dx12Backend;"),
    ("use xray_render_dx12::renderer::Dx12Renderer;", "use xray_render_dx12::Dx12Backend;"),
    ("use xray_render_dx12::{Dx12Backend, Dx12Renderer};", "use xray_render_dx12::Dx12Backend;"),
    ("&mut Dx12Renderer", "&mut Dx12Backend"),
    ("&mut Option<Dx12Renderer>", "&mut Option<Dx12Backend>"),
    ("Option<&mut Dx12Renderer>", "Option<&mut Dx12Backend>"),
    ("&Dx12Renderer", "&Dx12Backend"),
    ("pub renderer: &'a mut Dx12Renderer,", "pub renderer: &'a mut Dx12Backend,"),
]

for rel in [
    "render_bridge.rs", "level_transition.rs", "loading_screen.rs",
    "ui_inventory.rs", "ui_pause.rs", "ui_pause/layout.rs", "ui_pda.rs",
]:
    patch_file(rel, common)

patch_file("game_loop.rs", [
    ("use xray_render_dx12::Dx12Renderer;", "use xray_render_dx12::Dx12Backend;"),
    ("use xray_render_dx12::{Dx12Backend, Dx12Renderer};", "use xray_render_dx12::Dx12Backend;"),
    ("pub renderer: Option<Dx12Renderer>,", "pub renderer: Option<Dx12Backend>,"),
    ("let mut r = Dx12Renderer::new(1)?;", "let mut r = Dx12Backend::new(1)?;"),
])

lib = ENGINE / "lib.rs"
t = lib.read_text(encoding="utf-8")
if "Dx12Backend" not in t:
    t = t.replace(
        "pub use render_bridge::{FrameRenderStats, HudOverlayState, RenderBridge, RenderBridgeConfig};",
        "pub use render_bridge::{FrameRenderStats, HudOverlayState, RenderBridge, RenderBridgeConfig};\npub use xray_render_api::{CameraFrame, FrameLight, FrameSubmit, RendererBackend};\npub use xray_render_dx12::Dx12Backend;",
    )
    lib.write_text(t, encoding="utf-8")
    print("patched lib.rs")
print("Gate 2 engine migration complete")
