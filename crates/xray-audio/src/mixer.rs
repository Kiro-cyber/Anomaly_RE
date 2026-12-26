//! Pure-Rust Multi-Voice Spatial Software Audio Mixer (`xray-audio`)
//!
//! Resamples mono/stereo clips to the mixer sample rate (`48000 Hz`), applies smoothed
//! 3D spatial stereo gains per voice, respects X-Ray sound categories, and sums active voices
//! with a soft master limiter.

use std::collections::BTreeMap;
use std::sync::Arc;

use xray_formats::sound_env::{OggXRayParams, SoundOcclusionMesh};

use crate::spatial::{AudioEmitter3D, AudioListener, compute_spatial_gains};

/// Default shared mixer output sample rate matching Windows WASAPI shared mode.
pub const DEFAULT_MIXER_SAMPLE_RATE: u32 = 48_000;

/// Unique opaque identifier for a playing or queued voice inside [`SpatialAudioMixer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VoiceId(pub u64);

/// Logical mixing bus categories for independent volume control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AudioCategory {
    Sfx,
    Footstep,
    Weapon,
    Ambient,
    Weather,
    Dialogue,
    Interface,
}

/// Decoded PCM audio clip ready for fast lock-free-style mixing across voices.
#[derive(Debug, Clone)]
pub struct SoundClip {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u8,
    /// Interleaved `f32` PCM samples normalized to `[-1.0, 1.0]`.
    pub samples: Vec<f32>,
    pub xray_params: OggXRayParams,
}

impl SoundClip {
    pub fn frame_count(&self) -> usize {
        let ch = usize::from(self.channels.max(1));
        self.samples.len() / ch
    }

    pub fn duration_seconds(&self) -> f32 {
        self.frame_count() as f32 / self.sample_rate.max(1) as f32
    }

    /// Read one interleaved channel with linear interpolation at a fractional frame position.
    #[inline]
    fn sample_channel_at(&self, frame_pos: f64, channel: usize) -> f32 {
        let frames = self.frame_count();
        if frames == 0 {
            return 0.0;
        }
        let channels = usize::from(self.channels.max(1));
        let idx0 = (frame_pos.floor() as usize).min(frames - 1);
        let idx1 = (idx0 + 1).min(frames - 1);
        let frac = (frame_pos - frame_pos.floor()) as f32;
        let s0 = self.samples[idx0 * channels + channel];
        let s1 = self.samples[idx1 * channels + channel];
        s0 + (s1 - s0) * frac
    }

    /// Downmix the Vorbis channel order to mono for spatialized emitters.
    #[inline]
    fn sample_mono_at(&self, frame_pos: f64) -> f32 {
        let [left, right] = self.sample_stereo_at(frame_pos);
        (left + right) * 0.5
    }

    /// Downmix Vorbis channel layouts to stereo. Channel order follows the Vorbis I mapping:
    /// L/R, center, rear/side, rear-center, then LFE as applicable.
    #[inline]
    fn sample_stereo_at(&self, frame_pos: f64) -> [f32; 2] {
        let channels = usize::from(self.channels.max(1));
        let sample = |channel| self.sample_channel_at(frame_pos, channel);
        const SURROUND: f32 = 0.707_106_77;
        const LFE: f32 = 0.5;

        match channels {
            1 => {
                let mono = sample(0);
                [mono, mono]
            }
            2 => [sample(0), sample(1)],
            3 => {
                let center = sample(1) * SURROUND;
                [sample(0) + center, sample(2) + center]
            }
            4 => [
                sample(0) + sample(2) * SURROUND,
                sample(1) + sample(3) * SURROUND,
            ],
            5 => {
                let center = sample(1) * SURROUND;
                [
                    sample(0) + center + sample(3) * SURROUND,
                    sample(2) + center + sample(4) * SURROUND,
                ]
            }
            6 => {
                let center = sample(1) * SURROUND;
                [
                    sample(0) + center + sample(3) * SURROUND + sample(5) * LFE,
                    sample(2) + center + sample(4) * SURROUND + sample(5) * LFE,
                ]
            }
            7 => {
                let center = sample(1) * SURROUND + sample(5) * 0.5;
                [
                    sample(0) + center + sample(3) * SURROUND + sample(6) * LFE,
                    sample(2) + center + sample(4) * SURROUND + sample(6) * LFE,
                ]
            }
            8 => {
                let center = sample(1) * SURROUND;
                [
                    sample(0)
                        + center
                        + sample(3) * SURROUND
                        + sample(5) * SURROUND
                        + sample(7) * LFE,
                    sample(2)
                        + center
                        + sample(4) * SURROUND
                        + sample(6) * SURROUND
                        + sample(7) * LFE,
                ]
            }
            // Unknown layouts are folded to mono rather than silently dropping channels.
            _ => {
                let mono = (0..channels).map(sample).sum::<f32>() / channels as f32;
                [mono, mono]
            }
        }
    }
}

/// Active voice entry managed by [`SpatialAudioMixer`].
#[derive(Debug, Clone)]
pub struct ActiveVoice {
    pub id: VoiceId,
    pub category: AudioCategory,
    pub clip: Arc<SoundClip>,
    pub emitter: AudioEmitter3D,
    pub looping: bool,
    pub paused: bool,
    pub frame_cursor: f64,
    pub target_left_gain: f32,
    pub target_right_gain: f32,
    pub current_left_gain: f32,
    pub current_right_gain: f32,
    pub effective_pitch: f32,
}

#[inline]
fn finite_volume(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 2.0)
    } else {
        0.0
    }
}

#[inline]
fn finite_sample(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Pure-Rust real-time stereo software spatial mixer.
pub struct SpatialAudioMixer {
    pub sample_rate: u32,
    pub master_volume: f32,
    pub category_volumes: BTreeMap<AudioCategory, f32>,
    pub listener: AudioListener,
    pub occlusion_mesh: Option<Arc<SoundOcclusionMesh>>,
    pub total_frames_mixed: u64,
    pub gameplay_paused: bool,
    next_voice_id: u64,
    voices: BTreeMap<VoiceId, ActiveVoice>,
}

impl Default for SpatialAudioMixer {
    fn default() -> Self {
        Self::new(DEFAULT_MIXER_SAMPLE_RATE)
    }
}

impl SpatialAudioMixer {
    pub fn new(sample_rate: u32) -> Self {
        let mut category_volumes = BTreeMap::new();
        category_volumes.insert(AudioCategory::Sfx, 1.0);
        category_volumes.insert(AudioCategory::Footstep, 0.85);
        category_volumes.insert(AudioCategory::Weapon, 1.0);
        category_volumes.insert(AudioCategory::Ambient, 0.75);
        category_volumes.insert(AudioCategory::Weather, 0.8);
        category_volumes.insert(AudioCategory::Dialogue, 1.0);

        Self {
            sample_rate: sample_rate.max(8_000),
            master_volume: 1.0,
            category_volumes,
            listener: AudioListener::default(),
            occlusion_mesh: None,
            total_frames_mixed: 0,
            gameplay_paused: false,
            next_voice_id: 1,
            voices: BTreeMap::new(),
        }
    }

    pub fn set_category_volume(&mut self, cat: AudioCategory, volume: f32) {
        self.category_volumes.insert(cat, finite_volume(volume));
    }

    pub fn category_volume(&self, cat: AudioCategory) -> f32 {
        self.category_volumes.get(&cat).copied().unwrap_or(1.0)
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Spawn a new playing voice and evaluate its initial spatial stereo gains immediately.
    pub fn play(
        &mut self,
        clip: Arc<SoundClip>,
        category: AudioCategory,
        emitter: AudioEmitter3D,
        looping: bool,
    ) -> VoiceId {
        if self.next_voice_id == 0 {
            return VoiceId(0);
        }
        let id = VoiceId(self.next_voice_id);
        self.next_voice_id = self.next_voice_id.checked_add(1).unwrap_or(0);

        let spatial =
            compute_spatial_gains(&self.listener, &emitter, self.occlusion_mesh.as_deref());
        let cat_vol =
            finite_volume(self.category_volume(category)) * finite_volume(self.master_volume);
        let init_l = spatial.left_gain * cat_vol;
        let init_r = spatial.right_gain * cat_vol;

        self.voices.insert(
            id,
            ActiveVoice {
                id,
                category,
                clip,
                emitter,
                looping,
                paused: false,
                frame_cursor: 0.0,
                target_left_gain: init_l,
                target_right_gain: init_r,
                current_left_gain: init_l,
                current_right_gain: init_r,
                effective_pitch: spatial.effective_pitch,
            },
        );
        id
    }

    pub fn get_voice(&self, id: VoiceId) -> Option<&ActiveVoice> {
        self.voices.get(&id)
    }

    pub fn update_voice_emitter(&mut self, id: VoiceId, emitter: AudioEmitter3D) -> bool {
        if let Some(v) = self.voices.get_mut(&id) {
            v.emitter = emitter;
            true
        } else {
            false
        }
    }

    pub fn stop_voice(&mut self, id: VoiceId) -> bool {
        self.voices.remove(&id).is_some()
    }

    pub fn stop_all(&mut self) {
        self.voices.clear();
    }

    /// Recompute target spatial gains for all active voices from the current [`AudioListener`].
    pub fn refresh_spatial_gains(&mut self) {
        let som = self.occlusion_mesh.as_deref();
        let master = finite_volume(self.master_volume);
        let listener = &self.listener;

        for voice in self.voices.values_mut() {
            let cat_vol = self
                .category_volumes
                .get(&voice.category)
                .copied()
                .unwrap_or(1.0);
            let cat_vol = finite_volume(cat_vol);
            let gains = compute_spatial_gains(listener, &voice.emitter, som);
            voice.target_left_gain = gains.left_gain * cat_vol * master;
            voice.target_right_gain = gains.right_gain * cat_vol * master;
            voice.effective_pitch = gains.effective_pitch;
        }
    }

    /// Mix `out_stereo.len() / 2` interleaved `[L, R, L, R, ...]` float32 frames cleanly.
    pub fn mix_frames(&mut self, out_stereo: &mut [f32]) {
        out_stereo.fill(0.0);
        let out_frames = out_stereo.len() / 2;
        if out_frames == 0 {
            return;
        }

        self.refresh_spatial_gains();

        let mix_sr = self.sample_rate.max(8_000) as f64;
        let inv_frames = 1.0 / out_frames as f32;
        let mut finished = Vec::new();

        for (&id, voice) in &mut self.voices {
            if voice.paused || (self.gameplay_paused && voice.category != AudioCategory::Interface)
            {
                continue;
            }
            let src_frames = voice.clip.frame_count();
            if src_frames == 0 {
                finished.push(id);
                continue;
            }

            let source_rate = voice.clip.sample_rate.max(1) as f64;
            let pitch = if voice.effective_pitch.is_finite() && voice.effective_pitch > 0.0 {
                voice.effective_pitch as f64
            } else {
                1.0
            };
            let step = (source_rate / mix_sr) * pitch;
            let start_l = voice.current_left_gain;
            let start_r = voice.current_right_gain;
            let delta_l = (voice.target_left_gain - start_l) * inv_frames;
            let delta_r = (voice.target_right_gain - start_r) * inv_frames;

            // Optimization: skip audible mixing if voice is completely inaudible on both ends,
            // while still advancing its playback cursor cleanly.
            let silent = start_l.abs() < 1e-6
                && start_r.abs() < 1e-6
                && voice.target_left_gain.abs() < 1e-6
                && voice.target_right_gain.abs() < 1e-6;

            if silent {
                voice.frame_cursor += step * out_frames as f64;
                if voice.frame_cursor >= src_frames as f64 {
                    if voice.looping {
                        voice.frame_cursor %= src_frames as f64;
                    } else {
                        finished.push(id);
                    }
                }
                voice.current_left_gain = voice.target_left_gain;
                voice.current_right_gain = voice.target_right_gain;
                continue;
            }

            let spatial_non_spatial = !voice.emitter.spatialized && voice.clip.channels >= 2;
            for frame_idx in 0..out_frames {
                if voice.frame_cursor >= src_frames as f64 {
                    if voice.looping {
                        voice.frame_cursor %= src_frames as f64;
                    } else {
                        finished.push(id);
                        break;
                    }
                }

                let gl = start_l + delta_l * frame_idx as f32;
                let gr = start_r + delta_r * frame_idx as f32;

                let (sl, sr) = if spatial_non_spatial {
                    let s = voice.clip.sample_stereo_at(voice.frame_cursor);
                    (s[0], s[1])
                } else {
                    let m = voice.clip.sample_mono_at(voice.frame_cursor);
                    (m, m)
                };

                let base = frame_idx * 2;
                out_stereo[base] += finite_sample(sl) * finite_sample(gl);
                out_stereo[base + 1] += finite_sample(sr) * finite_sample(gr);

                voice.frame_cursor += step;
            }

            voice.current_left_gain = voice.target_left_gain;
            voice.current_right_gain = voice.target_right_gain;
        }

        for id in finished {
            self.voices.remove(&id);
        }

        // Smooth soft-knee master limiter to prevent harsh clipping when simultaneous shots/thunder fire
        for sample in out_stereo.iter_mut() {
            if sample.abs() > 0.9 {
                *sample = sample.tanh();
            }
        }

        self.total_frames_mixed = self.total_frames_mixed.saturating_add(out_frames as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mixer_spatial_panning_resampling_and_oneshot_retirement() {
        let mut mixer = SpatialAudioMixer::new(48_000);
        mixer.listener = AudioListener::from_yaw_pitch([0.0, 1.65, 0.0], 0.0, 0.0, [0.0; 3]);

        // 24 kHz sine wave (0.01s = 240 frames) placed to the right (+X)
        let samples: Vec<f32> = (0..240).map(|i| (i as f32 * 0.1).sin()).collect();
        let clip = Arc::new(SoundClip {
            name: "test_tone".to_string(),
            sample_rate: 24_000,
            channels: 1,
            samples,
            xray_params: OggXRayParams::default(),
        });

        let id = mixer.play(
            clip,
            AudioCategory::Sfx,
            AudioEmitter3D {
                position: [3.0, 1.65, 0.0],
                min_dist: 1.0,
                max_dist: 20.0,
                ..Default::default()
            },
            false,
        );
        assert_eq!(mixer.active_voice_count(), 1);

        // First 240 output frames at 48 kHz = 0.005s = half the clip
        let mut buf = vec![0.0f32; 240 * 2];
        mixer.mix_frames(&mut buf);
        assert_eq!(mixer.active_voice_count(), 1);

        let energy_l: f32 = buf.iter().step_by(2).map(|x| x * x).sum();
        let energy_r: f32 = buf.iter().skip(1).step_by(2).map(|x| x * x).sum();
        assert!(energy_r > 0.1);
        assert!(energy_r > energy_l * 10.0, "right channel should dominate");

        // Mix remaining > 0.005s -> one-shot completes cleanly
        let mut buf2 = vec![0.0f32; 400 * 2];
        mixer.mix_frames(&mut buf2);
        assert_eq!(mixer.active_voice_count(), 0);
        assert!(mixer.get_voice(id).is_none());
    }
}

#[cfg(test)]
mod robustness_tests {
    use super::*;

    #[test]
    fn non_finite_volume_and_pcm_never_poison_output() {
        let mut mixer = SpatialAudioMixer::new(48_000);
        mixer.set_category_volume(AudioCategory::Sfx, f32::NAN);
        mixer.master_volume = f32::INFINITY;
        let clip = Arc::new(SoundClip {
            name: "invalid_samples".into(),
            sample_rate: 0,
            channels: 1,
            samples: vec![f32::NAN, f32::INFINITY, 0.5],
            xray_params: OggXRayParams::default(),
        });
        mixer.play(clip, AudioCategory::Sfx, AudioEmitter3D::default(), false);
        let mut output = [0.0; 6];
        mixer.mix_frames(&mut output);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(output.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn voice_id_exhaustion_does_not_wrap_or_reuse_ids() {
        let mut mixer = SpatialAudioMixer::new(48_000);
        mixer.next_voice_id = u64::MAX;
        let clip = Arc::new(SoundClip {
            name: "id_test".into(),
            sample_rate: 48_000,
            channels: 1,
            samples: vec![0.0],
            xray_params: OggXRayParams::default(),
        });
        let last = mixer.play(
            clip.clone(),
            AudioCategory::Sfx,
            AudioEmitter3D::default(),
            false,
        );
        assert_eq!(last, VoiceId(u64::MAX));
        assert_eq!(
            mixer.play(clip, AudioCategory::Sfx, AudioEmitter3D::default(), false),
            VoiceId(0)
        );
        assert_eq!(mixer.active_voice_count(), 1);
    }
}

#[cfg(test)]
mod multichannel_downmix_tests {
    use super::*;

    fn clip(channels: u8, samples: Vec<f32>) -> SoundClip {
        SoundClip {
            name: "multichannel".into(),
            sample_rate: 48_000,
            channels,
            samples,
            xray_params: OggXRayParams::default(),
        }
    }

    #[test]
    fn center_channel_is_mixed_into_both_stereo_outputs() {
        let sound = clip(3, vec![0.0, 1.0, 0.0]);
        let [left, right] = sound.sample_stereo_at(0.0);
        assert!(left > 0.7 && right > 0.7);
        assert!((sound.sample_mono_at(0.0) - left).abs() < 1e-6);
    }

    #[test]
    fn surround_and_lfe_channels_are_not_discarded() {
        let sound = clip(6, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        let [left, right] = sound.sample_stereo_at(0.0);
        assert!(left > 1.0 && right > 1.0);
    }
}
