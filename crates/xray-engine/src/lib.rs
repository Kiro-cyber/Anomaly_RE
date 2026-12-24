//! X-Ray Monolith Standalone Pure-Rust Engine

pub mod alife_manager;
pub mod camera;
pub mod game_loop;
pub mod hud_weapon;
pub mod input;
mod inventory_animation;
pub mod launcher;
pub mod level_transition;
mod loading_screen;
pub mod physics;
pub mod render_bridge;
mod script_bootstrap;
pub mod timer;
pub mod ui_inventory;
pub mod ui_pda;
mod ui_pause;
mod ui_message_box;
pub mod window;
pub mod world_loader;

pub use xray_audio;
pub use xray_audio::{AudioListener, AudioManager, AudioManagerConfig, SurfaceMaterialCategory};

pub use alife_manager::{AlifeManager, EntityRole, LiveAlifeEntity, RemotePeerAvatar};
pub use camera::{FirstPersonCamera, DEFAULT_FAR_Z, DEFAULT_FOV_DEG, DEFAULT_NEAR_Z};
pub use game_loop::{EngineConfig, EngineRuntime, NetworkSession};
pub use launcher::{resolve_game_root, validate_game_root, LauncherConfig, LauncherError};
pub use script_bootstrap::bootstrap_scripts;
pub use hud_weapon::{
    hud_projection_matrix, BallisticImpact, HudDrawPart, HudWeaponController, ShotReport,
    WeaponFireMode, WeaponSpec, WeaponState,
};
pub use input::{Action, EngineInput, MouseButton};
pub use level_transition::{
    canonical_level_name, lookup_level_metadata, resolve_level_vfs_dir, ActiveTransition,
    LevelChangerVolume, LevelTransitionManager, TransitionState, TransitionStepOutput,
    TransitionUiLayout, TravelPrompt, ZoneLevelMetadata,
};
pub use physics::{CapsuleConfig, StalkerController};
pub use render_bridge::{FrameRenderStats, HudOverlayState, RenderBridge, RenderBridgeConfig};
pub use xray_render_api::{CameraFrame, FrameLight, FrameSubmit, RendererBackend, RendererBackendDyn};
pub use xray_render_dx12::Dx12Backend;
pub use xray_render_dx11::Dx11Renderer;
pub use timer::EngineTimer;
pub use ui_inventory::{
    DialoguePromptState, DragState, EquipmentSlot, InventoryItem, InventoryLayout,
    InventoryManager, ItemCategory, ItemUseEffect, UiFontResource, UseTarget,
};
pub use ui_pda::{MapBlip, MapBlipKind, PdaLayout, PdaManager, PdaTab, QuestTrackerEntry};
pub use window::{EngineWindow, WindowConfig, WindowEvent};
pub use world_loader::{
    LevelLoadConfig, LoadedDynamicModel, LoadedVisualMesh, LoadedWorld, WorldLoadError,
    WorldLoadSummary, WorldLoader, WorldWeatherState,
};
