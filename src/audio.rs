/// Zero-dependency procedural 8-bit chiptune PCM synthesizer (11025 Hz, 8-bit mono unsigned).
/// Embedded directly into compiled Win32 GUI executables so ZERO external .wav files are needed!

pub const SAMPLE_RATE: u32 = 11025;
pub const NUM_SFX: usize = 13;

pub const SFX_JUMP: usize = 0;
pub const SFX_GEM_FIRE: usize = 1;
pub const SFX_GEM_WATER: usize = 2;
pub const SFX_BUTTON: usize = 3;
pub const SFX_LEVER: usize = 4;
pub const SFX_DEATH: usize = 5;
pub const SFX_CLEAR: usize = 6;
pub const SFX_VICTORY: usize = 7;
pub const SFX_HOVER: usize = 8;
pub const SFX_CLICK: usize = 9;
pub const SFX_STEP: usize = 10;
pub const SFX_SPLASH: usize = 11;
pub const SFX_LAND: usize = 12;

pub struct AudioBank {
    pub sfx: Vec<Vec<u8>>,
    pub bgm: Vec<u8>,
}

fn lcg(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    ((*state >> 16) & 0x7FFF) as f32 / 16383.5 - 1.0
}

fn square(phase: f32, duty: f32) -> f32 {
    if (phase % 1.0) < duty { 1.0 } else { -1.0 }
}

fn triangle(phase: f32) -> f32 {
    let p = phase % 1.0;
    if p < 0.25 {
        p * 4.0
    } else if p < 0.75 {
        2.0 - p * 4.0
    } else {
        p * 4.0 - 4.0
    }
}

fn to_u8(sample: f32) -> u8 {
    let clamped = sample.clamp(-1.0, 1.0);
    (128.0 + clamped * 110.0) as u8
}

fn synth_sweep(dur_ms: u32, f0: f32, f1: f32, vol: f32, duty: f32, noise_mix: f32) -> Vec<u8> {
    let n = ((SAMPLE_RATE as u64 * dur_ms as u64) / 1000) as usize;
    let mut out = Vec::with_capacity(n);
    let mut ph = 0.0f32;
    let mut rng = 0x1234_5678u32;
    for i in 0..n {
        let t = i as f32 / n.max(1) as f32;
        let freq = f0 + (f1 - f0) * t;
        ph += freq / SAMPLE_RATE as f32;
        let env = (1.0 - t).powf(0.85) * vol;
        let tone = square(ph, duty) * (1.0 - noise_mix) + lcg(&mut rng) * noise_mix;
        out.push(to_u8(tone * env));
    }
    out
}

fn synth_notes(notes: &[(f32, u32)], vol: f32, duty: f32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut ph = 0.0f32;
    for &(freq, dur_ms) in notes {
        let n = ((SAMPLE_RATE as u64 * dur_ms as u64) / 1000) as usize;
        for i in 0..n {
            let t = i as f32 / n.max(1) as f32;
            let env = (1.0 - t * 0.7) * vol;
            if freq > 0.0 {
                ph += freq / SAMPLE_RATE as f32;
                out.push(to_u8(square(ph, duty) * env));
            } else {
                out.push(128);
            }
        }
    }
    out
}

fn synth_bgm() -> Vec<u8> {
    // Charming retro 8-bit temple loop (32 eighth-notes @ 150ms = 4.8s seamless loop!)
    const STEP_MS: u32 = 150;
    const STEP_N: usize = ((SAMPLE_RATE as u64 * STEP_MS as u64) / 1000) as usize;
    // A minor / Dorian dungeon melody (square 25% duty)
    let mel: [f32; 32] = [
        440.0, 0.0, 523.25, 587.33, 659.25, 0.0, 587.33, 523.25,
        493.88, 0.0, 440.0, 392.0, 440.0, 0.0, 0.0, 392.0,
        440.0, 0.0, 523.25, 659.25, 783.99, 0.0, 659.25, 587.33,
        523.25, 587.33, 659.25, 523.25, 493.88, 0.0, 440.0, 0.0,
    ];
    // Warm triangle bassline
    let bass: [f32; 32] = [
        110.0, 110.0, 110.0, 110.0, 130.81, 130.81, 146.83, 146.83,
        123.47, 123.47, 110.0, 110.0, 98.0, 98.0, 110.0, 98.0,
        110.0, 110.0, 130.81, 130.81, 164.81, 164.81, 146.83, 146.83,
        130.81, 146.83, 164.81, 130.81, 123.47, 123.47, 110.0, 110.0,
    ];
    let mut out = Vec::with_capacity(STEP_N * 32);
    let mut mph = 0.0f32;
    let mut bph = 0.0f32;
    for s in 0..32 {
        let mf = mel[s];
        let bf = bass[s];
        for i in 0..STEP_N {
            let t = i as f32 / STEP_N as f32;
            let menv = if mf > 0.0 { (1.0 - t * 0.65).max(0.15) * 0.14 } else { 0.0 };
            let benv = (1.0 - t * 0.45) * 0.16;
            if mf > 0.0 {
                mph += mf / SAMPLE_RATE as f32;
            }
            bph += bf / SAMPLE_RATE as f32;
            let sig = if mf > 0.0 { square(mph, 0.25) * menv } else { 0.0 } + triangle(bph) * benv;
            out.push(to_u8(sig));
        }
    }
    out
}

pub fn build_audio_bank() -> AudioBank {
    let mut sfx = vec![Vec::new(); NUM_SFX];
    sfx[SFX_JUMP] = synth_sweep(115, 250.0, 660.0, 0.34, 0.25, 0.0);
    sfx[SFX_GEM_FIRE] = synth_notes(&[(523.25, 42), (659.25, 42), (783.99, 45), (1046.5, 65)], 0.34, 0.25);
    sfx[SFX_GEM_WATER] = synth_notes(&[(587.33, 45), (739.99, 45), (880.0, 48), (1174.66, 70)], 0.32, 0.5);
    sfx[SFX_BUTTON] = synth_sweep(60, 220.0, 460.0, 0.32, 0.5, 0.12);
    sfx[SFX_LEVER] = synth_notes(&[(190.0, 38), (370.0, 42), (260.0, 36)], 0.34, 0.5);
    sfx[SFX_DEATH] = synth_sweep(300, 360.0, 75.0, 0.40, 0.5, 0.35);
    sfx[SFX_CLEAR] = synth_notes(
        &[(523.25, 80), (659.25, 80), (783.99, 90), (1046.5, 190)],
        0.36,
        0.25,
    );
    sfx[SFX_VICTORY] = synth_notes(
        &[
            (523.25, 90), (659.25, 90), (783.99, 90), (1046.5, 120),
            (783.99, 80), (1046.5, 90), (1318.5, 260),
        ],
        0.38,
        0.25,
    );
    sfx[SFX_HOVER] = synth_sweep(26, 760.0, 920.0, 0.18, 0.25, 0.0);
    sfx[SFX_CLICK] = synth_sweep(42, 540.0, 300.0, 0.28, 0.5, 0.08);
    sfx[SFX_STEP] = synth_sweep(24, 180.0, 110.0, 0.14, 0.5, 0.72);
    sfx[SFX_SPLASH] = synth_sweep(82, 420.0, 160.0, 0.18, 0.5, 0.85);
    sfx[SFX_LAND] = synth_sweep(40, 140.0, 68.0, 0.24, 0.5, 0.35);

    AudioBank { sfx, bgm: synth_bgm() }
}
