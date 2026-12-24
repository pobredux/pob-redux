use serde::{Deserialize, Serialize};
use std::path::Path;

const DIGIT_PROTOS: [[u8; 54]; 10] = [
    // 0
    [
        0, 0, 100, 100, 50, 0, 0, 50, 100, 100, 100, 0, 0, 100, 0, 25, 75, 50, 100, 50, 0, 0, 50,
        50, 100, 50, 0, 0, 50, 100, 100, 50, 0, 50, 50, 50, 100, 75, 0, 0, 50, 50, 0, 100, 0, 0,
        50, 50, 0, 75, 75, 50, 75, 0,
    ],
    // 1
    [
        0, 0, 0, 100, 100, 100, 100, 100, 100, 100, 100, 100, 50, 50, 0, 100, 100, 100, 0, 0, 0,
        100, 100, 100, 0, 0, 0, 100, 100, 100, 0, 0, 0, 100, 100, 100, 0, 0, 0, 100, 100, 100, 0,
        0, 0, 100, 100, 100, 0, 0, 0, 100, 100, 100,
    ],
    // 2
    [
        0, 100, 100, 100, 100, 0, 100, 100, 0, 100, 100, 50, 50, 50, 0, 0, 100, 75, 0, 0, 0, 0,
        100, 50, 0, 0, 0, 50, 100, 25, 0, 0, 0, 100, 100, 0, 0, 0, 75, 50, 0, 0, 0, 100, 50, 0, 0,
        0, 100, 100, 100, 100, 100, 100,
    ],
    // 3
    [
        0, 100, 100, 100, 100, 0, 100, 100, 0, 100, 100, 50, 50, 50, 0, 0, 100, 50, 0, 0, 0, 100,
        100, 50, 0, 0, 25, 100, 50, 0, 0, 0, 0, 100, 100, 50, 0, 0, 0, 0, 100, 100, 0, 0, 0, 0,
        100, 100, 0, 0, 0, 50, 100, 50,
    ],
    // 4
    [
        0, 0, 0, 67, 100, 33, 0, 0, 0, 100, 100, 33, 0, 0, 67, 100, 100, 33, 0, 33, 100, 0, 100,
        33, 0, 83, 17, 0, 100, 33, 67, 33, 0, 0, 100, 50, 100, 100, 100, 100, 100, 100, 0, 0, 0,
        0, 100, 67, 0, 0, 0, 0, 100, 33,
    ],
    // 5
    [
        0, 100, 100, 100, 100, 50, 0, 100, 50, 50, 50, 25, 100, 100, 0, 0, 0, 0, 100, 100, 50, 50,
        0, 0, 0, 0, 50, 100, 100, 50, 0, 0, 0, 50, 100, 75, 0, 0, 0, 0, 100, 100, 0, 0, 0, 0, 100,
        50, 0, 0, 50, 100, 100, 25,
    ],
    // 6
    [
        0, 0, 0, 100, 100, 0, 0, 25, 100, 50, 50, 25, 0, 75, 25, 0, 0, 0, 0, 100, 0, 0, 0, 0, 50,
        100, 25, 50, 100, 25, 100, 100, 0, 0, 50, 100, 0, 100, 0, 0, 0, 100, 0, 100, 0, 0, 25, 75,
        0, 25, 75, 50, 75, 25,
    ],
    // 7
    [
        100, 100, 100, 100, 100, 100, 50, 50, 50, 50, 100, 75, 0, 0, 0, 50, 100, 25, 100, 0, 0,
        100, 100, 0, 0, 0, 25, 100, 0, 0, 0, 0, 75, 50, 0, 0, 0, 0, 100, 0, 0, 0, 0, 100, 50, 0, 0,
        0, 50, 100, 0, 0, 0, 0,
    ],
    // 8
    [
        0, 0, 100, 100, 100, 0, 0, 75, 50, 50, 50, 75, 0, 100, 0, 0, 0, 75, 0, 100, 100, 0, 100, 0,
        0, 25, 100, 100, 50, 0, 0, 75, 50, 50, 100, 75, 0, 50, 0, 0, 0, 100, 100, 50, 0, 0, 0, 100,
        0, 75, 50, 50, 100, 25,
    ],
    // 9
    [
        0, 0, 100, 100, 50, 0, 0, 75, 25, 50, 100, 25, 50, 100, 0, 0, 50, 50, 100, 100, 0, 0, 50,
        100, 50, 100, 0, 0, 50, 100, 0, 50, 100, 50, 75, 50, 0, 0, 0, 0, 50, 50, 0, 0, 0, 0, 100,
        25, 50, 75, 50, 100, 25, 0,
    ],
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedGlyphSample {
    pub digit: u32,
    pub feat: Vec<f32>,
}

pub fn load_learned_glyphs(path: &Path) -> Vec<LearnedGlyphSample> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<LearnedGlyphSample>>(&s).ok())
        .unwrap_or_default()
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("invalid base64 byte".to_string()),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Ok(out)
}

struct DigitBlob {
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
    pixels: Vec<(usize, usize)>,
}

// 8-connected flood-fill filtering out non-digit sparkles by expected height, baseline, and gap.
fn extract_2d_digit_blobs(
    mask: &[bool],
    cw: usize,
    ch: usize,
    expected_h: f32,
    gap_limit: usize,
) -> Vec<DigitBlob> {
    let mut visited = vec![false; cw * ch];
    let mut raw: Vec<DigitBlob> = Vec::new();
    let mut stack: Vec<(usize, usize)> = Vec::new();

    for y in 0..ch {
        for x in 0..cw {
            let idx = y * cw + x;
            if !mask[idx] || visited[idx] {
                continue;
            }
            visited[idx] = true;
            stack.clear();
            stack.push((x, y));
            let mut min_x = x;
            let mut max_x = x;
            let mut min_y = y;
            let mut max_y = y;
            let mut pixels = Vec::new();

            while let Some((cx, cy)) = stack.pop() {
                pixels.push((cx, cy));
                if cx < min_x {
                    min_x = cx;
                }
                if cx > max_x {
                    max_x = cx;
                }
                if cy < min_y {
                    min_y = cy;
                }
                if cy > max_y {
                    max_y = cy;
                }

                let y0 = cy.saturating_sub(1);
                let y1 = (cy + 1).min(ch - 1);
                let x0 = cx.saturating_sub(1);
                let x1 = (cx + 1).min(cw - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let nidx = ny * cw + nx;
                        if mask[nidx] && !visited[nidx] {
                            visited[nidx] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            let bw = max_x - min_x + 1;
            let bh = max_y - min_y + 1;
            if pixels.len() >= 5
                && (bh as f32) >= expected_h * 0.45
                && (bh as f32) <= expected_h * 1.75
                && (bw as f32) <= expected_h * 2.4
                && (min_y as f32) <= (ch as f32) * 0.65
            {
                raw.push(DigitBlob {
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    pixels,
                });
            }
        }
    }

    if raw.is_empty() {
        return raw;
    }
    raw.sort_by_key(|b| b.min_x);

    let anchor_y0 = raw[0].min_y;
    let anchor_y1 = raw[0].max_y;
    let mut kept: Vec<DigitBlob> = Vec::new();
    for blob in raw {
        if blob.min_y.abs_diff(anchor_y0) > 4 || blob.max_y.abs_diff(anchor_y1) > 5 {
            continue;
        }
        if let Some(prev) = kept.last() {
            if blob.min_x > prev.max_x + gap_limit {
                break;
            }
        }
        kept.push(blob);
    }
    kept
}

fn extract_crop_features(
    rgba: &[u8],
    cw: usize,
    ch: usize,
    slot_w: f32,
    slot_h: f32,
) -> Vec<(f32, [f32; 54])> {
    if cw == 0 || ch == 0 || rgba.len() < cw * ch * 4 {
        return Vec::new();
    }

    let n = cw * ch;
    let mut scores = vec![0.0f32; n];
    let mut peak_w = 0.0f32;
    for i in 0..n {
        let r = rgba[i * 4] as f32;
        let g = rgba[i * 4 + 1] as f32;
        let b = rgba[i * 4 + 2] as f32;
        let min_c = r.min(g).min(b);
        let max_c = r.max(g).max(b);
        let w_score = min_c - 0.85 * (max_c - min_c);
        scores[i] = w_score;
        if w_score > peak_w {
            peak_w = w_score;
        }
    }

    if peak_w < 105.0 {
        return Vec::new();
    }
    let thresh = (peak_w * 0.56).clamp(100.0, 145.0);
    let mask: Vec<bool> = scores.into_iter().map(|s| s >= thresh).collect();

    let expected_h = (slot_h * 0.21).max(8.0);
    let gap_limit = (slot_w * 0.06).round().max(3.0) as usize;
    let blobs = extract_2d_digit_blobs(&mask, cw, ch, expected_h, gap_limit);
    let mut out = Vec::new();

    for blob in blobs {
        let bw = blob.max_x - blob.min_x + 1;
        let bh = blob.max_y - blob.min_y + 1;

        let mut local = vec![false; bw * bh];
        for &(px, py) in &blob.pixels {
            local[(py - blob.min_y) * bw + (px - blob.min_x)] = true;
        }

        // Split wide touching-digit blobs (e.g. "22", "88") at the thinnest middle column.
        let sub_ranges: Vec<(usize, usize)> = if (bw as f32) > expected_h * 1.15 && bw >= 14 {
            let mid_lo = bw / 3;
            let mid_hi = (2 * bw) / 3;
            let mut best_col = (mid_lo + mid_hi) / 2;
            let mut best_cnt = usize::MAX;
            for x in mid_lo..=mid_hi {
                let cnt = (0..bh).filter(|&y| local[y * bw + x]).count();
                if cnt < best_cnt {
                    best_cnt = cnt;
                    best_col = x;
                }
            }
            if best_col > 1 && best_col + 1 < bw {
                vec![(0, best_col), (best_col + 1, bw - 1)]
            } else {
                vec![(0, bw - 1)]
            }
        } else {
            vec![(0, bw - 1)]
        };

        for (sx_lo, sx_hi) in sub_ranges {
            let gw = sx_hi - sx_lo + 1;
            let aspect = (gw as f32) / (bh as f32);
            let mut feat = [0.0f32; 54];
            for ty in 0..9 {
                let sy0 = (ty * bh) / 9;
                let sy1 = (((ty + 1) * bh) / 9).max(sy0 + 1).min(bh);
                for tx in 0..6 {
                    let tx0 = sx_lo + (tx * gw) / 6;
                    let tx1 = (sx_lo + ((tx + 1) * gw) / 6).max(tx0 + 1).min(sx_hi + 1);
                    let mut hit = 0usize;
                    let mut tot = 0usize;
                    for sy in sy0..sy1 {
                        for sx in tx0..tx1 {
                            if local[sy * bw + sx] {
                                hit += 1;
                            }
                            tot += 1;
                        }
                    }
                    feat[ty * 6 + tx] = if tot > 0 {
                        (hit as f32) / (tot as f32)
                    } else {
                        0.0
                    };
                }
            }
            out.push((aspect, feat));
        }
    }
    out
}

fn classify_6x9_digit(feat: &[f32; 54], learned: &[LearnedGlyphSample]) -> Option<(u32, f32)> {
    let mean_f: f32 = feat.iter().sum::<f32>() / 54.0;
    let norm_f = feat
        .iter()
        .map(|&v| (v - mean_f) * (v - mean_f))
        .sum::<f32>()
        .sqrt()
        .max(1e-4);

    let mut best_d = 1u32;
    let mut best_score = f32::NEG_INFINITY;
    for (d, proto) in DIGIT_PROTOS.iter().enumerate() {
        let mean_p: f32 = proto.iter().map(|&v| v as f32).sum::<f32>() / 54.0;
        let mut dot = 0.0f32;
        let mut norm_p_sq = 0.0f32;
        for i in 0..54 {
            let dp = (proto[i] as f32) - mean_p;
            dot += (feat[i] - mean_f) * dp;
            norm_p_sq += dp * dp;
        }
        let score = dot / (norm_f * norm_p_sq.sqrt().max(1e-4));
        if score > best_score {
            best_score = score;
            best_d = d as u32;
        }
    }

    for sample in learned {
        if sample.feat.len() != 54 {
            continue;
        }
        let mean_p: f32 = sample.feat.iter().sum::<f32>() / 54.0;
        let mut dot = 0.0f32;
        let mut norm_p_sq = 0.0f32;
        for i in 0..54 {
            let dp = sample.feat[i] - mean_p;
            dot += (feat[i] - mean_f) * dp;
            norm_p_sq += dp * dp;
        }
        let score = dot / (norm_f * norm_p_sq.sqrt().max(1e-4)) + 0.03;
        if score > best_score {
            best_score = score;
            best_d = sample.digit;
        }
    }

    if best_score >= 0.48 {
        Some((best_d, best_score.clamp(0.0, 1.0)))
    } else {
        None
    }
}

pub fn read_crop_count(
    rgba: &[u8],
    cw: usize,
    ch: usize,
    slot_w: f32,
    slot_h: f32,
    learned: &[LearnedGlyphSample],
) -> Option<(u32, f32)> {
    let features = extract_crop_features(rgba, cw, ch, slot_w, slot_h);
    if features.is_empty() {
        return None;
    }

    let mut value: u32 = 0;
    let mut digits_found = 0usize;
    let mut min_conf = 1.0f32;
    for (aspect, feat) in features {
        let matched = if aspect < 0.42 {
            Some((1u32, 0.95))
        } else {
            classify_6x9_digit(&feat, learned)
        };
        if let Some((d, conf)) = matched {
            value = value.saturating_mul(10).saturating_add(d);
            min_conf = min_conf.min(conf);
            digits_found += 1;
            if digits_found >= 6 {
                break;
            }
        }
    }

    if digits_found > 0 && value > 0 {
        Some((value.min(999_999), min_conf))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_digits(digits: &[usize], cw: usize, ch: usize) -> Vec<u8> {
        let mut rgba = vec![0u8; cw * ch * 4];
        let mut cursor_x = 3usize;
        for &d in digits {
            let proto = &DIGIT_PROTOS[d];
            for ty in 0..9 {
                for tx in 0..6 {
                    if proto[ty * 6 + tx] >= 50 {
                        for sy in 0..2 {
                            for sx in 0..2 {
                                let px = cursor_x + tx * 2 + sx;
                                let py = 2 + ty * 2 + sy;
                                if px < cw && py < ch {
                                    let idx = (py * cw + px) * 4;
                                    rgba[idx] = 240;
                                    rgba[idx + 1] = 240;
                                    rgba[idx + 2] = 240;
                                    rgba[idx + 3] = 255;
                                }
                            }
                        }
                    }
                }
            }
            cursor_x += 15;
        }
        rgba
    }

    #[test]
    fn reads_synthetic_stack_counts() {
        let img = render_digits(&[4, 2], 64, 32);
        let (qty, conf) = read_crop_count(&img, 64, 32, 80.0, 80.0, &[]).expect("should read 42");
        assert_eq!(qty, 42);
        assert!(conf > 0.6);

        let img2 = render_digits(&[5, 3, 9], 64, 32);
        let (qty2, _) = read_crop_count(&img2, 64, 32, 80.0, 80.0, &[]).expect("should read 539");
        assert_eq!(qty2, 539);

        let empty = vec![20u8; 64 * 32 * 4];
        assert!(read_crop_count(&empty, 64, 32, 80.0, 80.0, &[]).is_none());

        // Dimmed digits (e.g. SDR/compressed screenshot) still match via adaptive threshold.
        let mut dim = render_digits(&[1, 8], 64, 32);
        for px in dim.chunks_exact_mut(4) {
            if px[0] > 0 {
                px[0] = 165;
                px[1] = 165;
                px[2] = 165;
            }
        }
        let (dim_qty, _) = read_crop_count(&dim, 64, 32, 80.0, 80.0, &[]).expect("should read 18");
        assert_eq!(dim_qty, 18);
    }

    #[test]
    fn decodes_base64() {
        assert_eq!(decode_base64("SGVsbG8=").unwrap(), b"Hello");
    }
}
