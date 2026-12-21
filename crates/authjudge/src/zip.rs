//! Just enough of the zip format: a reader for the export the server returns
//! (stored and deflated entries, sizes from the central directory) and a
//! writer for the reference stub (stored entries).

use std::io::Read;

fn u16le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(
        b.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn u32le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The entries of a zip archive: (name, contents).
pub fn read(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let eocd = (0..data.len().saturating_sub(21))
        .rev()
        .find(|&i| data[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or("no end of central directory: not a zip archive")?;
    let count = u16le(data, eocd + 10).ok_or("truncated")? as usize;
    let mut at = u32le(data, eocd + 16).ok_or("truncated")? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if u32le(data, at) != Some(0x0201_4b50) {
            return Err("bad central directory entry".into());
        }
        let method = u16le(data, at + 10).ok_or("truncated")?;
        let csize = u32le(data, at + 20).ok_or("truncated")? as usize;
        let usize_ = u32le(data, at + 24).ok_or("truncated")? as usize;
        let nlen = u16le(data, at + 28).ok_or("truncated")? as usize;
        let elen = u16le(data, at + 30).ok_or("truncated")? as usize;
        let clen = u16le(data, at + 32).ok_or("truncated")? as usize;
        let local = u32le(data, at + 42).ok_or("truncated")? as usize;
        let name = String::from_utf8_lossy(data.get(at + 46..at + 46 + nlen).ok_or("truncated")?)
            .into_owned();
        at += 46 + nlen + elen + clen;
        if u32le(data, local) != Some(0x0403_4b50) {
            return Err(format!("bad local header for {name}"));
        }
        let lnlen = u16le(data, local + 26).ok_or("truncated")? as usize;
        let lelen = u16le(data, local + 28).ok_or("truncated")? as usize;
        let start = local + 30 + lnlen + lelen;
        let raw = data.get(start..start + csize).ok_or("truncated entry")?;
        let contents = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::with_capacity(usize_);
                flate2::read::DeflateDecoder::new(raw)
                    .read_to_end(&mut v)
                    .map_err(|e| format!("{name}: {e}"))?;
                v
            }
            m => return Err(format!("{name}: compression method {m} not supported")),
        };
        if !name.ends_with('/') {
            out.push((name, contents));
        }
    }
    Ok(out)
}

/// A zip archive of stored entries.
pub fn write(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc = crc.sum();
        let offset = out.len() as u32;
        let n = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(n);
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(n.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 12]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_archives_read_back() {
        let entries = vec![
            ("a.drawio".to_owned(), b"<mxfile/>".to_vec()),
            ("images/x".to_owned(), vec![0, 1, 2, 255]),
        ];
        assert_eq!(read(&write(&entries)).unwrap(), entries);
    }
}
