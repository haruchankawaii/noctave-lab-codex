//! Pure-Rust standard lossless FLAC encoder (24-bit mono and stereo PCM).
//!
//! Emits spec-compliant native FLAC streams (`fLaC` marker, `STREAMINFO` with
//! MD5 digest, constant / fixed-LPC + partitioned-Rice2 / verbatim subframes,
//! stereo mid-side evaluation, CRC-8 frame headers, and CRC-16 frame footers).

use std::io::Write;
use std::path::Path;

const BLOCK_SIZE: usize = 4096;
const MIN_BLOCK_SIZE: usize = 16;
const MAX_RICE_ORDER: u32 = 6;
const MIN_I24: i32 = -(1 << 23);
const MAX_I24: i32 = (1 << 23) - 1;

/// Quantizes normalized float audio (`-1.0..=1.0`) into signed 24-bit PCM samples.
#[inline]
pub fn float_to_i24(sample: f32) -> i32 {
    if !sample.is_finite() {
        return 0;
    }
    let clamped = f64::from(sample.clamp(-1.0, 1.0));
    let scaled = if clamped >= 0.0 {
        (clamped * f64::from(MAX_I24)).round()
    } else {
        (clamped * 8_388_608.0).round()
    };
    (scaled as i64).clamp(i64::from(MIN_I24), i64::from(MAX_I24)) as i32
}

/// Encodes interleaved normalized float samples (`channels == 1 || channels == 2`)
/// into a standard 24-bit lossless `.flac` file at `destination`.
pub fn encode_flac_24(
    destination: &Path,
    sample_rate: u32,
    channels: u16,
    interleaved: &[f32],
) -> Result<(), String> {
    if channels != 1 && channels != 2 {
        return Err("FLAC encoder supports mono or stereo audio only".into());
    }
    let ch = usize::from(channels);
    if !interleaved.len().is_multiple_of(ch) {
        return Err("Interleaved audio length is not divisible by channel count".into());
    }
    let frames = interleaved.len() / ch;
    let mut planar = vec![Vec::with_capacity(frames); ch];
    for frame in interleaved.chunks_exact(ch) {
        for (c, sample) in frame.iter().enumerate() {
            planar[c].push(float_to_i24(*sample));
        }
    }
    encode_flac_24_pcm(destination, sample_rate, &planar)
}

/// Encodes signed 24-bit planar PCM channels (`1` or `2` channels) into `.flac`.
pub fn encode_flac_24_pcm(
    destination: &Path,
    sample_rate: u32,
    channels: &[Vec<i32>],
) -> Result<(), String> {
    if channels.is_empty() || channels.len() > 2 {
        return Err("FLAC encoder requires 1 or 2 channels".into());
    }
    if !(1..=655_350).contains(&sample_rate) {
        return Err("FLAC sample rate must be between 1 and 655350 Hz".into());
    }
    let total_frames = channels[0].len();
    if channels.iter().any(|ch| ch.len() != total_frames) {
        return Err("FLAC channel lengths do not match".into());
    }
    if (total_frames as u64) >= (1_u64 << 36) {
        return Err("Audio exceeds 36-bit FLAC sample count limit".into());
    }
    for ch in channels {
        if let Some(&bad) = ch.iter().find(|&&s| !(MIN_I24..=MAX_I24).contains(&s)) {
            return Err(format!("Sample {bad} exceeds signed 24-bit FLAC range"));
        }
    }

    let mut md5 = Md5::new();
    let mut pcm_bytes = [0_u8; 6];
    let n_ch = channels.len();
    for frame_idx in 0..total_frames {
        for (c, ch) in channels.iter().enumerate() {
            let le = ch[frame_idx].to_le_bytes();
            pcm_bytes[c * 3] = le[0];
            pcm_bytes[c * 3 + 1] = le[1];
            pcm_bytes[c * 3 + 2] = le[2];
        }
        md5.update(&pcm_bytes[..n_ch * 3]);
    }
    let md5_digest = md5.finalize();

    let mut min_frame_size = u32::MAX;
    let mut max_frame_size = 0_u32;
    let mut encoded_frames = Vec::new();
    let mut offset = 0;
    let mut frame_number = 0_u64;
    while offset < total_frames {
        let len = (total_frames - offset).min(BLOCK_SIZE);
        let frame_bytes = encode_frame(sample_rate, channels, offset, len, frame_number)?;
        let size = frame_bytes.len() as u32;
        min_frame_size = min_frame_size.min(size);
        max_frame_size = max_frame_size.max(size);
        encoded_frames.extend_from_slice(&frame_bytes);
        offset += len;
        frame_number += 1;
    }
    if total_frames == 0 {
        min_frame_size = 0;
        max_frame_size = 0;
    }

    let min_blk = if total_frames > BLOCK_SIZE {
        BLOCK_SIZE as u16
    } else {
        total_frames.clamp(MIN_BLOCK_SIZE, BLOCK_SIZE) as u16
    };
    let max_blk = if total_frames > BLOCK_SIZE {
        BLOCK_SIZE as u16
    } else {
        min_blk
    };

    let mut out = Vec::with_capacity(42 + encoded_frames.len());
    out.extend_from_slice(b"fLaC");
    // Last metadata block (bit 7 = 1), type 0 = STREAMINFO, length = 34.
    out.extend_from_slice(&[0x80, 0x00, 0x00, 0x22]);
    out.extend_from_slice(&min_blk.to_be_bytes());
    out.extend_from_slice(&max_blk.to_be_bytes());
    let min_fs = min_frame_size.to_be_bytes();
    out.extend_from_slice(&min_fs[1..4]);
    let max_fs = max_frame_size.to_be_bytes();
    out.extend_from_slice(&max_fs[1..4]);

    let total_u64 = total_frames as u64;
    let packed = ((u64::from(sample_rate) & 0xFFFFF) << 44)
        | (((channels.len() as u64 - 1) & 0x7) << 41)
        | ((23_u64 & 0x1F) << 36)
        | (total_u64 & ((1_u64 << 36) - 1));
    out.extend_from_slice(&packed.to_be_bytes());
    out.extend_from_slice(&md5_digest);
    out.extend_from_slice(&encoded_frames);

    let file = std::fs::File::create(destination).map_err(|e| e.to_string())?;
    let mut writer = std::io::BufWriter::new(file);
    writer.write_all(&out).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())
}

fn encode_frame(
    sample_rate: u32,
    channels: &[Vec<i32>],
    offset: usize,
    len: usize,
    frame_number: u64,
) -> Result<Vec<u8>, String> {
    if channels.len() == 1 {
        let sub = encode_subframe(&channels[0][offset..offset + len], 24);
        return Ok(assemble_frame(sample_rate, 0, len, frame_number, &[sub]));
    }

    let left = &channels[0][offset..offset + len];
    let right = &channels[1][offset..offset + len];
    let indep_l = encode_subframe(left, 24);
    let indep_r = encode_subframe(right, 24);

    let mut mid = Vec::with_capacity(len);
    let mut side = Vec::with_capacity(len);
    for i in 0..len {
        let l = left[i];
        let r = right[i];
        mid.push((l + r) >> 1);
        side.push(l - r);
    }
    let ms_mid = encode_subframe(&mid, 24);
    let ms_side = encode_subframe(&side, 25);

    if ms_mid.bit_len() + ms_side.bit_len() < indep_l.bit_len() + indep_r.bit_len() {
        Ok(assemble_frame(sample_rate, 10, len, frame_number, &[ms_mid, ms_side]))
    } else {
        Ok(assemble_frame(
            sample_rate,
            1,
            len,
            frame_number,
            &[indep_l, indep_r],
        ))
    }
}

fn assemble_frame(
    sample_rate: u32,
    channel_assign: u8,
    len: usize,
    frame_number: u64,
    subframes: &[BitWriter],
) -> Vec<u8> {
    let mut bw = BitWriter::new();
    // 14-bit sync 0b11111111111110 + 0 reserved + 0 fixed blocking strategy.
    bw.write_bits(0xFFF8, 16);

    let blk_code: u8 = match len {
        192 => 1,
        576 => 2,
        1152 => 3,
        2304 => 4,
        4608 => 5,
        256 => 8,
        512 => 9,
        1024 => 10,
        2048 => 11,
        4096 => 12,
        1..=256 => 6,
        _ => 7,
    };
    let sr_code: u8 = match sample_rate {
        88_200 => 1,
        176_400 => 2,
        192_000 => 3,
        8_000 => 4,
        16_000 => 5,
        22_050 => 6,
        24_000 => 7,
        32_000 => 8,
        44_100 => 9,
        48_000 => 10,
        96_000 => 11,
        _ => 0,
    };
    bw.write_bits(u64::from(blk_code), 4);
    bw.write_bits(u64::from(sr_code), 4);
    bw.write_bits(u64::from(channel_assign), 4);
    // 3-bit sample size 0b110 = 24-bit, 1-bit reserved = 0.
    bw.write_bits(0b1100, 4);

    write_utf8_u64(&mut bw, frame_number);
    if blk_code == 6 {
        bw.write_bits((len - 1) as u64, 8);
    } else if blk_code == 7 {
        bw.write_bits((len - 1) as u64, 16);
    }
    let crc8 = crc8_flac(bw.as_aligned_bytes());
    bw.write_bits(u64::from(crc8), 8);

    for sub in subframes {
        bw.append_bits(sub);
    }
    bw.pad_to_byte();
    let crc16 = crc16_flac(bw.as_aligned_bytes());
    bw.write_bits(u64::from(crc16), 16);
    bw.into_bytes()
}

fn encode_subframe(samples: &[i32], bps: u8) -> BitWriter {
    let n = samples.len();
    if samples.iter().all(|&s| s == samples[0]) {
        let mut bw = BitWriter::new();
        // Zero pad (1), type CONSTANT 000000 (6), no wasted bits (1).
        bw.write_bits(0, 8);
        bw.write_signed_bits(i64::from(samples[0]), bps);
        return bw;
    }

    let verbatim_bits = 8 + n * usize::from(bps);
    let mut best_fixed: Option<FixedChoice> = None;

    let mut residuals = Vec::with_capacity(n);
    for order in 0..=4_usize {
        if order >= n {
            break;
        }
        residuals.clear();
        for i in order..n {
            let r = match order {
                0 => i64::from(samples[i]),
                1 => i64::from(samples[i]) - i64::from(samples[i - 1]),
                2 => {
                    i64::from(samples[i]) - 2 * i64::from(samples[i - 1])
                        + i64::from(samples[i - 2])
                }
                3 => {
                    i64::from(samples[i]) - 3 * i64::from(samples[i - 1])
                        + 3 * i64::from(samples[i - 2])
                        - i64::from(samples[i - 3])
                }
                _ => {
                    i64::from(samples[i]) - 4 * i64::from(samples[i - 1])
                        + 6 * i64::from(samples[i - 2])
                        - 4 * i64::from(samples[i - 3])
                        + i64::from(samples[i - 4])
                }
            };
            residuals.push(r);
        }
        if let Some(choice) = best_rice_partitioning(n, order, &residuals, bps)
            && best_fixed
                .as_ref()
                .is_none_or(|prev| choice.total_bits < prev.total_bits)
        {
            best_fixed = Some(choice);
        }
    }

    if let Some(fixed) = best_fixed
        && fixed.total_bits < verbatim_bits
    {
        return write_fixed_subframe(samples, bps, &fixed);
    }

    let mut bw = BitWriter::with_capacity_bytes(verbatim_bits.div_ceil(8) + 2);
    // Zero pad (1), type VERBATIM 000001 (6), no wasted bits (1).
    bw.write_bits(0b0000_0010, 8);
    for &sample in samples {
        bw.write_signed_bits(i64::from(sample), bps);
    }
    bw
}

struct FixedChoice {
    order: usize,
    rice_order: u32,
    use_rice2: bool,
    params: Vec<u8>,
    residuals: Vec<u64>,
    total_bits: usize,
}

fn zigzag(r: i64) -> u64 {
    if r >= 0 {
        (r as u64) << 1
    } else {
        ((-r as u64) << 1) - 1
    }
}

fn best_rice_partitioning(
    block_size: usize,
    predictor_order: usize,
    residuals: &[i64],
    bps: u8,
) -> Option<FixedChoice> {
    let unsigned: Vec<u64> = residuals.iter().copied().map(zigzag).collect();
    let mut best: Option<FixedChoice> = None;

    for rice_order in 0..=MAX_RICE_ORDER {
        let num_parts = 1_usize << rice_order;
        if !block_size.is_multiple_of(num_parts) {
            continue;
        }
        let part_samples = block_size / num_parts;
        if part_samples <= predictor_order {
            continue;
        }

        let mut params = Vec::with_capacity(num_parts);
        let mut max_k = 0_u8;
        let mut residual_bits = 2 + 4; // coding method + partition order
        let mut cursor = 0_usize;
        let mut valid = true;

        for part in 0..num_parts {
            let count = if part == 0 {
                part_samples - predictor_order
            } else {
                part_samples
            };
            let slice = &unsigned[cursor..cursor + count];
            cursor += count;

            let max_u = slice.iter().copied().max().unwrap_or(0);
            let min_k = if max_u > 4096 {
                let min_shift = (64 - (max_u / 4096).leading_zeros()) as u8;
                min_shift.min(30)
            } else {
                0
            };
            if (max_u >> 30) > 4096 {
                valid = false;
                break;
            }
            let sum: u128 = slice.iter().map(|&u| u128::from(u)).sum();
            let mean = (sum / (count as u128).max(1)) as u64;
            let est_k = (64 - mean.max(1).leading_zeros()).saturating_sub(1) as u8;
            let lo_k = est_k.saturating_sub(2).max(min_k);
            let hi_k = (est_k + 3).max(min_k).min(30);

            let mut best_k = lo_k;
            let mut best_part_bits = usize::MAX;
            for k in lo_k..=hi_k {
                let mut bits = 0_usize;
                for &u in slice {
                    bits += ((u >> k) as usize) + 1 + usize::from(k);
                }
                if bits < best_part_bits {
                    best_part_bits = bits;
                    best_k = k;
                }
            }
            max_k = max_k.max(best_k);
            params.push(best_k);
            residual_bits += best_part_bits;
        }

        if !valid {
            continue;
        }
        let use_rice2 = max_k >= 15;
        let param_bits = if use_rice2 { 5 } else { 4 };
        let header_bits = 8 + predictor_order * usize::from(bps);
        let total_bits = header_bits + residual_bits + num_parts * param_bits;
        if best.as_ref().is_none_or(|b| total_bits < b.total_bits) {
            best = Some(FixedChoice {
                order: predictor_order,
                rice_order,
                use_rice2,
                params,
                residuals: unsigned.clone(),
                total_bits,
            });
        }
    }
    best
}

fn write_fixed_subframe(samples: &[i32], bps: u8, choice: &FixedChoice) -> BitWriter {
    let mut bw = BitWriter::with_capacity_bytes(choice.total_bits.div_ceil(8) + 2);
    let sub_type = 8_u64 + choice.order as u64;
    // Zero pad (1), 6-bit FIXED type (8..=12), no wasted bits (1).
    bw.write_bits(sub_type << 1, 8);
    for &warmup in &samples[..choice.order] {
        bw.write_signed_bits(i64::from(warmup), bps);
    }
    bw.write_bits(u64::from(choice.use_rice2), 2);
    bw.write_bits(u64::from(choice.rice_order), 4);

    let num_parts = choice.params.len();
    let part_samples = samples.len() / num_parts;
    let param_bits = if choice.use_rice2 { 5 } else { 4 };
    let mut cursor = 0_usize;
    for (part, &k) in choice.params.iter().enumerate() {
        bw.write_bits(u64::from(k), param_bits);
        let count = if part == 0 {
            part_samples - choice.order
        } else {
            part_samples
        };
        for &u in &choice.residuals[cursor..cursor + count] {
            let q = u >> k;
            let r = u & ((1_u64 << k) - 1);
            bw.write_unary(q as usize);
            if k > 0 {
                bw.write_bits(r, k);
            }
        }
        cursor += count;
    }
    bw
}

fn write_utf8_u64(bw: &mut BitWriter, value: u64) {
    if value < 0x80 {
        bw.write_bits(value, 8);
        return;
    }
    let total_bytes = if value < (1 << 11) {
        2
    } else if value < (1 << 16) {
        3
    } else if value < (1 << 21) {
        4
    } else if value < (1 << 26) {
        5
    } else if value < (1 << 31) {
        6
    } else {
        7
    };
    let top_bits = 7 - total_bytes;
    let prefix = ((0xFF_u64) << (8 - total_bytes)) & 0xFF;
    let shift = 6 * (total_bytes - 1);
    bw.write_bits(prefix | ((value >> shift) & ((1 << top_bits) - 1)), 8);
    for b in (0..total_bytes - 1).rev() {
        bw.write_bits(0x80 | ((value >> (6 * b)) & 0x3F), 8);
    }
}

fn crc8_flac(data: &[u8]) -> u8 {
    let mut crc = 0_u8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if (crc & 0x80) != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn crc16_flac(data: &[u8]) -> u16 {
    let mut crc = 0_u16;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if (crc & 0x8000) != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

struct BitWriter {
    bytes: Vec<u8>,
    bit_pos: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            bit_pos: 0,
        }
    }

    fn with_capacity_bytes(cap: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(cap),
            bit_pos: 0,
        }
    }

    fn bit_len(&self) -> usize {
        if self.bit_pos == 0 {
            self.bytes.len() * 8
        } else {
            (self.bytes.len() - 1) * 8 + usize::from(self.bit_pos)
        }
    }

    fn write_bits(&mut self, value: u64, mut bits: u8) {
        while bits > 0 {
            if self.bit_pos == 0 {
                self.bytes.push(0);
            }
            let avail = 8 - self.bit_pos;
            let take = bits.min(avail);
            let shifted = (value >> (bits - take)) & ((1_u64 << take) - 1);
            *self.bytes.last_mut().unwrap() |= (shifted as u8) << (avail - take);
            self.bit_pos += take;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
            }
            bits -= take;
        }
    }

    fn write_signed_bits(&mut self, value: i64, bits: u8) {
        let mask = if bits == 64 {
            u64::MAX
        } else {
            (1_u64 << bits) - 1
        };
        self.write_bits((value as u64) & mask, bits);
    }

    fn write_unary(&mut self, mut zeros: usize) {
        while zeros >= 32 {
            self.write_bits(0, 32);
            zeros -= 32;
        }
        if zeros > 0 {
            self.write_bits(0, zeros as u8);
        }
        self.write_bits(1, 1);
    }

    fn append_bits(&mut self, other: &Self) {
        if other.bytes.is_empty() {
            return;
        }
        let full = if other.bit_pos == 0 {
            other.bytes.len()
        } else {
            other.bytes.len() - 1
        };
        for &byte in &other.bytes[..full] {
            self.write_bits(u64::from(byte), 8);
        }
        if other.bit_pos > 0 {
            let last = *other.bytes.last().unwrap() >> (8 - other.bit_pos);
            self.write_bits(u64::from(last), other.bit_pos);
        }
    }

    fn pad_to_byte(&mut self) {
        self.bit_pos = 0;
    }

    fn as_aligned_bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Minimal RFC 1321 MD5 digest for FLAC STREAMINFO integrity verification.
struct Md5 {
    state: [u32; 4],
    count: u64,
    buffer: [u8; 64],
}

impl Md5 {
    fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            count: 0,
            buffer: [0; 64],
        }
    }

    fn update(&mut self, data: &[u8]) {
        let mut idx = (self.count % 64) as usize;
        self.count += data.len() as u64;
        let mut pos = 0;
        if idx > 0 {
            let need = (64 - idx).min(data.len());
            self.buffer[idx..idx + need].copy_from_slice(&data[..need]);
            pos += need;
            idx += need;
            if idx == 64 {
                let block = self.buffer;
                self.compress(&block);
            }
        }
        while pos + 64 <= data.len() {
            let mut block = [0_u8; 64];
            block.copy_from_slice(&data[pos..pos + 64]);
            self.compress(&block);
            pos += 64;
        }
        if pos < data.len() {
            let rem = data.len() - pos;
            self.buffer[..rem].copy_from_slice(&data[pos..]);
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        let bit_len = self.count.wrapping_mul(8);
        self.update(&[0x80]);
        while (self.count % 64) != 56 {
            self.update(&[0x00]);
        }
        self.update(&bit_len.to_le_bytes());
        let mut digest = [0_u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        digest
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const SHIFTS: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
            5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
            0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
            0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
            0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
            0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
            0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
            0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
            0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
            0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
            0xeb86d391,
        ];
        let mut m = [0_u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            b = b.wrapping_add(a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]).rotate_left(SHIFTS[i]));
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct BitReader<'a> {
        bytes: &'a [u8],
        byte_pos: usize,
        bit_pos: u8,
    }

    impl<'a> BitReader<'a> {
        fn new(bytes: &'a [u8]) -> Self {
            Self {
                bytes,
                byte_pos: 0,
                bit_pos: 0,
            }
        }

        fn read_bits(&mut self, mut count: u8) -> u64 {
            let mut acc = 0_u64;
            while count > 0 {
                assert!(self.byte_pos < self.bytes.len(), "unexpected EOF");
                let avail = 8 - self.bit_pos;
                let take = count.min(avail);
                let byte = self.bytes[self.byte_pos];
                let val = u16::from(byte >> (avail - take)) & ((1_u16 << take) - 1);
                acc = (acc << take) | u64::from(val);
                self.bit_pos += take;
                if self.bit_pos == 8 {
                    self.bit_pos = 0;
                    self.byte_pos += 1;
                }
                count -= take;
            }
            acc
        }

        fn read_signed_bits(&mut self, bits: u8) -> i64 {
            let raw = self.read_bits(bits);
            let sign_bit = 1_u64 << (bits - 1);
            if (raw & sign_bit) != 0 {
                (raw | !((1_u64 << bits) - 1)) as i64
            } else {
                raw as i64
            }
        }

        fn read_unary(&mut self) -> usize {
            let mut zeros = 0;
            while self.read_bits(1) == 0 {
                zeros += 1;
            }
            zeros
        }

        fn read_utf8_u64(&mut self) -> u64 {
            let b0 = self.read_bits(8) as u8;
            if (b0 & 0x80) == 0 {
                return u64::from(b0);
            }
            let ones = b0.leading_ones() as usize;
            let mask = (1_u8 << (7 - ones)) - 1;
            let mut val = u64::from(b0 & mask);
            for _ in 1..ones {
                let b = self.read_bits(8) as u8;
                assert_eq!(b & 0xC0, 0x80);
                val = (val << 6) | u64::from(b & 0x3F);
            }
            val
        }

        fn align_to_byte(&mut self) {
            if self.bit_pos > 0 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
        }
    }

    fn decode_and_verify_flac(bytes: &[u8]) -> (u32, u16, Vec<Vec<i32>>) {
        assert_eq!(&bytes[..4], b"fLaC");
        let last_type = bytes[4];
        assert_eq!(last_type, 0x80);
        let len = u32::from_be_bytes([0, bytes[5], bytes[6], bytes[7]]);
        assert_eq!(len, 34);
        let packed = u64::from_be_bytes(bytes[18..26].try_into().unwrap());
        let sr = ((packed >> 44) & 0xFFFFF) as u32;
        let ch = (((packed >> 41) & 0x7) + 1) as u16;
        let bps = (((packed >> 36) & 0x1F) + 1) as u8;
        assert_eq!(bps, 24);
        let total_samples = packed & ((1_u64 << 36) - 1);
        let expected_md5 = &bytes[26..42];

        let mut reader = BitReader::new(&bytes[42..]);
        let mut out = vec![Vec::new(); usize::from(ch)];
        while (out[0].len() as u64) < total_samples {
            let frame_start = reader.byte_pos + 42;
            let sync = reader.read_bits(16);
            assert_eq!(sync, 0xFFF8);
            let blk_code = reader.read_bits(4) as u8;
            let sr_code = reader.read_bits(4) as u8;
            let ch_assign = reader.read_bits(4) as u8;
            let ss_code = reader.read_bits(4);
            assert_eq!(ss_code, 0b1100);
            let _frame_num = reader.read_utf8_u64();
            let blk_size = match blk_code {
                1 => 192,
                2 => 576,
                3 => 1152,
                4 => 2304,
                5 => 4608,
                8 => 256,
                9 => 512,
                10 => 1024,
                11 => 2048,
                12 => 4096,
                6 => reader.read_bits(8) as usize + 1,
                7 => reader.read_bits(16) as usize + 1,
                other => panic!("unexpected blk_code {other}"),
            };
            assert!(sr_code <= 11);
            let header_end = reader.byte_pos + 42;
            let crc8 = reader.read_bits(8) as u8;
            assert_eq!(crc8, crc8_flac(&bytes[frame_start..header_end]));

            let mut subs = Vec::new();
            for s_idx in 0..usize::from(ch) {
                let sub_bps = if ch_assign == 10 && s_idx == 1 { 25 } else { 24 };
                assert_eq!(reader.read_bits(1), 0);
                let typ = reader.read_bits(6) as u8;
                assert_eq!(reader.read_bits(1), 0);
                let mut vec = vec![0_i32; blk_size];
                if typ == 0 {
                    let v = reader.read_signed_bits(sub_bps) as i32;
                    vec.fill(v);
                } else if typ == 1 {
                    for slot in &mut vec {
                        *slot = reader.read_signed_bits(sub_bps) as i32;
                    }
                } else if (8..=12).contains(&typ) {
                    let order = usize::from(typ - 8);
                    for slot in &mut vec[..order] {
                        *slot = reader.read_signed_bits(sub_bps) as i32;
                    }
                    let method = reader.read_bits(2);
                    let p_order = reader.read_bits(4) as usize;
                    let parts = 1_usize << p_order;
                    let part_len = blk_size / parts;
                    let param_bits = if method == 1 { 5 } else { 4 };
                    let mut idx = order;
                    for p in 0..parts {
                        let k = reader.read_bits(param_bits) as u8;
                        let count = if p == 0 { part_len - order } else { part_len };
                        for _ in 0..count {
                            let q = reader.read_unary() as u64;
                            let r = if k > 0 { reader.read_bits(k) } else { 0 };
                            let u = (q << k) | r;
                            let res = if (u & 1) == 0 {
                                (u >> 1) as i64
                            } else {
                                -(((u >> 1) + 1) as i64)
                            };
                            let pred = match order {
                                0 => 0,
                                1 => i64::from(vec[idx - 1]),
                                2 => 2 * i64::from(vec[idx - 1]) - i64::from(vec[idx - 2]),
                                3 => {
                                    3 * i64::from(vec[idx - 1]) - 3 * i64::from(vec[idx - 2])
                                        + i64::from(vec[idx - 3])
                                }
                                _ => {
                                    4 * i64::from(vec[idx - 1]) - 6 * i64::from(vec[idx - 2])
                                        + 4 * i64::from(vec[idx - 3])
                                        - i64::from(vec[idx - 4])
                                }
                            };
                            vec[idx] = (pred + res) as i32;
                            idx += 1;
                        }
                    }
                } else {
                    panic!("unexpected subframe type {typ}");
                }
                subs.push(vec);
            }

            reader.align_to_byte();
            let frame_body_end = reader.byte_pos + 42;
            let crc16 = reader.read_bits(16) as u16;
            assert_eq!(crc16, crc16_flac(&bytes[frame_start..frame_body_end]));

            if ch == 1 {
                out[0].extend_from_slice(&subs[0]);
            } else if ch_assign == 10 {
                for (&m, &s) in subs[0][..blk_size].iter().zip(&subs[1][..blk_size]) {
                    let mid = i64::from(m);
                    let side = i64::from(s);
                    let sum = (mid << 1) + (side & 1);
                    out[0].push(((sum + side) >> 1) as i32);
                    out[1].push(((sum - side) >> 1) as i32);
                }
            } else {
                out[0].extend_from_slice(&subs[0]);
                out[1].extend_from_slice(&subs[1]);
            }
        }
        assert_eq!(out[0].len() as u64, total_samples);

        let mut md5 = Md5::new();
        for i in 0..out[0].len() {
            for channel in &out {
                let le = channel[i].to_le_bytes();
                md5.update(&le[..3]);
            }
        }
        assert_eq!(&md5.finalize(), expected_md5);
        (sr, ch, out)
    }

    #[test]
    fn correlated_stereo_uses_the_standard_mid_side_channel_assignment() {
        let left: Vec<i32> = (0..4096).map(|i| 10000 + 7 * i).collect();
        let right = left.iter().map(|sample| sample - 201).collect();
        let channels = [left, right];
        let frame = encode_frame(16000, &channels, 0, 4096, 0).unwrap();
        assert_eq!(frame[3] >> 4, 0b1010);
    }

    #[test]
    fn flac_round_trips_24_bit_mono_and_stereo_signals_bit_for_bit() {
        let dir = tempfile::tempdir().unwrap();

        // 1. Stereo multi-block mix (constant silence + dual sine + full-scale transients + short tail)
        let n = BLOCK_SIZE + 37;
        let mut left = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        for i in 0..n {
            if i < 256 {
                left.push(0);
                right.push(0);
            } else if i == 500 {
                left.push(MAX_I24);
                right.push(MIN_I24);
            } else {
                let ph = std::f64::consts::TAU * 440.0 * i as f64 / 48_000.0;
                left.push((ph.sin() * 6_000_000.0).round() as i32);
                right.push(((ph * 1.5).cos() * 4_500_000.0).round() as i32);
            }
        }
        let stereo_path = dir.path().join("stereo.flac");
        encode_flac_24_pcm(&stereo_path, 48_000, &[left.clone(), right.clone()]).unwrap();
        let bytes = std::fs::read(&stereo_path).unwrap();
        let (sr, ch, decoded) = decode_and_verify_flac(&bytes);
        assert_eq!((sr, ch), (48_000, 2));
        assert_eq!(decoded[0], left);
        assert_eq!(decoded[1], right);
        assert!(bytes.len() < n * 6, "FLAC should compress structured audio");

        // 2. Mono float audio including tiny < 16 frame edge case and verbatim/noise content.
        let mono_f32: Vec<f32> = (0..11)
            .map(|i| (((i * 7919) % 101) as f32 - 50.0) / 50.0)
            .collect();
        let mono_expected: Vec<i32> = mono_f32.iter().copied().map(float_to_i24).collect();
        let mono_path = dir.path().join("mono_short.flac");
        encode_flac_24(&mono_path, 44_100, 1, &mono_f32).unwrap();
        let mono_bytes = std::fs::read(&mono_path).unwrap();
        let (m_sr, m_ch, m_dec) = decode_and_verify_flac(&mono_bytes);
        assert_eq!((m_sr, m_ch), (44_100, 1));
        assert_eq!(m_dec[0], mono_expected);
    }
}
