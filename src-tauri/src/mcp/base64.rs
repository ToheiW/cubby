const ENCODE_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);

    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(ENCODE_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(ENCODE_TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(ENCODE_TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(ENCODE_TABLE[(n & 0x3f) as usize] as char);
    }

    match chunks.remainder() {
        [a] => {
            let n = (*a as u32) << 16;
            out.push(ENCODE_TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(ENCODE_TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push('=');
            out.push('=');
        }
        [a, b] => {
            let n = ((*a as u32) << 16) | ((*b as u32) << 8);
            out.push(ENCODE_TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(ENCODE_TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(ENCODE_TABLE[((n >> 6) & 0x3f) as usize] as char);
            out.push('=');
        }
        _ => {}
    }

    out
}

pub fn decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();

    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if cleaned.len() % 4 != 0 {
        return Err("Invalid base64 length".to_string());
    }

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    for (chunk_idx, chunk) in cleaned.chunks_exact(4).enumerate() {
        let is_last = (chunk_idx + 1) * 4 == cleaned.len();
        let a = decode_val(chunk[0])?;
        let b = decode_val(chunk[1])?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';

        if (pad2 || pad3) && !is_last {
            return Err("Unexpected base64 padding before end of input".to_string());
        }
        if pad2 && !pad3 {
            return Err("Invalid base64 padding".to_string());
        }

        let c = if pad2 { 0 } else { decode_val(chunk[2])? };
        let d = if pad3 { 0 } else { decode_val(chunk[3])? };

        out.push((a << 2) | (b >> 4));
        if !pad2 {
            out.push((b << 4) | (c >> 2));
        }
        if !pad3 {
            out.push((c << 6) | d);
        }
    }

    Ok(out)
}

fn decode_val(byte: u8) -> Result<u8, String> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(format!("Invalid base64 byte: 0x{byte:02x}")),
    }
}
