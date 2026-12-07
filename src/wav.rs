//! Generate a real, valid PCM16 WAV (sine) so the built-in Demo source can actually PLAY and be
//! DOWNLOADED/cached offline — no external audio asset, no network. Honest: a synthesized tone,
//! NOT copyrighted music. Local files & real providers supply real audio.

pub fn sine_wav(freq_hz: f64, seconds: f32, sample_rate: u32) -> Vec<u8> {
    let n = (seconds.max(0.05) * sample_rate as f32) as usize;
    let data_len = (n * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVE");
    v.extend_from_slice(b"fmt ");
    v.extend_from_slice(&16u32.to_le_bytes());      // PCM chunk size
    v.extend_from_slice(&1u16.to_le_bytes());       // audio format = PCM
    v.extend_from_slice(&1u16.to_le_bytes());       // channels = 1
    v.extend_from_slice(&sample_rate.to_le_bytes());
    v.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    v.extend_from_slice(&2u16.to_le_bytes());       // block align
    v.extend_from_slice(&16u16.to_le_bytes());      // bits per sample
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    let two_pi = std::f64::consts::PI * 2.0;
    for i in 0..n {
        let t = i as f64 / sample_rate as f64;
        // gentle fade to avoid clicks
        let fade = (i.min(n.saturating_sub(i)) as f64 / 800.0).clamp(0.0, 1.0);
        let s = (t * freq_hz * two_pi).sin() * 0.18 * fade;
        let val = (s * i16::MAX as f64) as i16;
        v.extend_from_slice(&val.to_le_bytes());
    }
    v
}

/// Deterministic pleasant tone per id (NOT a copyrighted recording).
pub fn demo_wav(seed: &str, seconds: f32) -> Vec<u8> {
    let mut h: u32 = 2166136261;
    for b in seed.bytes() { h ^= b as u32; h = h.wrapping_mul(16777619); }
    let freq = 220.0 + (h % 660) as f64; // 220..880 Hz
    sine_wav(freq, seconds, 44100)
}

/// High-quality variant: 24-bit STEREO PCM, triangular dither, normalized peak, smooth fades.
/// Honest: better rendering of OUR synthesized source; cannot add quality not in real source material.
pub fn sine_wav_hq(freq_hz: f64, seconds: f32, sample_rate: u32) -> Vec<u8> {
    let n = (seconds.max(0.05) * sample_rate as f32) as usize;
    let two_pi = std::f64::consts::PI * 2.0;
    // build float stereo
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    let mut peak = 0.0001f64;
    for i in 0..n {
        let t = i as f64 / sample_rate as f64;
        let fade = (i.min(n.saturating_sub(i)) as f64 / (sample_rate as f64 * 0.01).max(1.0)).clamp(0.0, 1.0);
        // gentle harmonics for warmth
        let s = ((t * freq_hz * two_pi).sin() * 0.9 + (t * freq_hz * 2.0 * two_pi).sin() * 0.06 + (t * freq_hz * 3.0 * two_pi).sin() * 0.03) * 0.18 * fade;
        left.push(s); right.push(s);
        peak = peak.max(s.abs());
    }
    let norm = if peak > 0.0001 { 0.891 / peak } else { 1.0 }; // -1 dBFS peak normalize
    let channels = 2u16; let bits = 24u16; let block = channels * bits / 8; // 6
    let data_len = (n as u32) * block as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF"); v.extend_from_slice(&(36 + data_len).to_le_bytes()); v.extend_from_slice(b"WAVE");
    v.extend_from_slice(b"fmt "); v.extend_from_slice(&16u32.to_le_bytes()); v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes()); v.extend_from_slice(&sample_rate.to_le_bytes());
    v.extend_from_slice(&(sample_rate * block as u32).to_le_bytes()); v.extend_from_slice(&block.to_le_bytes()); v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data"); v.extend_from_slice(&data_len.to_le_bytes());
    // deterministic dither (xorshift)
    let mut rng: u32 = 0x9E3779B9;
    let mut dither = || { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; rng as f64 / u32::MAX as f64 - 0.5 };
    let scale = 8_388_607.0; // 2^23-1
    for i in 0..n {
        for ch in [left[i], right[i]] {
            let d = ch * norm * scale + dither() + dither(); // triangular dither
            let val = d.round().clamp(-8_388_608.0, 8_388_607.0) as i32;
            let b = val.to_le_bytes();
            v.push(b[0]); v.push(b[1]); v.push(b[2]); // 24-bit LE
        }
    }
    v
}

/// HQ demo tone.
pub fn demo_wav_hq(seed: &str, seconds: f32) -> Vec<u8> {
    let mut h: u32 = 2166136261;
    for b in seed.bytes() { h ^= b as u32; h = h.wrapping_mul(16777619); }
    let freq = 220.0 + (h % 660) as f64;
    sine_wav_hq(freq, seconds, 48000)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_wav_header_and_len() {
        let w = sine_wav(440.0, 0.5, 44100);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(&w[36..40], b"data");
        let data_len = u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize;
        assert_eq!(w.len(), 44 + data_len);
        assert!(w.len() > 44 + 1000);
    }
    #[test]
    fn demo_wav_deterministic() {
        assert_eq!(demo_wav("x", 0.2), demo_wav("x", 0.2));
    }
}

#[cfg(test)]
mod hq_tests {
    use super::*;
    #[test]
    fn hq_24bit_stereo() {
        let w = sine_wav_hq(440.0, 0.2, 48000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes([w[22], w[23]]), 2);
        assert_eq!(u16::from_le_bytes([w[34], w[35]]), 24);
        let data_len = u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize;
        assert_eq!(w.len(), 44 + data_len);
    }
}
