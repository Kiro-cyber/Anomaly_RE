//! Pure-Rust 3D Spatial Audio Engine for X-Ray Monolith (`xray-audio`)
//!
//! Provides:
//! - Pure-Rust `.ogg` Vorbis I container demuxing & decoding streaming from `xray-vfs` (`ogg_vorbis`)
//! - X-Ray `xr_sound` comment chunk metadata reader (`OggXRayParams`: `min_dist`, `max_dist`, `base_volume`, `game_type`)
//! - 3D listener transform, distance attenuation curves, stereo panning, and `level.som` occlusion (`spatial`)
//! - Multi-voice resampling software spatial mixer (`mixer`)
//! - Windows WASAPI shared-mode hardware audio output with headless fallback (`backend`)
//! - High-level X-Ray gameplay audio coordinator: material footsteps, weather wind/rain/thunder, ALife & weapons (`manager`)

pub mod backend;
pub mod manager;
pub mod mixer;
pub mod ogg_vorbis;
pub mod spatial;

pub use backend::{AudioOutputBackend, WasapiAudioOutput};
pub use manager::{
    AudioEngineStats, AudioManager, AudioManagerConfig, SurfaceMaterialCategory,
    classify_material_name, resolve_surface_category,
};
pub use mixer::{AudioCategory, DEFAULT_MIXER_SAMPLE_RATE, SoundClip, SpatialAudioMixer, VoiceId};
pub use ogg_vorbis::{
    DecodedOggAudio, OggVorbisError, VorbisStreamDecoder, decode_ogg_bytes, decode_ogg_from_vfs,
    open_ogg_stream, resolve_sound_vpath,
};
pub use spatial::{
    AttenuationModel, AudioEmitter3D, AudioListener, SpatialMixGains, compute_spatial_gains,
};
