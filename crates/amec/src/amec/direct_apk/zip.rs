//! Minimal ZIP writer used by the Gradle-less APK build (#3354).
//!
//! `aapt2 link` already produces a valid APK container with the manifest and
//! resources. The direct build only needs to add a handful of stored entries
//! (`classes.dex` and `lib/<abi>/*.so`), so this appends new local records and
//! re-emits the central directory instead of pulling in a ZIP crate. Entries
//! are stored uncompressed so `zipalign -P 16` can page-align native libraries.

use std::fs;
use std::path::Path;

const EOCD_SIG: u32 = 0x0605_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;
const MAX_ARCHIVE_BYTES: usize = 512 * 1024 * 1024;
const MAX_ENTRY_BYTES: usize = 256 * 1024 * 1024;

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn le16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn le32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn push16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

struct Eocd {
    offset: usize,
    entries: u16,
    cd_size: u32,
    cd_offset: u32,
    comment: Vec<u8>,
}

fn find_eocd(bytes: &[u8]) -> Result<Eocd, String> {
    if bytes.len() < 22 {
        return Err("APK container is too small to be a ZIP archive".to_owned());
    }
    let min = bytes.len().saturating_sub(22 + u16::MAX as usize);
    let mut index = bytes.len() - 22;
    loop {
        if le32(bytes, index) == EOCD_SIG {
            let comment_len = le16(bytes, index + 20) as usize;
            if index + 22 + comment_len == bytes.len() {
                let entries = le16(bytes, index + 10);
                let cd_size = le32(bytes, index + 12);
                let cd_offset = le32(bytes, index + 16);
                if entries == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
                    return Err("ZIP64 APK containers are not supported by the direct builder".to_owned());
                }
                return Ok(Eocd {
                    offset: index,
                    entries,
                    cd_size,
                    cd_offset,
                    comment: bytes[index + 22..index + 22 + comment_len].to_vec(),
                });
            }
        }
        if index == min {
            return Err("APK container has no ZIP end-of-central-directory record".to_owned());
        }
        index -= 1;
    }
}

struct CentralInfo {
    flags: u16,
    crc: u32,
    size: u32,
    name_len: u16,
    extra_len: u16,
    comment_len: u16,
    external_attrs: u32,
}

fn parse_central(bytes: &[u8], offset: usize) -> Result<CentralInfo, String> {
    if offset + 46 > bytes.len() || le32(bytes, offset) != CENTRAL_SIG {
        return Err("APK central directory is malformed".to_owned());
    }
    Ok(CentralInfo {
        flags: le16(bytes, offset + 8),
        crc: le32(bytes, offset + 16),
        size: le32(bytes, offset + 24),
        name_len: le16(bytes, offset + 28),
        extra_len: le16(bytes, offset + 30),
        comment_len: le16(bytes, offset + 32),
        external_attrs: le32(bytes, offset + 38),
    })
}

fn local_header(name: &[u8], crc: u32, size: u32, flags: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(30 + name.len());
    push32(&mut out, LOCAL_SIG);
    push16(&mut out, 20);
    push16(&mut out, flags);
    push16(&mut out, 0); // stored
    push16(&mut out, 0);
    push16(&mut out, 0x5921); // fixed DOS date: 2024-09-01
    push32(&mut out, crc);
    push32(&mut out, size);
    push32(&mut out, size);
    push16(&mut out, name.len() as u16);
    push16(&mut out, 0);
    out.extend_from_slice(name);
    out
}

fn central_header(name: &[u8], info: &CentralInfo, local_offset: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(46 + name.len());
    push32(&mut out, CENTRAL_SIG);
    push16(&mut out, 0x031E); // made by: Unix, version 3.0
    push16(&mut out, 20);
    push16(&mut out, info.flags);
    push16(&mut out, 0); // stored
    push16(&mut out, 0);
    push16(&mut out, 0x5921);
    push32(&mut out, info.crc);
    push32(&mut out, info.size);
    push32(&mut out, info.size);
    push16(&mut out, info.name_len);
    push16(&mut out, info.extra_len);
    push16(&mut out, info.comment_len);
    push16(&mut out, 0);
    push16(&mut out, 0);
    push32(&mut out, info.external_attrs);
    push32(&mut out, local_offset);
    out.extend_from_slice(name);
    out
}

/// Append stored entries to an existing ZIP archive at `archive`.
///
/// Each tuple is `(archive_path, source_file)`. Existing local entries keep
/// their offsets; the central directory is copied and extended.
pub fn append_stored(
    archive: &Path,
    entries: &[(String, std::path::PathBuf)],
) -> Result<(), String> {
    let original = crate::io_guard::read_bytes_bounded(archive, MAX_ARCHIVE_BYTES)?;
    let eocd = find_eocd(&original)?;
    let cd_end = eocd.cd_offset as usize + eocd.cd_size as usize;
    if cd_end > eocd.offset {
        return Err(format!(
            "{}: central directory overlaps the end record",
            archive.display()
        ));
    }
    let mut file = Vec::with_capacity(original.len() + 64 * 1024);
    file.extend_from_slice(&original[..eocd.cd_offset as usize]);
    let mut new_central = Vec::new();
    for (name, source) in entries {
        let data = crate::io_guard::read_bytes_bounded(source, MAX_ENTRY_BYTES)?;
        if data.len() > u32::MAX as usize {
            return Err(format!("{}: entry exceeds 4 GiB", source.display()));
        }
        let name_bytes = name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            return Err(format!("archive entry name is too long: {name}"));
        }
        let flags = if name.is_ascii() { 0 } else { 0x0800 };
        let crc = crc32(&data);
        let size = data.len() as u32;
        let local_offset = file.len() as u32;
        file.extend_from_slice(&local_header(name_bytes, crc, size, flags));
        file.extend_from_slice(&data);
        let info = CentralInfo {
            flags,
            crc,
            size,
            name_len: name_bytes.len() as u16,
            extra_len: 0,
            comment_len: 0,
            external_attrs: 0,
        };
        new_central.extend_from_slice(&central_header(name_bytes, &info, local_offset));
    }

    let new_cd_offset = file.len() as u32;
    file.extend_from_slice(&original[eocd.cd_offset as usize..cd_end]);
    file.extend_from_slice(&new_central);
    let total_entries = eocd.entries as u32 + entries.len() as u32;
    if total_entries > u16::MAX as u32 {
        return Err("APK has too many ZIP entries for the direct builder".to_owned());
    }
    let cd_size = eocd.cd_size + new_central.len() as u32;
    push32(&mut file, EOCD_SIG);
    push16(&mut file, 0);
    push16(&mut file, 0);
    push16(&mut file, total_entries as u16);
    push16(&mut file, total_entries as u16);
    push32(&mut file, cd_size);
    push32(&mut file, new_cd_offset);
    push16(&mut file, eocd.comment.len() as u16);
    file.extend_from_slice(&eocd.comment);

    fs::write(archive, &file).map_err(|error| format!("{}: {error}", archive.display()))?;
    // Keep the central-directory parse honest so a corrupt append fails here
    // instead of at install time.
    check_central_directory(&file, total_entries as usize)
}

fn check_central_directory(bytes: &[u8], expected_entries: usize) -> Result<(), String> {
    let eocd = find_eocd(bytes)?;
    let mut cursor = eocd.cd_offset as usize;
    let cd_end = cursor + eocd.cd_size as usize;
    let mut count = 0usize;
    while cursor < cd_end {
        let info = parse_central(bytes, cursor)?;
        count += 1;
        cursor += 46 + info.name_len as usize + info.extra_len as usize + info.comment_len as usize;
    }
    if count != expected_entries {
        return Err(format!(
            "APK central directory has {count} entries, expected {expected_entries}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let name_bytes = name.as_bytes();
            let crc = crc32(data);
            let size = data.len() as u32;
            let offset = file.len() as u32;
            file.extend_from_slice(&local_header(name_bytes, crc, size, 0));
            file.extend_from_slice(data);
            let info = CentralInfo {
                flags: 0,
                crc,
                size,
                name_len: name_bytes.len() as u16,
                extra_len: 0,
                comment_len: 0,
                external_attrs: 0,
            };
            central.extend_from_slice(&central_header(name_bytes, &info, offset));
        }
        let cd_offset = file.len() as u32;
        let cd_size = central.len() as u32;
        file.extend_from_slice(&central);
        push32(&mut file, EOCD_SIG);
        push16(&mut file, 0);
        push16(&mut file, 0);
        push16(&mut file, entries.len() as u16);
        push16(&mut file, entries.len() as u16);
        push32(&mut file, cd_size);
        push32(&mut file, cd_offset);
        push16(&mut file, 0);
        file
    }

    fn entry_names(bytes: &[u8]) -> Vec<String> {
        let eocd = find_eocd(bytes).expect("eocd");
        let mut cursor = eocd.cd_offset as usize;
        let end = cursor + eocd.cd_size as usize;
        let mut names = Vec::new();
        while cursor < end {
            let info = parse_central(bytes, cursor).expect("central entry");
            let name_start = cursor + 46;
            let name = String::from_utf8(
                bytes[name_start..name_start + info.name_len as usize].to_vec(),
            )
            .unwrap();
            names.push(name);
            cursor =
                name_start + info.name_len as usize + info.extra_len as usize + info.comment_len as usize;
        }
        names
    }

    #[test]
    fn append_stored_keeps_original_entries_and_adds_new_ones() {
        let dir = std::env::temp_dir().join(format!("amec_zip_append_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("base.apk");
        fs::write(&archive, make_zip(&[("AndroidManifest.xml", b"manifest")])).unwrap();
        let dex = dir.join("classes.dex");
        fs::write(&dex, b"dex-bytes").unwrap();
        let so = dir.join("libfoo.so");
        fs::write(&so, b"elf-bytes").unwrap();

        append_stored(
            &archive,
            &[
                ("classes.dex".to_owned(), dex.clone()),
                ("lib/arm64-v8a/libfoo.so".to_owned(), so.clone()),
            ],
        )
        .expect("append succeeds");

        let bytes = fs::read(&archive).unwrap();
        let names = entry_names(&bytes);
        assert_eq!(
            names,
            vec![
                "AndroidManifest.xml".to_owned(),
                "classes.dex".to_owned(),
                "lib/arm64-v8a/libfoo.so".to_owned()
            ]
        );
        let eocd = find_eocd(&bytes).unwrap();
        assert_eq!(eocd.entries, 3);
        // Stored entries are byte-identical in the archive.
        assert!(bytes.windows(9).any(|window| window == b"dex-bytes"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crc32_matches_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn append_rejects_non_zip_input() {
        let dir = std::env::temp_dir().join(format!("amec_zip_bad_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("base.apk");
        fs::write(&archive, b"not a zip").unwrap();
        let err = append_stored(&archive, &[]).unwrap_err();
        assert!(err.contains("too small") || err.contains("end-of-central-directory"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
