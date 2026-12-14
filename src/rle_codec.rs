//! Bounds-checked PackBits-style RLE byte codec for snapshots & tile masks (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

/// Encodes `input` using PackBits-style RLE (runs of >= 3 identical bytes, else literals).
pub fn encode_rle(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0_usize;
    while i < input.len() {
        let mut run = 1_usize;
        while i + run < input.len() && run < 128 && input[i + run] == input[i] {
            run += 1;
        }
        if run >= 3 {
            // Tag byte 0x80 | (run - 1) -> repeat next byte `run` times.
            out.push(0x80 | ((run - 1) as u8));
            out.push(input[i]);
            i += run;
        } else {
            let lit_start = i;
            let mut lit_len = 0_usize;
            while i < input.len() && lit_len < 128 {
                let mut ahead = 1_usize;
                while i + ahead < input.len() && ahead < 3 && input[i + ahead] == input[i] {
                    ahead += 1;
                }
                if ahead >= 3 {
                    break;
                }
                i += 1;
                lit_len += 1;
            }
            out.push((lit_len - 1) as u8);
            out.extend_from_slice(&input[lit_start..lit_start + lit_len]);
        }
    }
    out
}

/// Decodes RLE bytes while enforcing `max_output_bytes` against zip-bomb inputs.
pub fn decode_rle(encoded: &[u8], max_output_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut i = 0_usize;
    while i < encoded.len() {
        let header = encoded[i];
        i += 1;
        if header & 0x80 != 0 {
            let count = usize::from(header & 0x7F) + 1;
            let val = *encoded.get(i).ok_or("truncated RLE run")?;
            i += 1;
            if out.len().saturating_add(count) > max_output_bytes {
                return Err("RLE output exceeds max_output_bytes".into());
            }
            out.resize(out.len() + count, val);
        } else {
            let count = usize::from(header & 0x7F) + 1;
            let end = i.checked_add(count).ok_or("RLE literal overflow")?;
            if end > encoded.len() {
                return Err("truncated RLE literal".into());
            }
            if out.len().saturating_add(count) > max_output_bytes {
                return Err("RLE output exceeds max_output_bytes".into());
            }
            out.extend_from_slice(&encoded[i..end]);
            i = end;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_roundtrips_and_enforces_output_cap() {
        let mut raw = vec![0xAA_u8; 200];
        raw.extend_from_slice(&[1, 2, 3, 4, 5]);
        raw.extend_from_slice(&vec![0x00_u8; 60]);

        let enc = encode_rle(&raw);
        assert!(enc.len() < raw.len() / 2);
        let dec = decode_rle(&enc, 1024).unwrap();
        assert_eq!(dec, raw);
        assert!(decode_rle(&enc, 10).is_err());
    }
}
