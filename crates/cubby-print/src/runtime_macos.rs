use crate::cups::{parse_lpstat_queue_state, validate_cups_queue};
use crate::error::PrintError;
use crate::preset::{is_sensitive_key, REDACTED_OPTION_KEYS};
use crate::runtime::PrintRuntime;
use crate::types::{CupsQueueState, OfficeConvertRequest, OfficeConverterTool};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Maximum IPP HTTP response size (1 MiB) to guard against unbounded reads.
pub const MAX_IPP_RESPONSE_BYTES: usize = 1024 * 1024;

/// Production macOS implementation of [`PrintRuntime`] using CUPS (`lp`/`lpstat`),
/// raw HTTP/1.1 IPP over TCP, macOS custom print preset plists, and LibreOffice/iWork converters.
#[derive(Debug, Clone, Default)]
pub struct MacOsPrintRuntime;

impl MacOsPrintRuntime {
    pub fn new() -> Self {
        Self
    }

    /// Returns the macOS Preferences plist path for a CUPS queue's saved custom print presets.
    pub fn preset_plist_path(cups_queue: &str) -> Option<PathBuf> {
        validate_cups_queue(cups_queue).ok()?;
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Preferences")
                .join(format!(
                    "com.apple.print.custompresets.forprinter.{cups_queue}.plist"
                )),
        )
    }
}

impl PrintRuntime for MacOsPrintRuntime {
    fn submit_cups_job(
        &self,
        queue: &str,
        args: &[String],
        file_path: &Path,
    ) -> Result<String, PrintError> {
        validate_cups_queue(queue)?;
        let output = Command::new("/usr/bin/lp")
            .arg("-d")
            .arg(queue)
            .args(args)
            .arg("--")
            .arg(file_path)
            .output()
            .map_err(|e| PrintError::Cups(format!("failed to invoke lp: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let detail = if stderr.is_empty() {
                format!("lp exited with status {}", output.status)
            } else {
                scrub_lp_stderr(&stderr, args)
            };
            // Intentionally do NOT include `args` in the error message and scrub stderr so
            // encrypted preset keys never leak.
            return Err(PrintError::Cups(detail));
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError> {
        let output = Command::new("/usr/bin/lpstat")
            .arg("-e")
            .output()
            .map_err(|e| PrintError::Cups(format!("failed to invoke lpstat: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(PrintError::Cups(if stderr.is_empty() {
                format!("lpstat exited with status {}", output.status)
            } else {
                stderr
            }));
        }

        let queues = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        Ok(queues)
    }

    fn query_cups_queue_state(&self, cups_queue: &str) -> Result<Option<CupsQueueState>, PrintError> {
        validate_cups_queue(cups_queue)?;
        let Ok(p_out) = Command::new("/usr/bin/lpstat")
            .env("LC_ALL", "C")
            .arg("-p")
            .arg(cups_queue)
            .output()
        else {
            return Ok(None);
        };

        let p_stdout = String::from_utf8_lossy(&p_out.stdout).into_owned();
        let p_stderr = String::from_utf8_lossy(&p_out.stderr).into_owned();
        if !p_out.status.success() {
            return Ok(parse_lpstat_queue_state(
                cups_queue,
                false,
                &p_stdout,
                &p_stderr,
                false,
                "",
            ));
        }

        let (a_success, a_stdout) = match Command::new("/usr/bin/lpstat")
            .env("LC_ALL", "C")
            .arg("-a")
            .arg(cups_queue)
            .output()
        {
            Ok(a_out) => (
                a_out.status.success(),
                String::from_utf8_lossy(&a_out.stdout).into_owned(),
            ),
            Err(_) => (false, String::new()),
        };

        Ok(parse_lpstat_queue_state(
            cups_queue,
            true,
            &p_stdout,
            &p_stderr,
            a_success,
            &a_stdout,
        ))
    }

    fn send_ipp_request(
        &self,
        ipp_uri: &str,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        let endpoint = parse_ipp_endpoint(ipp_uri)?;
        let addrs: Vec<_> = format!("{}:{}", endpoint.host, endpoint.port)
            .to_socket_addrs()
            .map_err(|e| PrintError::Ipp(format!("DNS/address lookup failed: {e}")))?
            .collect();

        let Some(first_addr) = addrs.first().copied() else {
            return Err(PrintError::Ipp(format!(
                "no socket addresses resolved for {}",
                endpoint.host
            )));
        };

        let mut stream = TcpStream::connect_timeout(&first_addr, timeout)
            .map_err(|e| PrintError::Ipp(format!("connect failed: {e}")))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

        let request_head = format!(
            "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            endpoint.path,
            endpoint.host,
            endpoint.port,
            body.len()
        );
        stream
            .write_all(request_head.as_bytes())
            .and_then(|_| stream.write_all(body))
            .and_then(|_| stream.flush())
            .map_err(|e| PrintError::Ipp(format!("write failed: {e}")))?;

        let mut raw_response = Vec::new();
        stream
            .take((MAX_IPP_RESPONSE_BYTES as u64) + 1)
            .read_to_end(&mut raw_response)
            .map_err(|e| PrintError::Ipp(format!("read failed: {e}")))?;
        if raw_response.len() > MAX_IPP_RESPONSE_BYTES {
            return Err(PrintError::Ipp(format!(
                "IPP response exceeded maximum size of {MAX_IPP_RESPONSE_BYTES} bytes"
            )));
        }

        extract_http_response_body(&raw_response)
    }

    fn read_preset_plist(&self, cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
        validate_cups_queue(cups_queue)?;
        let Some(path) = Self::preset_plist_path(cups_queue) else {
            return Ok(None);
        };
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(PrintError::Io(err)),
        }
    }

    fn probe_office_converter(&self, tool: OfficeConverterTool) -> Option<PathBuf> {
        match tool {
            OfficeConverterTool::LibreOffice => {
                let mac_bundle = PathBuf::from("/Applications/LibreOffice.app/Contents/MacOS/soffice");
                if mac_bundle.is_file() {
                    return Some(mac_bundle);
                }
                if let Ok(path_var) = std::env::var("PATH") {
                    for dir in std::env::split_paths(&path_var) {
                        let candidate = dir.join("soffice");
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
                None
            }
            OfficeConverterTool::ApplePages => {
                let p = PathBuf::from("/Applications/Pages.app");
                p.exists().then_some(p)
            }
            OfficeConverterTool::AppleKeynote => {
                let p = PathBuf::from("/Applications/Keynote.app");
                p.exists().then_some(p)
            }
            OfficeConverterTool::AppleNumbers => {
                let p = PathBuf::from("/Applications/Numbers.app");
                p.exists().then_some(p)
            }
        }
    }

    fn run_office_converter(&self, request: &OfficeConvertRequest) -> Result<(), PrintError> {
        match request.tool {
            OfficeConverterTool::LibreOffice => {
                let soffice = request
                    .tool_path
                    .clone()
                    .or_else(|| self.probe_office_converter(OfficeConverterTool::LibreOffice))
                    .ok_or_else(|| {
                        PrintError::OfficeConversion("LibreOffice (soffice) is not installed".into())
                    })?;

                let out_dir = request.output_pdf_path.parent().ok_or_else(|| {
                    PrintError::OfficeConversion("output PDF path has no parent directory".into())
                })?;
                fs::create_dir_all(out_dir)?;

                // Stage soffice output into a unique per-invocation directory inside `out_dir`
                // so concurrent conversions with identical file stems never collide and the
                // rename to `request.output_pdf_path` stays on the same filesystem.
                let staging_dir = out_dir.join(format!(".lo-stage-{}", uuid::Uuid::new_v4()));
                fs::create_dir_all(&staging_dir)?;

                let safe_input_path = match fs::canonicalize(&request.input_path) {
                    Ok(canonical) => canonical,
                    Err(_) => {
                        if request
                            .input_path
                            .to_str()
                            .is_some_and(|s| s.starts_with('-'))
                        {
                            return Err(PrintError::OfficeConversion(
                                "input path must not start with '-'".into(),
                            ));
                        }
                        request.input_path.clone()
                    }
                };

                let profile_dir = std::env::temp_dir()
                    .join(format!("cubby-lo-profile-{}", uuid::Uuid::new_v4()));
                let profile_arg = format!("-env:UserInstallation=file://{}", profile_dir.display());

                let output = Command::new(&soffice)
                    .arg(&profile_arg)
                    .arg("--headless")
                    .arg("--norestore")
                    .arg("--convert-to")
                    .arg("pdf")
                    .arg("--outdir")
                    .arg(&staging_dir)
                    .arg(&safe_input_path)
                    .output();

                let _ = fs::remove_dir_all(&profile_dir);

                let output = match output {
                    Ok(o) => o,
                    Err(e) => {
                        let _ = fs::remove_dir_all(&staging_dir);
                        return Err(PrintError::OfficeConversion(format!(
                            "failed to launch soffice: {e}"
                        )));
                    }
                };

                if !output.status.success() {
                    let _ = fs::remove_dir_all(&staging_dir);
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    return Err(PrintError::OfficeConversion(if stderr.is_empty() {
                        format!("soffice exited with status {}", output.status)
                    } else {
                        stderr
                    }));
                }

                let stem = safe_input_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("output");
                let produced = staging_dir.join(format!("{stem}.pdf"));
                let move_result = if produced.is_file() {
                    fs::rename(&produced, &request.output_pdf_path)
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "soffice completed without producing a PDF",
                    ))
                };
                let _ = fs::remove_dir_all(&staging_dir);

                move_result.map_err(|e| {
                    PrintError::OfficeConversion(format!(
                        "failed to finalize soffice PDF output: {e}"
                    ))
                })?;
                Ok(())
            }
            OfficeConverterTool::ApplePages
            | OfficeConverterTool::AppleKeynote
            | OfficeConverterTool::AppleNumbers => {
                let app_name = match request.tool {
                    OfficeConverterTool::ApplePages => "Pages",
                    OfficeConverterTool::AppleKeynote => "Keynote",
                    OfficeConverterTool::AppleNumbers => "Numbers",
                    OfficeConverterTool::LibreOffice => unreachable!(),
                };
                if let Some(parent) = request.output_pdf_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let script = format!(
                    r#"on run argv
    set inPath to POSIX file (item 1 of argv)
    set outPath to POSIX file (item 2 of argv)
    tell application "{app_name}"
        set doc to open inPath
        export doc to outPath as PDF
        close doc saving no
    end tell
end run"#
                );
                let output = Command::new("/usr/bin/osascript")
                    .arg("-e")
                    .arg(&script)
                    .arg("--")
                    .arg(&request.input_path)
                    .arg(&request.output_pdf_path)
                    .output()
                    .map_err(|e| {
                        PrintError::OfficeConversion(format!("failed to invoke osascript: {e}"))
                    })?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    return Err(PrintError::OfficeConversion(if stderr.is_empty() {
                        format!("{app_name} export exited with status {}", output.status)
                    } else {
                        stderr
                    }));
                }
                if !request.output_pdf_path.is_file() {
                    return Err(PrintError::OfficeConversion(format!(
                        "{app_name} export completed without producing a PDF"
                    )));
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct IppEndpoint {
    host: String,
    port: u16,
    path: String,
}

/// Validates an IPP/HTTP endpoint URI against header injection, userinfo, fragments, and malformed hosts.
pub fn validate_ipp_uri(uri: &str) -> Result<(), PrintError> {
    parse_ipp_endpoint(uri).map(|_| ())
}

/// Redacts sensitive Konica Minolta `key=value` tokens and exact secret values from `/usr/bin/lp` stderr.
pub(crate) fn scrub_lp_stderr(stderr: &str, args: &[String]) -> String {
    let mut scrubbed = stderr.to_string();

    // 1. Replace any exact sensitive values passed in `args` (`-o Key=Value` or `Key=Value`).
    for arg in args {
        if let Some((key, value)) = arg.split_once('=') {
            if is_sensitive_key(key.trim()) && !value.is_empty() {
                scrubbed = scrubbed.replace(value, "[REDACTED]");
            }
        }
    }

    // 2. Redact any `key=value` token matching REDACTED_OPTION_KEYS (case-insensitive).
    for &sensitive_key in REDACTED_OPTION_KEYS {
        let lower_key = format!("{}=", sensitive_key.to_ascii_lowercase());
        let mut search_from = 0usize;
        while search_from < scrubbed.len() {
            let lower_slice = scrubbed[search_from..].to_ascii_lowercase();
            let Some(rel_pos) = lower_slice.find(&lower_key) else {
                break;
            };
            let match_start = search_from + rel_pos;
            let val_start = match_start + lower_key.len();
            let val_end = scrubbed[val_start..]
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '\'' | '"' | ',' | ';' | ')' | ']' | '}')
                })
                .map(|off| val_start + off)
                .unwrap_or(scrubbed.len());

            if &scrubbed[val_start..val_end] != "[REDACTED]" {
                scrubbed.replace_range(val_start..val_end, "[REDACTED]");
                search_from = val_start + "[REDACTED]".len();
            } else {
                search_from = val_end;
            }
        }
    }

    scrubbed
}

fn parse_ipp_endpoint(uri: &str) -> Result<IppEndpoint, PrintError> {
    if uri.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(PrintError::Ipp(
            "IPP URI must not contain whitespace or control characters".to_string(),
        ));
    }
    if uri.contains('@') || uri.contains('#') {
        return Err(PrintError::Ipp(
            "IPP URI must not contain '@' userinfo or '#' fragments".to_string(),
        ));
    }

    let without_scheme = uri
        .strip_prefix("http://")
        .or_else(|| uri.strip_prefix("ipp://"))
        .ok_or_else(|| {
            PrintError::Ipp(format!(
                "unsupported IPP URI scheme (expected http:// or ipp://): {uri}"
            ))
        })?;

    let (authority, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/ipp"),
    };

    if authority.is_empty() {
        return Err(PrintError::Ipp(format!("missing host in IPP URI: {uri}")));
    }

    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            if h.is_empty() {
                return Err(PrintError::Ipp(format!("missing host in IPP URI: {uri}")));
            }
            let parsed_port: u16 = p
                .parse()
                .map_err(|_| PrintError::Ipp(format!("invalid port in IPP URI: {uri}")))?;
            if parsed_port == 0 {
                return Err(PrintError::Ipp(format!("invalid port 0 in IPP URI: {uri}")));
            }
            (h.to_string(), parsed_port)
        }
        None => (authority.to_string(), 631),
    };

    if host.is_empty() {
        return Err(PrintError::Ipp(format!("missing host in IPP URI: {uri}")));
    }

    Ok(IppEndpoint {
        host,
        port,
        path: path.to_string(),
    })
}

fn extract_http_response_body(raw: &[u8]) -> Result<Vec<u8>, PrintError> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| PrintError::Ipp("malformed HTTP response (missing header separator)".into()))?;

    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| PrintError::Ipp("empty HTTP response".into()))?;
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| PrintError::Ipp(format!("invalid HTTP status line: {status_line}")))?;

    if !(200..300).contains(&status_code) {
        return Err(PrintError::Ipp(format!(
            "HTTP {status_code} returned from IPP endpoint"
        )));
    }

    let is_chunked = lines.any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });

    let body = &raw[header_end + 4..];
    if is_chunked {
        decode_chunked_body(body)
    } else {
        Ok(body.to_vec())
    }
}

fn decode_chunked_body(mut data: &[u8]) -> Result<Vec<u8>, PrintError> {
    let mut out = Vec::new();
    loop {
        let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_str = std::str::from_utf8(&data[..crlf])
            .map_err(|_| PrintError::Ipp("invalid chunked size header".into()))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_size = usize::from_str_radix(size_str, 16)
            .map_err(|_| PrintError::Ipp(format!("invalid chunk size '{size_str}'")))?;
        data = &data[crlf + 2..];
        if chunk_size == 0 {
            break;
        }
        if data.len() < chunk_size {
            return Err(PrintError::Ipp("truncated chunked HTTP body".into()));
        }
        out.extend_from_slice(&data[..chunk_size]);
        data = &data[chunk_size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_and_ipp_endpoints() {
        assert_eq!(
            parse_ipp_endpoint("http://192.168.48.255:631/ipp").unwrap(),
            IppEndpoint {
                host: "192.168.48.255".into(),
                port: 631,
                path: "/ipp".into(),
            }
        );
        assert_eq!(
            parse_ipp_endpoint("ipp://192.168.48.255/ipp").unwrap(),
            IppEndpoint {
                host: "192.168.48.255".into(),
                port: 631,
                path: "/ipp".into(),
            }
        );
    }

    #[test]
    fn extracts_plain_and_chunked_http_bodies() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: 4\r\n\r\n\x02\x00\x00\x00";
        assert_eq!(extract_http_response_body(plain).unwrap(), vec![2, 0, 0, 0]);

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n\x02\x00\r\n2\r\n\x00\x00\r\n0\r\n\r\n";
        assert_eq!(
            extract_http_response_body(chunked).unwrap(),
            vec![2, 0, 0, 0]
        );
    }

    #[test]
    fn rejects_malformed_and_injected_ipp_endpoints() {
        for bad in [
            "http://192.168.1.1:631/ipp\r\nX-Injected: true",
            "http://192.168.1.1:631/ipp\nEvil: 1",
            "http://192.168.1.1:631/ipp with space",
            "http://user@192.168.1.1:631/ipp",
            "http://192.168.1.1:631/ipp#frag",
            "http://:631/ipp",
            "http://192.168.1.1:0/ipp",
            "http://192.168.1.1\0:631/ipp",
        ] {
            assert!(
                parse_ipp_endpoint(bad).is_err(),
                "expected parse_ipp_endpoint to reject {bad:?}"
            );
        }
    }

    #[test]
    fn scrubs_sensitive_keys_and_values_from_lp_stderr() {
        let args = vec![
            "-o".to_string(),
            "UserName=teacher01".to_string(),
            "-o".to_string(),
            "SecureKey=TOP_SECRET_AES_TOKEN".to_string(),
            "-o".to_string(),
            "SectionKey=SEC_999".to_string(),
        ];
        let stderr = "lp: invalid option SecureKey=TOP_SECRET_AES_TOKEN; bad value TOP_SECRET_AES_TOKEN; sectionkey=OTHER_VAL and UserName=teacher01";
        let scrubbed = scrub_lp_stderr(stderr, &args);
        assert!(!scrubbed.contains("TOP_SECRET_AES_TOKEN"));
        assert!(!scrubbed.contains("OTHER_VAL"));
        assert!(scrubbed.contains("[REDACTED]"));
        assert!(scrubbed.contains("UserName=teacher01"));
    }

    #[test]
    fn preset_plist_path_rejects_traversal_queues() {
        assert!(MacOsPrintRuntime::preset_plist_path("../evil").is_none());
        assert!(MacOsPrintRuntime::preset_plist_path("a/b").is_none());
        assert!(MacOsPrintRuntime::preset_plist_path("-dash").is_none());
        assert!(MacOsPrintRuntime::preset_plist_path(".dot").is_none());
        assert!(MacOsPrintRuntime::preset_plist_path("has space").is_none());
        assert!(MacOsPrintRuntime::preset_plist_path("").is_none());
    }
}
