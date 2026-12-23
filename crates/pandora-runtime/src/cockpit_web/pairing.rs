#![forbid(unsafe_code)]

use crate::distributed_swarm::{SwarmPeer, decode_hex_32, decode_hex_64, encode_hex};
use crate::mesh_sync::PeerIdentity;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ============================================================================
// Pure Safe Rust SVG QR Matrix Generator (ISO/IEC 18004 Compliant)
// Strict #![forbid(unsafe_code)] - Zero External Dependencies
// ============================================================================

pub struct QrVersionSpec {
    pub version: usize,
    pub size: usize,
    pub data_capacity: usize,
    pub total_codewords: usize,
    pub ec_per_block: usize,
    pub g1_blocks: usize,
    pub g1_data: usize,
    pub g2_blocks: usize,
    pub g2_data: usize,
    pub alignment_coords: &'static [usize],
    pub remainder_bits: usize,
}

pub const QR_VERSIONS_M: [QrVersionSpec; 10] = [
    QrVersionSpec {
        version: 1,
        size: 21,
        data_capacity: 16,
        total_codewords: 26,
        ec_per_block: 10,
        g1_blocks: 1,
        g1_data: 16,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[],
        remainder_bits: 0,
    },
    QrVersionSpec {
        version: 2,
        size: 25,
        data_capacity: 28,
        total_codewords: 44,
        ec_per_block: 16,
        g1_blocks: 1,
        g1_data: 28,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[6, 18],
        remainder_bits: 7,
    },
    QrVersionSpec {
        version: 3,
        size: 29,
        data_capacity: 44,
        total_codewords: 70,
        ec_per_block: 26,
        g1_blocks: 1,
        g1_data: 44,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[6, 22],
        remainder_bits: 7,
    },
    QrVersionSpec {
        version: 4,
        size: 33,
        data_capacity: 64,
        total_codewords: 100,
        ec_per_block: 18,
        g1_blocks: 2,
        g1_data: 32,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[6, 26],
        remainder_bits: 7,
    },
    QrVersionSpec {
        version: 5,
        size: 37,
        data_capacity: 86,
        total_codewords: 134,
        ec_per_block: 24,
        g1_blocks: 2,
        g1_data: 43,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[6, 30],
        remainder_bits: 7,
    },
    QrVersionSpec {
        version: 6,
        size: 41,
        data_capacity: 108,
        total_codewords: 172,
        ec_per_block: 16,
        g1_blocks: 4,
        g1_data: 27,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[6, 34],
        remainder_bits: 7,
    },
    QrVersionSpec {
        version: 7,
        size: 45,
        data_capacity: 124,
        total_codewords: 196,
        ec_per_block: 18,
        g1_blocks: 4,
        g1_data: 31,
        g2_blocks: 0,
        g2_data: 0,
        alignment_coords: &[6, 22, 38],
        remainder_bits: 0,
    },
    QrVersionSpec {
        version: 8,
        size: 49,
        data_capacity: 154,
        total_codewords: 242,
        ec_per_block: 22,
        g1_blocks: 2,
        g1_data: 38,
        g2_blocks: 2,
        g2_data: 39,
        alignment_coords: &[6, 24, 42],
        remainder_bits: 0,
    },
    QrVersionSpec {
        version: 9,
        size: 53,
        data_capacity: 182,
        total_codewords: 292,
        ec_per_block: 22,
        g1_blocks: 3,
        g1_data: 36,
        g2_blocks: 2,
        g2_data: 37,
        alignment_coords: &[6, 26, 46],
        remainder_bits: 0,
    },
    QrVersionSpec {
        version: 10,
        size: 57,
        data_capacity: 216,
        total_codewords: 346,
        ec_per_block: 26,
        g1_blocks: 4,
        g1_data: 43,
        g2_blocks: 1,
        g2_data: 44,
        alignment_coords: &[6, 28, 50],
        remainder_bits: 0,
    },
];

pub const FORMAT_INFO_M: [u16; 8] = [
    0x46ED, 0x4398, 0x4CE7, 0x4992, 0x5465, 0x5110, 0x5E4F, 0x5B3A,
];

pub fn init_gf_tables() -> ([u8; 512], [u8; 256]) {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x = 1u16;
    for i in 0..255 {
        exp[i] = x as u8;
        exp[i + 255] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x >= 256 {
            x ^= 0x11D;
        }
    }
    (exp, log)
}

#[inline]
pub fn gf_mul(a: u8, b: u8, exp: &[u8; 512], log: &[u8; 256]) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        exp[log[a as usize] as usize + log[b as usize] as usize]
    }
}

pub fn rs_generator_poly(k: usize, exp: &[u8; 512], log: &[u8; 256]) -> Vec<u8> {
    let mut g = vec![1u8];
    for i in 0..k {
        let alpha = exp[i];
        let mut next = vec![0u8; g.len() + 1];
        for (j, &c) in g.iter().enumerate() {
            next[j] ^= gf_mul(c, alpha, exp, log);
            next[j + 1] ^= c;
        }
        g = next;
    }
    g.reverse();
    g
}

pub fn rs_compute_remainder(
    data: &[u8],
    k: usize,
    g: &[u8],
    exp: &[u8; 512],
    log: &[u8; 256],
) -> Vec<u8> {
    let mut rem = vec![0u8; k];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1..k, 0);
        rem[k - 1] = 0;
        for j in 0..k {
            rem[j] ^= gf_mul(g[j + 1], factor, exp, log);
        }
    }
    rem
}

pub fn generate_pairing_qr_svg(payload: &str) -> String {
    let bytes = payload.as_bytes();
    let spec = QR_VERSIONS_M
        .iter()
        .find(|v| {
            let header_bits = 4 + if v.version <= 9 { 8 } else { 16 };
            header_bits + bytes.len() * 8 <= v.data_capacity * 8
        })
        .unwrap_or(&QR_VERSIONS_M[QR_VERSIONS_M.len() - 1]);

    let (exp, log) = init_gf_tables();

    // 1. Bitstream assembly
    let count_bits = if spec.version <= 9 { 8 } else { 16 };
    let max_payload_bytes = (spec.data_capacity * 8 - 4 - count_bits) / 8;
    let bounded_bytes = &bytes[..bytes.len().min(max_payload_bytes)];
    let mut bits = Vec::with_capacity(spec.data_capacity * 8);
    // Byte mode indicator: 0100
    push_bits(&mut bits, 0b0100, 4);
    // Character count indicator
    push_bits(&mut bits, bounded_bytes.len() as u32, count_bits);
    // Payload data
    for &b in bounded_bytes {
        push_bits(&mut bits, b as u32, 8);
    }
    // Terminator
    let max_bits = spec.data_capacity * 8;
    let term_len = 4.min(max_bits.saturating_sub(bits.len()));
    push_bits(&mut bits, 0, term_len);
    // Pad to byte boundary
    while bits.len() % 8 != 0 && bits.len() < max_bits {
        bits.push(false);
    }

    let mut data_codewords = Vec::with_capacity(spec.data_capacity);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | (if bit { 1 } else { 0 });
        }
        data_codewords.push(byte);
    }
    let pad_bytes = [0xEC, 0x11];
    let mut p_idx = 0;
    while data_codewords.len() < spec.data_capacity {
        data_codewords.push(pad_bytes[p_idx % 2]);
        p_idx += 1;
    }

    // 2. Block generation and interleaving
    let g = rs_generator_poly(spec.ec_per_block, &exp, &log);
    let total_blocks = spec.g1_blocks + spec.g2_blocks;
    let mut data_blocks = Vec::with_capacity(total_blocks);
    let mut ec_blocks = Vec::with_capacity(total_blocks);

    let mut offset = 0;
    for _ in 0..spec.g1_blocks {
        let d = &data_codewords[offset..offset + spec.g1_data];
        offset += spec.g1_data;
        let e = rs_compute_remainder(d, spec.ec_per_block, &g, &exp, &log);
        data_blocks.push(d);
        ec_blocks.push(e);
    }
    for _ in 0..spec.g2_blocks {
        let d = &data_codewords[offset..offset + spec.g2_data];
        offset += spec.g2_data;
        let e = rs_compute_remainder(d, spec.ec_per_block, &g, &exp, &log);
        data_blocks.push(d);
        ec_blocks.push(e);
    }

    let mut final_codewords = Vec::with_capacity(spec.total_codewords);
    let max_data_len = spec.g1_data.max(spec.g2_data);
    for col in 0..max_data_len {
        for block in &data_blocks {
            if col < block.len() {
                final_codewords.push(block[col]);
            }
        }
    }
    for col in 0..spec.ec_per_block {
        for block in &ec_blocks {
            final_codewords.push(block[col]);
        }
    }

    let mut interleaved_bits = Vec::with_capacity(final_codewords.len() * 8 + spec.remainder_bits);
    for &b in &final_codewords {
        push_bits(&mut interleaved_bits, b as u32, 8);
    }
    interleaved_bits.extend(std::iter::repeat_n(false, spec.remainder_bits));

    // 3. Matrix population
    let mut matrix = QrMatrix::new(spec.size);
    matrix.populate_patterns(spec);
    place_data_bits(&mut matrix, &interleaved_bits);

    let best_mask = select_optimal_mask(&matrix);
    apply_mask_and_format(&mut matrix, best_mask);

    render_svg(&matrix)
}

fn push_bits(bits: &mut Vec<bool>, val: u32, count: usize) {
    for i in (0..count).rev() {
        bits.push(((val >> i) & 1) != 0);
    }
}

#[derive(Clone)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<Vec<bool>>,
    pub is_function: Vec<Vec<bool>>,
}

impl QrMatrix {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            modules: vec![vec![false; size]; size],
            is_function: vec![vec![false; size]; size],
        }
    }

    pub fn set_function(&mut self, r: usize, c: usize, val: bool) {
        if r < self.size && c < self.size {
            self.modules[r][c] = val;
            self.is_function[r][c] = true;
        }
    }

    pub fn populate_patterns(&mut self, spec: &QrVersionSpec) {
        let s = self.size;
        // Finder patterns
        self.draw_finder(0, 0);
        self.draw_finder(0, s - 7);
        self.draw_finder(s - 7, 0);

        // Separators
        for c in 0..8 {
            self.set_function(7, c, false);
        }
        for r in 0..8 {
            self.set_function(r, 7, false);
        }
        for c in (s - 8)..s {
            self.set_function(7, c, false);
        }
        for r in 0..8 {
            self.set_function(r, s - 8, false);
        }
        for c in 0..8 {
            self.set_function(s - 8, c, false);
        }
        for r in (s - 8)..s {
            self.set_function(r, 7, false);
        }

        // Timing patterns
        for c in 8..(s - 8) {
            self.set_function(6, c, c % 2 == 0);
        }
        for r in 8..(s - 8) {
            self.set_function(r, 6, r % 2 == 0);
        }

        // Dark module
        self.set_function(4 * spec.version + 9, 8, true);

        // Alignment patterns
        for &r in spec.alignment_coords {
            for &c in spec.alignment_coords {
                if (r < 9 && c < 9) || (r < 9 && c >= s - 9) || (r >= s - 9 && c < 9) {
                    continue;
                }
                self.draw_alignment(r, c);
            }
        }

        // Format info reservations
        for c in 0..=8 {
            if c != 6 {
                self.is_function[8][c] = true;
            }
        }
        for r in 0..=8 {
            if r != 6 {
                self.is_function[r][8] = true;
            }
        }
        for c in (s - 8)..s {
            self.is_function[8][c] = true;
        }
        for r in (s - 7)..s {
            self.is_function[r][8] = true;
        }

        // Version info
        if spec.version >= 7 {
            self.write_version_info(spec.version);
        }
    }

    fn draw_finder(&mut self, top_r: usize, top_c: usize) {
        for dr in 0..7 {
            for dc in 0..7 {
                let dark = dr == 0
                    || dr == 6
                    || dc == 0
                    || dc == 6
                    || ((2..=4).contains(&dr) && (2..=4).contains(&dc));
                self.set_function(top_r + dr, top_c + dc, dark);
            }
        }
    }

    fn draw_alignment(&mut self, center_r: usize, center_c: usize) {
        let top_r = center_r.saturating_sub(2);
        let top_c = center_c.saturating_sub(2);
        for dr in 0..5 {
            for dc in 0..5 {
                let dark = dr == 0 || dr == 4 || dc == 0 || dc == 4 || (dr == 2 && dc == 2);
                self.set_function(top_r + dr, top_c + dc, dark);
            }
        }
    }

    fn write_version_info(&mut self, version: usize) {
        let v_code: u32 = match version {
            7 => 0x07C94,
            8 => 0x085BC,
            9 => 0x09A99,
            10 => 0x0A4D3,
            _ => return,
        };
        let s = self.size;
        for i in 0..18 {
            let bit = ((v_code >> i) & 1) != 0;
            self.set_function((s - 11) + (i % 3), i / 3, bit);
            self.set_function(i / 3, (s - 11) + (i % 3), bit);
        }
    }
}

pub fn place_data_bits(matrix: &mut QrMatrix, bits: &[bool]) {
    let s = matrix.size;
    let mut bit_idx = 0;
    let mut right_col = s - 1;
    let mut moving_up = true;

    while right_col > 0 {
        if right_col == 6 {
            right_col -= 1;
        }
        for step in 0..s {
            let r = if moving_up { s - 1 - step } else { step };
            for &c in &[right_col, right_col - 1] {
                if !matrix.is_function[r][c] {
                    let bit = if bit_idx < bits.len() {
                        bits[bit_idx]
                    } else {
                        false
                    };
                    matrix.modules[r][c] = bit;
                    bit_idx += 1;
                }
            }
        }
        moving_up = !moving_up;
        right_col = right_col.saturating_sub(2);
    }
}

pub fn mask_cond(m: usize, r: usize, c: usize) -> bool {
    match m {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => (r / 2 + c / 3).is_multiple_of(2),
        5 => ((r * c) % 2) + ((r * c) % 3) == 0,
        6 => (((r * c) % 2) + ((r * c) % 3)).is_multiple_of(2),
        7 => (((r + c) % 2) + ((r * c) % 3)).is_multiple_of(2),
        _ => false,
    }
}

pub fn apply_mask_and_format(matrix: &mut QrMatrix, mask: usize) {
    let s = matrix.size;
    for r in 0..s {
        for c in 0..s {
            if !matrix.is_function[r][c] {
                matrix.modules[r][c] ^= mask_cond(mask, r, c);
            }
        }
    }
    let fmt_val = FORMAT_INFO_M[mask];
    let fmt_bits: Vec<bool> = (0..15).map(|i| ((fmt_val >> i) & 1) != 0).collect();

    for (i, &bit) in fmt_bits.iter().take(6).enumerate() {
        matrix.modules[8][i] = bit;
    }
    matrix.modules[8][7] = fmt_bits[6];
    matrix.modules[8][8] = fmt_bits[7];
    matrix.modules[7][8] = fmt_bits[8];
    for (i, r) in (0..=5).rev().enumerate() {
        matrix.modules[r][8] = fmt_bits[9 + i];
    }

    for (i, &bit) in fmt_bits.iter().take(7).enumerate() {
        matrix.modules[s - 1 - i][8] = bit;
    }
    for (i, &bit) in fmt_bits.iter().skip(7).enumerate() {
        matrix.modules[8][s - 8 + i] = bit;
    }
}

pub fn calculate_penalty(matrix: &QrMatrix) -> u32 {
    let s = matrix.size;
    let mut penalty = 0u32;

    for r in 0..s {
        let mut count = 0;
        let mut prev = matrix.modules[r][0];
        for c in 0..s {
            if matrix.modules[r][c] == prev {
                count += 1;
            } else {
                if count >= 5 {
                    penalty += 3 + (count - 5) as u32;
                }
                prev = matrix.modules[r][c];
                count = 1;
            }
        }
        if count >= 5 {
            penalty += 3 + (count - 5) as u32;
        }
    }

    for c in 0..s {
        let mut count = 0;
        let mut prev = matrix.modules[0][c];
        for r in 0..s {
            if matrix.modules[r][c] == prev {
                count += 1;
            } else {
                if count >= 5 {
                    penalty += 3 + (count - 5) as u32;
                }
                prev = matrix.modules[r][c];
                count = 1;
            }
        }
        if count >= 5 {
            penalty += 3 + (count - 5) as u32;
        }
    }

    for r in 0..(s - 1) {
        for c in 0..(s - 1) {
            let color = matrix.modules[r][c];
            if matrix.modules[r + 1][c] == color
                && matrix.modules[r][c + 1] == color
                && matrix.modules[r + 1][c + 1] == color
            {
                penalty += 3;
            }
        }
    }

    const PAT1: [bool; 11] = [
        false, false, false, false, true, false, true, true, true, false, true,
    ];
    const PAT2: [bool; 11] = [
        true, false, true, true, true, false, true, false, false, false, false,
    ];
    for r in 0..s {
        let row = &matrix.modules[r];
        for c in 0..=(s.saturating_sub(11)) {
            let sub = &row[c..c + 11];
            if sub == PAT1 || sub == PAT2 {
                penalty += 40;
            }
        }
    }
    for c in 0..s {
        for r in 0..=(s.saturating_sub(11)) {
            let matches_pat1 = (0..11).all(|i| matrix.modules[r + i][c] == PAT1[i]);
            let matches_pat2 =
                !matches_pat1 && (0..11).all(|i| matrix.modules[r + i][c] == PAT2[i]);
            if matches_pat1 || matches_pat2 {
                penalty += 40;
            }
        }
    }

    let total_modules = (s * s) as u32;
    let dark_count = matrix
        .modules
        .iter()
        .flat_map(|row| row.iter())
        .filter(|&&b| b)
        .count() as u32;
    let pct = (dark_count * 100) / total_modules;
    let diff = pct.abs_diff(50);
    penalty += (diff / 5) * 10;

    penalty
}

pub fn select_optimal_mask(base_matrix: &QrMatrix) -> usize {
    let mut best_mask = 0;
    let mut min_penalty = u32::MAX;
    for m in 0..8 {
        let mut candidate = base_matrix.clone();
        apply_mask_and_format(&mut candidate, m);
        let pen = calculate_penalty(&candidate);
        if pen < min_penalty {
            min_penalty = pen;
            best_mask = m;
        }
    }
    best_mask
}

pub fn render_svg(matrix: &QrMatrix) -> String {
    let quiet_zone = 4;
    let s = matrix.size;
    let total_dim = s + 2 * quiet_zone;

    let mut svg = String::with_capacity(4096);
    svg.push_str(&format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total_dim} {total_dim}" width="{}" height="{}" shape-rendering="crispEdges">"##,
        total_dim * 8,
        total_dim * 8
    ));
    svg.push_str(r##"<rect width="100%" height="100%" fill="#ffffff"/>"##);

    for r in 0..s {
        let mut c = 0;
        while c < s {
            if matrix.modules[r][c] {
                let start_c = c;
                while c < s && matrix.modules[r][c] {
                    c += 1;
                }
                let run_len = c - start_c;
                let x = start_c + quiet_zone;
                let y = r + quiet_zone;
                svg.push_str(&format!(
                    r##"<rect x="{x}" y="{y}" width="{run_len}" height="1" fill="#000000"/>"##
                ));
            } else {
                c += 1;
            }
        }
    }
    svg.push_str("</svg>");
    svg
}

// ============================================================================
// Mobile Pairing Subsystem (Ed25519 verify_strict & Swarm Peer Admission)
// ============================================================================

/// Ephemeral pairing session record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobilePairingSession {
    pub token: String,
    pub challenge: String,
    pub workstation_pubkey: String,
    pub created_at_sec: u64,
    pub expires_at_sec: u64,
    pub consumed: bool,
}

/// Request payload for `POST /api/pair/exchange`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairExchangeRequest {
    pub token: String,
    pub mobile_pubkey: String,
    pub signature: String,
    #[serde(default)]
    pub device_name: Option<String>,
}

/// Response payload for `POST /api/pair/exchange`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairExchangeResponse {
    pub status: String,
    pub peer_id: String,
    pub workstation_pubkey: String,
    pub session_token: String,
    pub expires_at_sec: u64,
    pub cluster_epoch: u64,
}

/// Response payload for `GET /api/pair/qr`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairQrResponse {
    pub status: String,
    pub token: String,
    pub challenge: String,
    pub workstation_pubkey: String,
    pub expires_at: u64,
    pub qr_svg: String,
    pub pairing_uri: String,
}

/// In-memory authenticated mobile peer record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthenticatedMobilePeer {
    pub peer_id: String,
    pub public_key: String,
    pub device_name: String,
    pub session_token: String,
    pub paired_at_sec: u64,
    pub last_seen_sec: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingError {
    SessionNotFound,
    SessionExpired,
    AlreadyConsumed,
    InvalidHexPublicKey,
    InvalidPublicKey(String),
    InvalidHexSignature,
    SignatureVerificationFailed(String),
}

impl std::fmt::Display for PairingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionNotFound => write!(f, "pairing session not found"),
            Self::SessionExpired => write!(f, "pairing session expired"),
            Self::AlreadyConsumed => write!(f, "pairing session already consumed"),
            Self::InvalidHexPublicKey => {
                write!(f, "invalid hex mobile public key (expected 64 hex chars)")
            }
            Self::InvalidPublicKey(msg) => write!(f, "invalid Ed25519 public key: {msg}"),
            Self::InvalidHexSignature => {
                write!(f, "invalid hex signature (expected 128 hex chars)")
            }
            Self::SignatureVerificationFailed(msg) => {
                write!(f, "cryptographic challenge verification failed: {msg}")
            }
        }
    }
}

pub struct PairingManager {
    pub identity: PeerIdentity,
    pub active_sessions: HashMap<String, MobilePairingSession>,
    pub authenticated_peers: HashMap<String, AuthenticatedMobilePeer>,
    pub swarm_peers: HashMap<String, SwarmPeer>,
}

impl PairingManager {
    pub fn new(identity: PeerIdentity) -> Self {
        Self {
            identity,
            active_sessions: HashMap::new(),
            authenticated_peers: HashMap::new(),
            swarm_peers: HashMap::new(),
        }
    }

    pub fn prune_expired(&mut self, now_sec: u64) {
        self.active_sessions
            .retain(|_, s| s.expires_at_sec > now_sec);
    }

    pub fn create_session(&mut self, now_sec: u64, ttl_sec: u64) -> MobilePairingSession {
        let mut token_bytes = [0u8; 16];
        let mut challenge_bytes = [0u8; 16];
        getrandom::fill(&mut token_bytes).expect("random token available");
        getrandom::fill(&mut challenge_bytes).expect("random challenge available");

        let token = encode_hex(&token_bytes);
        let challenge = encode_hex(&challenge_bytes);
        let workstation_pubkey = self.identity.public_key_hex();

        let session = MobilePairingSession {
            token: token.clone(),
            challenge,
            workstation_pubkey,
            created_at_sec: now_sec,
            expires_at_sec: now_sec + ttl_sec,
            consumed: false,
        };

        self.active_sessions.insert(token, session.clone());
        session
    }

    pub fn exchange(
        &mut self,
        req: &PairExchangeRequest,
        now_sec: u64,
    ) -> Result<(PairExchangeResponse, SwarmPeer), PairingError> {
        let session = self
            .active_sessions
            .get_mut(&req.token)
            .ok_or(PairingError::SessionNotFound)?;

        if session.consumed {
            return Err(PairingError::AlreadyConsumed);
        }
        if now_sec > session.expires_at_sec {
            return Err(PairingError::SessionExpired);
        }

        // Domain-separated challenge message
        let challenge_msg = format!("pandora-pair-v1:{}:{}", session.token, session.challenge);

        let pk_bytes =
            decode_hex_32(&req.mobile_pubkey).ok_or(PairingError::InvalidHexPublicKey)?;
        let verifying_key = VerifyingKey::from_bytes(&pk_bytes)
            .map_err(|e| PairingError::InvalidPublicKey(e.to_string()))?;

        let sig_bytes = decode_hex_64(&req.signature).ok_or(PairingError::InvalidHexSignature)?;
        let signature = Signature::from_bytes(&sig_bytes);

        // Strict verification
        verifying_key
            .verify_strict(challenge_msg.as_bytes(), &signature)
            .map_err(|e| PairingError::SignatureVerificationFailed(e.to_string()))?;

        // Mark consumed to prevent replays
        session.consumed = true;

        let peer_id = format!("peer-mobile-{}", &req.mobile_pubkey[..16]);
        let mut session_token_bytes = [0u8; 32];
        getrandom::fill(&mut session_token_bytes).expect("random session token available");
        let session_token = encode_hex(&session_token_bytes);

        let mobile_peer = AuthenticatedMobilePeer {
            peer_id: peer_id.clone(),
            public_key: req.mobile_pubkey.clone(),
            device_name: req
                .device_name
                .clone()
                .unwrap_or_else(|| "mobile-device".to_string()),
            session_token: session_token.clone(),
            paired_at_sec: now_sec,
            last_seen_sec: now_sec,
        };
        self.authenticated_peers
            .insert(session_token.clone(), mobile_peer);

        let swarm_peer = SwarmPeer {
            peer_id: peer_id.clone(),
            listen_addr: "mobile-pwa".to_string(),
            public_key: req.mobile_pubkey.clone(),
            last_seen: now_sec * 1000,
            connected: true,
        };
        self.swarm_peers.insert(peer_id.clone(), swarm_peer.clone());

        let resp = PairExchangeResponse {
            status: "paired".to_string(),
            peer_id,
            workstation_pubkey: self.identity.public_key_hex(),
            session_token,
            expires_at_sec: now_sec + 86400,
            cluster_epoch: 1,
        };

        Ok((resp, swarm_peer))
    }
}
