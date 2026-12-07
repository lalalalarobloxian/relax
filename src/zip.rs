//! Minimal pure-Rust ZIP writer (STORE, no compression). Zero-dep. Honest: valid ZIP, no deflate.
//! Used to export legally-downloadable tracks + a manifest. Not a ripper; only sources you're licensed to keep.

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 { c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }; }
        table[i as usize] = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data { crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8); }
    crc ^ 0xFFFF_FFFF
}

pub fn crc32_of(data: &[u8]) -> u32 { crc32(data) }

/// Streaming CRC32 + size for a file on disk (constant memory).
pub fn crc32_file(path: &std::path::Path) -> Result<(u32, u64), String> {
    use std::io::Read as _;
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 { c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }; }
        table[i as usize] = c;
    }
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut crc = 0xFFFF_FFFFu32;
    let mut total: u64 = 0;
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        total += n as u64;
        for &b in &buf[..n] { crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8); }
    }
    Ok((crc ^ 0xFFFF_FFFF, total))
}

pub fn zip_store(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();

    for (name, data) in files {
        let name_b = name.as_bytes();
        let crc = crc32(data);
        let offset = out.len() as u32;
        // local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());      // version needed
        out.extend_from_slice(&0u16.to_le_bytes());       // flags
        out.extend_from_slice(&0u16.to_le_bytes());       // method = store
        out.extend_from_slice(&0u16.to_le_bytes());       // time
        out.extend_from_slice(&0x21u16.to_le_bytes());    // date (1980-01-01)
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // compressed size
        out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // uncompressed size
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());       // extra len
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);

        // central directory entry
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());  // version made by
        central.extend_from_slice(&20u16.to_le_bytes());  // version needed
        central.extend_from_slice(&0u16.to_le_bytes());   // flags
        central.extend_from_slice(&0u16.to_le_bytes());   // method
        central.extend_from_slice(&0u16.to_le_bytes());   // time
        central.extend_from_slice(&0x21u16.to_le_bytes());// date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());   // extra
        central.extend_from_slice(&0u16.to_le_bytes());   // comment
        central.extend_from_slice(&0u16.to_le_bytes());   // disk
        central.extend_from_slice(&0u16.to_le_bytes());   // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes());   // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);

    // end of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());           // disk
    out.extend_from_slice(&0u16.to_le_bytes());           // cd disk
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());           // comment len
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn produces_zip_signature() {
        let z = zip_store(&[("a.txt".to_string(), b"hello".to_vec()), ("b.txt".to_string(), b"world".to_vec())]);
        assert_eq!(&z[0..4], &[0x50, 0x4b, 0x03, 0x04]); // PK\x03\x04
        assert!(z.windows(4).any(|w| w == [0x50, 0x4b, 0x05, 0x06])); // EOCD
    }
    #[test]
    fn crc_known() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
