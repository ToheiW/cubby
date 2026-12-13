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
    decode_with_limit(input, usize::MAX)
}

pub fn decode_with_limit(input: &str, max_decoded_bytes: usize) -> Result<Vec<u8>, String> {
    let mut non_ws_len = 0usize;
    let mut last_two = [0u8; 2];
    for byte in input.bytes() {
        if !byte.is_ascii_whitespace() {
            last_two[0] = last_two[1];
            last_two[1] = byte;
            non_ws_len += 1;
        }
    }

    if non_ws_len == 0 {
        return Ok(Vec::new());
    }
    if non_ws_len % 4 != 0 {
        return Err("Invalid base64 length".to_string());
    }

    let padding = match last_two {
        [b'=', b'='] => 2,
        [_, b'='] => 1,
        _ => 0,
    };
    let decoded_len = (non_ws_len / 4) * 3 - padding;
    if decoded_len > max_decoded_bytes {
        return Err(format!(
            "Base64 payload decodes to {decoded_len} bytes, exceeding the maximum allowed size of {max_decoded_bytes} bytes."
        ));
    }

    let mut out = Vec::with_capacity(decoded_len);
    let mut chunk = [0u8; 4];
    let mut chunk_pos = 0usize;
    let mut processed = 0usize;

    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        chunk[chunk_pos] = byte;
        chunk_pos += 1;
        if chunk_pos < 4 {
            continue;
        }
        chunk_pos = 0;
        processed += 4;
        let is_last = processed == non_ws_len;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_with_limit_enforces_byte_budget_and_roundtrips() {
        let data = b"hello world!";
        let encoded = encode(data);
        assert_eq!(
            decode_with_limit(&encoded, data.len()).expect("at exact limit"),
            data
        );
        let err = decode_with_limit(&encoded, data.len() - 1).expect_err("over limit");
        assert!(err.contains("exceeding the maximum allowed size"));

        // Whitespace and padding handled cleanly
        let padded = encode(b"ab");
        assert_eq!(
            decode_with_limit(&format!("  {padded}\n"), 2).expect("padded exact"),
            b"ab"
        );
        assert!(decode_with_limit(&padded, 1).is_err());
    }
}
