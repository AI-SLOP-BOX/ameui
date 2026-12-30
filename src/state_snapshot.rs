//! Versioned, checksummed binary state snapshot serializer (`#![forbid(unsafe_code)]`).
//!
//! Encodes and decodes key-value state maps (`BindingArena` / `ViewState` /
//! time-travel snapshots) in a compact binary format (`AMSN` magic + FNV-1a
//! integrity checksum) with strict bounds validation on untrusted input.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

const MAGIC: &[u8; 4] = b"AMSN";
const FORMAT_VERSION: u16 = 1;

#[derive(Debug, Clone, PartialEq)]
pub enum SnapshotValue {
    Null,
    Bool(bool),
    I64(i64),
    F64(f64),
    Str(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateSnapshot {
    pub epoch: u64,
    pub entries: BTreeMap<String, SnapshotValue>,
}

impl StateSnapshot {
    pub fn new(epoch: u64) -> Self {
        Self {
            epoch,
            entries: BTreeMap::new(),
        }
    }

    pub fn insert(&mut self, key: impl Into<String>, value: SnapshotValue) {
        self.entries.insert(key.into(), value);
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&self.epoch.to_le_bytes());
        payload.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());

        for (k, v) in &self.entries {
            let kb = k.as_bytes();
            payload.extend_from_slice(&(kb.len() as u32).to_le_bytes());
            payload.extend_from_slice(kb);
            match v {
                SnapshotValue::Null => payload.push(0),
                SnapshotValue::Bool(b) => {
                    payload.push(1);
                    payload.push(u8::from(*b));
                }
                SnapshotValue::I64(n) => {
                    payload.push(2);
                    payload.extend_from_slice(&n.to_le_bytes());
                }
                SnapshotValue::F64(f) => {
                    payload.push(3);
                    payload.extend_from_slice(&f.to_bits().to_le_bytes());
                }
                SnapshotValue::Str(s) => {
                    payload.push(4);
                    let sb = s.as_bytes();
                    payload.extend_from_slice(&(sb.len() as u32).to_le_bytes());
                    payload.extend_from_slice(sb);
                }
                SnapshotValue::Bytes(b) => {
                    payload.push(5);
                    payload.extend_from_slice(&(b.len() as u32).to_le_bytes());
                    payload.extend_from_slice(b);
                }
            }
        }

        let checksum = fnv1a_64(&payload);
        let mut out = Vec::with_capacity(4 + 2 + 8 + payload.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 14 {
            return Err("snapshot truncated".into());
        }
        if &bytes[0..4] != MAGIC {
            return Err("invalid snapshot magic".into());
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != FORMAT_VERSION {
            return Err(format!("unsupported snapshot version {version}"));
        }
        let sum_bytes: [u8; 8] = bytes[6..14]
            .try_into()
            .map_err(|_| "snapshot truncated".to_owned())?;
        let expected_sum = u64::from_le_bytes(sum_bytes);
        let payload = &bytes[14..];
        if fnv1a_64(payload) != expected_sum {
            return Err("snapshot checksum mismatch".into());
        }

        let mut cur = 0_usize;
        let epoch = read_u64(payload, &mut cur)?;
        let count = read_u32(payload, &mut cur)? as usize;
        if count > payload.len().saturating_sub(cur) {
            return Err("snapshot entry count exceeds payload".into());
        }
        let mut entries = BTreeMap::new();
        for _ in 0..count {
            let klen = read_u32(payload, &mut cur)? as usize;
            let kbytes = read_slice(payload, &mut cur, klen)?;
            let key = std::str::from_utf8(kbytes)
                .map_err(|_| "invalid utf-8 key in snapshot".to_owned())?
                .to_owned();
            let tag = read_u8(payload, &mut cur)?;
            let val = match tag {
                0 => SnapshotValue::Null,
                1 => match read_u8(payload, &mut cur)? {
                    0 => SnapshotValue::Bool(false),
                    1 => SnapshotValue::Bool(true),
                    other => return Err(format!("invalid snapshot boolean byte {other}")),
                },
                2 => {
                    let raw: [u8; 8] = read_slice(payload, &mut cur, 8)?
                        .try_into()
                        .map_err(|_| "unexpected end of snapshot".to_owned())?;
                    SnapshotValue::I64(i64::from_le_bytes(raw))
                }
                3 => SnapshotValue::F64(f64::from_bits(read_u64(payload, &mut cur)?)),
                4 => {
                    let slen = read_u32(payload, &mut cur)? as usize;
                    let sbytes = read_slice(payload, &mut cur, slen)?;
                    let s = std::str::from_utf8(sbytes)
                        .map_err(|_| "invalid utf-8 string in snapshot".to_owned())?
                        .to_owned();
                    SnapshotValue::Str(s)
                }
                5 => {
                    let blen = read_u32(payload, &mut cur)? as usize;
                    let b = read_slice(payload, &mut cur, blen)?.to_vec();
                    SnapshotValue::Bytes(b)
                }
                other => return Err(format!("unknown snapshot value tag {other}")),
            };
            if entries.contains_key(&key) {
                return Err(format!("duplicate snapshot key '{key}'"));
            }
            entries.insert(key, val);
        }
        if cur != payload.len() {
            return Err("trailing bytes in snapshot".into());
        }
        Ok(Self { epoch, entries })
    }

    pub fn encode_compressed(&self) -> Vec<u8> {
        crate::rle_codec::encode_rle(&self.encode())
    }

    pub fn decode_compressed(bytes: &[u8], max_output_bytes: usize) -> Result<Self, String> {
        let raw = crate::rle_codec::decode_rle(bytes, max_output_bytes)?;
        Self::decode(&raw)
    }
}

fn read_slice<'a>(buf: &'a [u8], cur: &mut usize, len: usize) -> Result<&'a [u8], String> {
    let end = cur.checked_add(len).ok_or("snapshot length overflow")?;
    if end > buf.len() {
        return Err("unexpected end of snapshot".into());
    }
    let out = &buf[*cur..end];
    *cur = end;
    Ok(out)
}

fn read_u8(buf: &[u8], cur: &mut usize) -> Result<u8, String> {
    Ok(read_slice(buf, cur, 1)?[0])
}

fn read_u32(buf: &[u8], cur: &mut usize) -> Result<u32, String> {
    let raw: [u8; 4] = read_slice(buf, cur, 4)?
        .try_into()
        .map_err(|_| "unexpected end of snapshot".to_owned())?;
    Ok(u32::from_le_bytes(raw))
}

fn read_u64(buf: &[u8], cur: &mut usize) -> Result<u64, String> {
    let raw: [u8; 8] = read_slice(buf, cur, 8)?
        .try_into()
        .map_err(|_| "unexpected end of snapshot".to_owned())?;
    Ok(u64::from_le_bytes(raw))
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_roundtrips_all_f64_bit_patterns() {
        let mut snap = StateSnapshot::new(1);
        snap.insert("nan", SnapshotValue::F64(f64::NAN));
        snap.insert("inf", SnapshotValue::F64(f64::INFINITY));
        snap.insert("neg_inf", SnapshotValue::F64(f64::NEG_INFINITY));
        let decoded = StateSnapshot::decode(&snap.encode()).expect("encode output must decode");
        for key in ["nan", "inf", "neg_inf"] {
            let (SnapshotValue::F64(expected), SnapshotValue::F64(actual)) =
                (&snap.entries[key], &decoded.entries[key])
            else {
                panic!("expected f64 entries");
            };
            assert_eq!(expected.to_bits(), actual.to_bits());
        }
        let compressed = snap.encode_compressed();
        assert!(StateSnapshot::decode_compressed(&compressed, 4096).is_ok());
    }

    #[test]
    fn snapshot_roundtrips_and_rejects_corruption() {
        let mut snap = StateSnapshot::new(7);
        snap.insert("playing", SnapshotValue::Bool(true));
        snap.insert("zoom", SnapshotValue::F64(1.25));
        snap.insert("title", SnapshotValue::Str("Kagari".into()));
        snap.insert("blob", SnapshotValue::Bytes(vec![1, 2, 3, 4]));

        let mut encoded = snap.encode();
        let decoded = StateSnapshot::decode(&encoded).unwrap();
        assert_eq!(decoded, snap);

        // Corrupt one byte and ensure checksum catches it.
        let last = encoded.len() - 1;
        encoded[last] ^= 0xFF;
        assert!(
            StateSnapshot::decode(&encoded)
                .unwrap_err()
                .contains("checksum")
        );

        let compressed = snap.encode_compressed();
        let restored = StateSnapshot::decode_compressed(&compressed, 4096).unwrap();
        assert_eq!(restored, snap);

        // Trailing payload byte with recomputed checksum must be rejected.
        let mut with_trailing = snap.encode();
        with_trailing.push(0);
        let sum = fnv1a_64(&with_trailing[14..]);
        with_trailing[6..14].copy_from_slice(&sum.to_le_bytes());
        assert!(
            StateSnapshot::decode(&with_trailing)
                .unwrap_err()
                .contains("trailing")
        );
    }
}
