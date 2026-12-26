//! Pure Rust Bounds-Checked LZO1X Decompressor & Compressor
//!
//! Provides memory-safe decompression and compression for X-Ray `.db` / `.xdb` archive chunks.
//! Guaranteed to prevent buffer overflows, invalid back-references, and out-of-bounds reads.
//! 100% compatible with X-Ray Monolith Engine's `rt_lzo1x_1.cpp` and `rt_lzo1x_d.ch`.

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum LzoError {
    UnexpectedEof,
    OutputOverrun,
    InvalidMatchDistance,
    LookbehindOutOfBounds,
    TrailingGarbage,
}

impl std::fmt::Display for LzoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

impl std::error::Error for LzoError {}

/// Decompress an LZO1X compressed slice into an output buffer of expected size.
///
/// Guaranteed memory-safe: verifies all source slice indices and destination slice offsets before copying.
/// Matches standard Oberhumer LZO1X decompression (`rt_lzo1x_d.ch`) byte-for-byte.
#[inline]
fn range_fits(offset: usize, len: usize, limit: usize) -> bool {
    offset.checked_add(len).map_or(false, |end| end <= limit)
}

/// Saturating/checked length accumulation for LZO zero-runs.
/// Returns None on integer overflow (malicious / truncated streams).
#[inline]
fn checked_len_add(len: usize, add: usize) -> Option<usize> {
    len.checked_add(add)
}

pub fn decompress_lzo1x(input: &[u8], output: &mut [u8]) -> Result<usize, LzoError> {
    if input.is_empty() {
        return Err(LzoError::UnexpectedEof);
    }

    let in_len = input.len();
    let out_len = output.len();
    let mut ip = 0usize;
    let mut op = 0usize;

    macro_rules! need_ip {
        ($n:expr) => {
            if !range_fits(ip, $n, in_len) {
                return Err(LzoError::UnexpectedEof);
            }
        };
    }

    macro_rules! need_op {
        ($n:expr) => {
            if !range_fits(op, $n, out_len) {
                return Err(LzoError::OutputOverrun);
            }
        };
    }

    let mut t: usize = 0;
    let mut state_first_lit = false;
    let mut state_match = false;

    if input[0] > 17 {
        t = (input[0] - 17) as usize;
        ip += 1;
        if t < 4 {
            need_op!(t);
            need_ip!(t + 1);
            output[op..op + t].copy_from_slice(&input[ip..ip + t]);
            op += t;
            ip += t;
            t = input[ip] as usize;
            ip += 1;
            state_match = true;
        } else {
            need_op!(t);
            need_ip!(t);
            output[op..op + t].copy_from_slice(&input[ip..ip + t]);
            op += t;
            ip += t;
            state_first_lit = true;
        }
    }

    'outer: while ip < in_len && op < out_len {
        if !state_match && !state_first_lit {
            t = input[ip] as usize;
            ip += 1;

            if t >= 16 {
                state_match = true;
            } else {
                if t == 0 {
                    need_ip!(1);
                    while input[ip] == 0 {
                        t = match checked_len_add(t, 255) {
                            Some(v) => v,
                            None => return Err(LzoError::OutputOverrun),
                        };
                        ip += 1;
                        need_ip!(1);
                    }
                    t = match checked_len_add(t, 15 + input[ip] as usize) {
                        Some(v) => v,
                        None => return Err(LzoError::OutputOverrun),
                    };
                    ip += 1;
                }
                let lit_len = match checked_len_add(t, 3) {
                    Some(v) => v,
                    None => return Err(LzoError::OutputOverrun),
                };
                need_op!(lit_len);
                need_ip!(lit_len);
                output[op..op + lit_len].copy_from_slice(&input[ip..ip + lit_len]);
                op += lit_len;
                ip += lit_len;
                state_first_lit = true;
            }
        }

        if state_first_lit {
            state_first_lit = false;
            need_ip!(1);
            t = input[ip] as usize;
            ip += 1;

            if t >= 16 {
                state_match = true;
            } else {
                need_ip!(1);
                let b = input[ip] as usize;
                ip += 1;
                let dist = (1 + 0x0800) + (t >> 2) + (b << 2);
                if dist == 0 || dist > op {
                    return Err(LzoError::LookbehindOutOfBounds);
                }
                need_op!(3);
                let src_start = op - dist;
                for i in 0..3 {
                    output[op + i] = output[src_start + i];
                }
                op += 3;

                let lit = input[ip - 2] as usize & 3;
                if lit == 0 {
                    continue 'outer;
                }
                need_op!(lit);
                need_ip!(lit + 1);
                output[op..op + lit].copy_from_slice(&input[ip..ip + lit]);
                op += lit;
                ip += lit;
                t = input[ip] as usize;
                ip += 1;
                state_match = true;
            }
        }

        if !state_match {
            continue 'outer;
        }

        'inner: loop {
            state_match = false;
            if t >= 64 {
                need_ip!(1);
                let b = input[ip] as usize;
                ip += 1;
                let dist = 1 + ((t >> 2) & 7) + (b << 3);
                let len = ((t >> 5) - 1) + 2;
                if dist == 0 || dist > op {
                    return Err(LzoError::LookbehindOutOfBounds);
                }
                need_op!(len);
                let src_start = op - dist;
                for i in 0..len {
                    output[op + i] = output[src_start + i];
                }
                op += len;
            } else if t >= 32 {
                let mut len = t & 31;
                if len == 0 {
                    need_ip!(1);
                    while input[ip] == 0 {
                        len = match checked_len_add(len, 255) {
                            Some(v) => v,
                            None => return Err(LzoError::OutputOverrun),
                        };
                        ip += 1;
                        need_ip!(1);
                    }
                    len = match checked_len_add(len, 31 + input[ip] as usize) {
                        Some(v) => v,
                        None => return Err(LzoError::OutputOverrun),
                    };
                    ip += 1;
                }
                need_ip!(2);
                let b0 = input[ip] as usize;
                let b1 = input[ip + 1] as usize;
                ip += 2;
                let dist = 1 + (b0 >> 2) + (b1 << 6);
                let match_len = match checked_len_add(len, 2) {
                    Some(v) => v,
                    None => return Err(LzoError::OutputOverrun),
                };
                if dist == 0 || dist > op {
                    return Err(LzoError::LookbehindOutOfBounds);
                }
                need_op!(match_len);
                let src_start = op - dist;
                for i in 0..match_len {
                    output[op + i] = output[src_start + i];
                }
                op += match_len;
            } else if t >= 16 {
                let mut dist = (t & 8) << 11;
                let mut len = t & 7;
                if len == 0 {
                    need_ip!(1);
                    while input[ip] == 0 {
                        len = match checked_len_add(len, 255) {
                            Some(v) => v,
                            None => return Err(LzoError::OutputOverrun),
                        };
                        ip += 1;
                        need_ip!(1);
                    }
                    len = match checked_len_add(len, 7 + input[ip] as usize) {
                        Some(v) => v,
                        None => return Err(LzoError::OutputOverrun),
                    };
                    ip += 1;
                }
                need_ip!(2);
                let b0 = input[ip] as usize;
                let b1 = input[ip + 1] as usize;
                ip += 2;
                let offset_lo = (b0 >> 2) + (b1 << 6);
                if dist == 0 && offset_lo == 0 {
                    return Ok(op);
                }
                dist = match checked_len_add(dist, offset_lo + 0x4000) {
                    Some(v) => v,
                    None => return Err(LzoError::LookbehindOutOfBounds),
                };
                let match_len = match checked_len_add(len, 2) {
                    Some(v) => v,
                    None => return Err(LzoError::OutputOverrun),
                };
                if dist == 0 || dist > op {
                    return Err(LzoError::LookbehindOutOfBounds);
                }
                need_op!(match_len);
                let src_start = op - dist;
                for i in 0..match_len {
                    output[op + i] = output[src_start + i];
                }
                op += match_len;
            } else {
                need_ip!(1);
                let b = input[ip] as usize;
                ip += 1;
                let dist = 1 + (t >> 2) + (b << 2);
                if dist == 0 || dist > op {
                    return Err(LzoError::LookbehindOutOfBounds);
                }
                need_op!(2);
                let src_start = op - dist;
                output[op] = output[src_start];
                output[op + 1] = output[src_start + 1];
                op += 2;
            }

            let lit = input[ip - 2] as usize & 3;
            if lit == 0 {
                break 'inner;
            }

            need_op!(lit);
            if ip + lit > in_len {
                return Err(LzoError::UnexpectedEof);
            }
            output[op..op + lit].copy_from_slice(&input[ip..ip + lit]);
            op += lit;
            ip += lit;

            if ip >= in_len {
                break 'outer;
            }
            t = input[ip] as usize;
            ip += 1;
        }
    }

    Ok(op)
}

/// Pure Rust LZO1X compressor producing bitstreams compatible with `rt_lzo1x_d.ch`.
///
/// Implements dictionary-based fast matching with sliding 14-bit window and standard EOF termination.
pub fn compress_lzo1x(input: &[u8]) -> Vec<u8> {
    if input.is_empty() {
        return vec![17, 0, 0];
    }

    let mut out = Vec::with_capacity(input.len() + input.len() / 16 + 64);
    let in_len = input.len();

    if in_len <= 13 {
        let t = in_len;
        if t <= 238 {
            out.push((17 + t) as u8);
        } else {
            out.push(0);
            let mut tt = t.saturating_sub(18);
            while tt > 255 {
                out.push(0);
                tt -= 255;
            }
            out.push(tt as u8);
        }
        out.extend_from_slice(input);
        out.push(17);
        out.push(0);
        out.push(0);
        return out;
    }

    const D_BITS: usize = 14;
    const D_SIZE: usize = 1 << D_BITS;
    let mut dict = [0u32; D_SIZE];

    let mut ip = 0usize;
    let mut lit_start = 0usize;

    while ip + 3 < in_len {
        // Hash the three-byte minimum match, not four bytes: the fourth byte
        // may differ even when a useful LZO match begins at this position.
        let v = u32::from(input[ip])
            | (u32::from(input[ip + 1]) << 8)
            | (u32::from(input[ip + 2]) << 16);
        let dindex = ((v.wrapping_mul(0x1824429d)) >> (32 - D_BITS)) as usize & (D_SIZE - 1);
        let m_pos = dict[dindex] as usize;
        dict[dindex] = ip as u32;

        let m_off = ip.wrapping_sub(m_pos);
        if m_pos > 0
            && m_off <= 0xbfff
            && m_off > 0
            && m_pos + 2 < in_len
            && input[m_pos] == input[ip]
            && input[m_pos + 1] == input[ip + 1]
            && input[m_pos + 2] == input[ip + 2]
        {
            // Emit pending literals
            let lit_len = ip - lit_start;
            if lit_len > 0 {
                if lit_len <= 3 && !out.is_empty() {
                    let last = out.len() - 2;
                    if last < out.len() {
                        out[last] |= lit_len as u8;
                    }
                    out.extend_from_slice(&input[lit_start..ip]);
                } else if out.is_empty() && lit_len <= 3 {
                    // Leading literal runs of 1..=3 bytes use LZO's dedicated
                    // first-literal token; the regular 4..=18 token would encode
                    // lit_len 3 as 0, which the decoder reads as an extended length.
                    out.push((17 + lit_len) as u8);
                    out.extend_from_slice(&input[lit_start..ip]);
                } else if lit_len <= 18 {
                    out.push((lit_len - 3) as u8);
                    out.extend_from_slice(&input[lit_start..ip]);
                } else {
                    out.push(0);
                    let mut tt = lit_len - 18;
                    while tt > 255 {
                        out.push(0);
                        tt -= 255;
                    }
                    out.push(tt as u8);
                    out.extend_from_slice(&input[lit_start..ip]);
                }
            }

            // Match length
            let mut m_len = 3usize;
            while ip + m_len < in_len
                && m_pos + m_len < in_len
                && input[ip + m_len] == input[m_pos + m_len]
            {
                m_len += 1;
                if m_len >= 273 {
                    break;
                }
            }

            if m_off <= 2048 && m_len <= 8 {
                let off = m_off - 1;
                out.push((((m_len - 1) << 5) | ((off & 7) << 2)) as u8);
                out.push((off >> 3) as u8);
            } else if m_off <= 16384 {
                let off = m_off - 1;
                let mut len = m_len - 2;
                if len <= 31 {
                    out.push((32 | len) as u8);
                } else {
                    out.push(32);
                    len -= 31;
                    while len > 255 {
                        out.push(0);
                        len -= 255;
                    }
                    out.push(len as u8);
                }
                out.push((off << 2) as u8);
                out.push((off >> 6) as u8);
            } else {
                let (off, high_distance_bit) = if m_off >= 0x8000 {
                    (m_off - 0x8000, 8)
                } else {
                    (m_off - 0x4000, 0)
                };
                let mut len = m_len - 2;
                if len <= 7 {
                    out.push((16 | high_distance_bit | len) as u8);
                } else {
                    out.push((16 | high_distance_bit) as u8);
                    len -= 7;
                    while len > 255 {
                        out.push(0);
                        len -= 255;
                    }
                    out.push(len as u8);
                }
                out.push((off << 2) as u8);
                out.push((off >> 6) as u8);
            }

            ip += m_len;
            lit_start = ip;
            continue;
        }
        ip += 1;
    }

    // Trailing literals + EOF
    let lit_len = in_len - lit_start;
    if lit_len > 0 {
        if lit_len <= 3 && !out.is_empty() {
            let last = out.len() - 2;
            if last < out.len() {
                out[last] |= lit_len as u8;
            }
            out.extend_from_slice(&input[lit_start..]);
        } else if out.is_empty() && lit_len <= 3 {
            out.push((17 + lit_len) as u8);
            out.extend_from_slice(&input[lit_start..]);
        } else if lit_len <= 18 {
            out.push((lit_len - 3) as u8);
            out.extend_from_slice(&input[lit_start..]);
        } else {
            out.push(0);
            let mut tt = lit_len.saturating_sub(18);
            while tt > 255 {
                out.push(0);
                tt -= 255;
            }
            out.push(tt as u8);
            out.extend_from_slice(&input[lit_start..]);
        }
    }

    out.push(17);
    out.push(0);
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_fits_rejects_integer_overflow() {
        assert!(range_fits(0, 0, 0));
        assert!(range_fits(4, 4, 8));
        assert!(!range_fits(usize::MAX, 1, usize::MAX));
        assert!(!range_fits(usize::MAX - 2, 4, usize::MAX));
        assert!(!range_fits(8, 1, 8));
    }

    #[test]
    fn length_run_zero_bytes_do_not_overflow_usize() {
        let mut stream = vec![32u8];
        stream.extend(std::iter::repeat(0u8).take(8));
        stream.push(1u8);
        let mut out = vec![0u8; 64];
        let result = decompress_lzo1x(&stream, &mut out);
        assert!(
            matches!(
                result,
                Err(LzoError::UnexpectedEof
                    | LzoError::OutputOverrun
                    | LzoError::LookbehindOutOfBounds)
            ),
            "got {:?}",
            result
        );
        assert_eq!(checked_len_add(usize::MAX - 10, 5), Some(usize::MAX - 5));
        assert_eq!(checked_len_add(usize::MAX - 10, 20), None);
        assert_eq!(checked_len_add(0, 0), Some(0));
    }

    #[test]
    fn test_round_trip_synthetic_text() {
        let original = b"[zone_field_radioactive]\nradius = 5.0\n";
        let compressed = compress_lzo1x(original);
        let mut decompressed = vec![0u8; original.len()];
        let n = decompress_lzo1x(&compressed, &mut decompressed).expect("round-trip");
        assert_eq!(&decompressed[..n], original.as_slice());
    }

    #[test]
    fn three_byte_matches_are_found_when_fourth_byte_differs() {
        let original: Vec<u8> = (0..256u16)
            .flat_map(|i| [b'A', b'B', b'C', (i % 251) as u8])
            .collect();
        let compressed = compress_lzo1x(&original);
        assert!(
            compressed.len() < original.len(),
            "three-byte repeated prefixes should be compressed"
        );

        let mut decompressed = vec![0u8; original.len()];
        let n = decompress_lzo1x(&compressed, &mut decompressed)
            .expect("round-trip three-byte matches");
        assert_eq!(n, original.len());
        assert_eq!(decompressed, original);
    }

    #[test]
    fn round_trip_leading_short_literals_and_mixed_payloads() {
        let mut game_graph = vec![10u8, 1, 0];
        game_graph.extend_from_slice(&[0u8; 24]);
        game_graph.push(1);
        game_graph.extend_from_slice(b"test_lvl\0");
        game_graph.extend_from_slice(&[0u8; 40]);
        game_graph.extend_from_slice(&1u32.to_le_bytes());
        game_graph.extend_from_slice(&[0u8; 14]);

        let mut state = 0x1234_5678u32;
        for len in 1..160usize {
            let mut random = Vec::with_capacity(len);
            for _ in 0..len {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                random.push((state >> 24) as u8);
            }
            for data in [
                game_graph.clone(),
                random,
                vec![b'a'; len],
                (0..len).map(|i| (i % 3) as u8).collect(),
            ] {
                let compressed = compress_lzo1x(&data);
                let mut decompressed = vec![0u8; data.len()];
                let n = decompress_lzo1x(&compressed, &mut decompressed)
                    .unwrap_or_else(|err| panic!("len={len} data={data:?} err={err:?}"));
                assert_eq!(n, data.len());
                assert_eq!(decompressed, data);
            }
        }
    }

    #[test]
    fn test_round_trip_larger_payload() {
        let original: Vec<u8> = (0..500u32).flat_map(|i| i.to_le_bytes()).collect();
        let compressed = compress_lzo1x(&original);
        let mut decompressed = vec![0u8; original.len()];
        let n = decompress_lzo1x(&compressed, &mut decompressed).expect("round-trip large");
        assert_eq!(&decompressed[..n], original.as_slice());
        assert!(
            compressed.len() < original.len(),
            "dict compressor should shrink repetitive data"
        );
    }
}
