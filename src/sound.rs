use std::f32::consts::PI;
use std::sync::OnceLock;

#[cfg(target_os = "windows")]
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

use crate::pet::{PetCoat, PetSpecies};

static MEOW_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static WOOF_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static LAOWU_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static PURR_WAV: OnceLock<Vec<u8>> = OnceLock::new();

fn encode_wav_16bit_mono(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // Mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // ByteRate
    buf.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign
    buf.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

fn synth_meow() -> Vec<u8> {
    let sr = 22050u32;
    let dur = 0.28f32;
    let n = (sr as f32 * dur) as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let u = i as f32 / n as f32;
        // Soft melodic cat pitch contour: rise then gentle fall
        let freq = if u < 0.35 {
            620.0 + (u / 0.35) * 290.0
        } else {
            910.0 - ((u - 0.35) / 0.65) * 390.0
        };
        phase += 2.0 * PI * freq / sr as f32;
        let env = (u / 0.12).min(1.0) * ((1.0 - u) / 0.25).min(1.0);
        let sig = 0.65 * phase.sin() + 0.25 * (2.0 * phase).sin() + 0.10 * (3.0 * phase).sin();
        out.push((sig * env * 0.28 * i16::MAX as f32) as i16);
    }
    encode_wav_16bit_mono(&out, sr)
}

fn synth_woof() -> Vec<u8> {
    let sr = 22050u32;
    let dur = 0.20f32;
    let n = (sr as f32 * dur) as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let u = i as f32 / n as f32;
        // Warm puppy yip/bark: punchy quick pitch drop
        let freq = 460.0 * (-u * 2.1).exp() + 185.0;
        phase += 2.0 * PI * freq / sr as f32;
        let env = (u / 0.08).min(1.0) * ((1.0 - u) / 0.45).min(1.0).powf(1.3);
        let sig = 0.72 * phase.sin() + 0.22 * (2.0 * phase).sin() + 0.06 * (3.0 * phase).sin();
        out.push((sig * env * 0.30 * i16::MAX as f32) as i16);
    }
    encode_wav_16bit_mono(&out, sr)
}

fn synth_laowu() -> Vec<u8> {
    // Playful deadpan two-syllable low meow contour ("老——吴——" meme cadence!)
    let sr = 22050u32;
    let dur = 0.42f32;
    let n = (sr as f32 * dur) as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let u = i as f32 / n as f32;
        let (freq, env) = if u < 0.44 {
            // First syllable: dipping low tone ("老")
            let k = u / 0.44;
            let f = 330.0 - 95.0 * (k * PI).sin();
            let e = (k / 0.14).min(1.0) * ((1.0 - k) / 0.18).min(1.0);
            (f, e)
        } else if u < 0.52 {
            (250.0, 0.08)
        } else {
            // Second syllable: rising nasal "吴~"
            let k = (u - 0.52) / 0.48;
            let f = 260.0 + 135.0 * k;
            let e = (k / 0.15).min(1.0) * ((1.0 - k) / 0.25).min(1.0);
            (f, e)
        };
        phase += 2.0 * PI * freq / sr as f32;
        let sig = 0.58 * phase.sin() + 0.28 * (2.0 * phase).sin() + 0.14 * (3.0 * phase).sin();
        out.push((sig * env * 0.30 * i16::MAX as f32) as i16);
    }
    encode_wav_16bit_mono(&out, sr)
}

fn synth_purr() -> Vec<u8> {
    let sr = 22050u32;
    let dur = 0.22f32;
    let n = (sr as f32 * dur) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let u = i as f32 / n as f32;
        let env = (u / 0.18).min(1.0) * ((1.0 - u) / 0.28).min(1.0);
        let mod_amp = 0.5 + 0.5 * (2.0 * PI * 26.0 * t).sin();
        let sig = (2.0 * PI * 145.0 * t).sin() * mod_amp;
        out.push((sig * env * 0.18 * i16::MAX as f32) as i16);
    }
    encode_wav_16bit_mono(&out, sr)
}

fn play_static_wav(wav: &'static [u8]) {
    #[cfg(target_os = "windows")]
    unsafe {
        PlaySoundW(
            wav.as_ptr() as *const u16,
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac_app::play_wav_bytes(wav);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = wav;
    }
}

pub fn play_speak(coat: PetCoat, enabled: bool) {
    if !enabled {
        return;
    }
    let wav = if coat == PetCoat::LaoWuCat {
        LAOWU_WAV.get_or_init(synth_laowu)
    } else {
        match coat.species() {
            PetSpecies::Cat => MEOW_WAV.get_or_init(synth_meow),
            PetSpecies::Dog => WOOF_WAV.get_or_init(synth_woof),
        }
    };
    play_static_wav(wav);
}

pub fn play_happy(enabled: bool) {
    if !enabled {
        return;
    }
    let wav = PURR_WAV.get_or_init(synth_purr);
    play_static_wav(wav);
}
