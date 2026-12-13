//! Per-Vault self-signed ECDSA P-256 TLS certificate generation, `0600` persistence strictly
//! outside the Vault folder (`<config_dir>/sync/<vault_id>/`), SHA-256 leaf certificate
//! fingerprint calculation, and pinned-TLS `ServerConfig` / `ClientConfig` builders (`ADR-0015`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use chrono::{Datelike, Duration, Timelike, Utc};
use cubby_core::vault::compute_bytes_sha256;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::{DigitallySignedStruct, Error as RustlsError, SignatureScheme};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use subtle::ConstantTimeEq;

const CERT_FILENAME: &str = "cert.pem";
const KEY_FILENAME: &str = "key.pem";
const CERT_PEM_HEADER: &str = "-----BEGIN CERTIFICATE-----";
const CERT_PEM_FOOTER: &str = "-----END CERTIFICATE-----";
const KEY_PEM_HEADER: &str = "-----BEGIN PRIVATE KEY-----";
const KEY_PEM_FOOTER: &str = "-----END PRIVATE KEY-----";

/// Persisted TLS identity for a single Vault (stored strictly in MacBook app config).
#[derive(Clone)]
pub struct VaultTlsIdentity {
    pub cert_der: Vec<u8>,
    pub key_pkcs8_der: Vec<u8>,
    /// Lowercase 64-character SHA-256 hex digest of `cert_der`.
    pub cert_fingerprint: String,
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
}

/// Computes the canonical lowercase 64-character SHA-256 hex fingerprint of a DER-encoded
/// X.509 leaf certificate.
pub fn compute_cert_fingerprint(cert_der: &[u8]) -> String {
    compute_bytes_sha256(cert_der)
}

/// Loads an existing per-Vault TLS certificate + private key from
/// `<config_dir>/sync/<vault_id>/`, or generates and persists a new ECDSA P-256 self-signed
/// X.509 v3 certificate (mode `0600` on Unix) if none exists.
pub fn load_or_create_vault_tls_identity(
    config_dir: &Path,
    vault_id: &str,
) -> Result<VaultTlsIdentity, String> {
    let sync_dir = vault_sync_config_dir(config_dir, vault_id)?;
    ensure_private_dir(&sync_dir)?;

    let cert_path = sync_dir.join(CERT_FILENAME);
    let key_path = sync_dir.join(KEY_FILENAME);

    if cert_path.is_file() && key_path.is_file() {
        let cert_pem = fs::read_to_string(&cert_path)
            .map_err(|e| format!("Failed to read sync TLS certificate: {e}"))?;
        let key_pem = fs::read_to_string(&key_path)
            .map_err(|e| format!("Failed to read sync TLS private key: {e}"))?;
        let cert_der = decode_pem(&cert_pem, CERT_PEM_HEADER, CERT_PEM_FOOTER)?;
        let key_pkcs8_der = decode_pem(&key_pem, KEY_PEM_HEADER, KEY_PEM_FOOTER)?;

        // Verify the loaded keypair is valid and matches a working ServerConfig before returning.
        let identity = VaultTlsIdentity {
            cert_fingerprint: compute_cert_fingerprint(&cert_der),
            cert_der,
            key_pkcs8_der,
            cert_path,
            key_path,
        };
        let _ = build_server_config(&identity)?;
        return Ok(identity);
    }

    let (cert_der, key_pkcs8_der) = generate_self_signed_p256_cert(vault_id)?;
    let cert_pem = encode_pem(&cert_der, CERT_PEM_HEADER, CERT_PEM_FOOTER);
    let key_pem = encode_pem(&key_pkcs8_der, KEY_PEM_HEADER, KEY_PEM_FOOTER);

    write_private_file_atomic(&key_path, key_pem.as_bytes())?;
    write_private_file_atomic(&cert_path, cert_pem.as_bytes())?;

    let identity = VaultTlsIdentity {
        cert_fingerprint: compute_cert_fingerprint(&cert_der),
        cert_der,
        key_pkcs8_der,
        cert_path,
        key_path,
    };
    let _ = build_server_config(&identity)?;
    Ok(identity)
}

/// Builds a `rustls::ServerConfig` backed by the `ring` crypto provider for `identity`.
#[allow(deprecated)]
pub fn build_server_config(identity: &VaultTlsIdentity) -> Result<Arc<rustls::ServerConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cert_chain = vec![CertificateDer::from(identity.cert_der.clone())];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_pkcs8_der.clone()));
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("Failed to configure TLS protocol versions: {e}"))?
        .with_no_client_auth()
        .with_single_cert(cert_chain, key)
        .map_err(|e| format!("Failed to build sync TLS ServerConfig: {e}"))?;
    Ok(Arc::new(config))
}

/// Builds a `rustls::ClientConfig` that pins the peer server's leaf certificate SHA-256
/// fingerprint in constant time while still enforcing full TLS 1.2/1.3 handshake signature
/// verification (never bypassing cryptographic verification, independent of DHCP LAN IPs).
#[allow(deprecated)]
pub fn build_pinned_client_config(expected_cert_fp: &str) -> Result<rustls::ClientConfig, String> {
    let normalized = expected_cert_fp.trim().to_ascii_lowercase();
    if normalized.len() != 64
        || !normalized
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(format!(
            "Invalid expected TLS certificate SHA-256 fingerprint: '{expected_cert_fp}'"
        ));
    }

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedLeafCertVerifier {
        expected_fp_hex: normalized,
        provider: Arc::clone(&provider),
    });

    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("Failed to configure TLS client protocol versions: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(config)
}

#[derive(Debug)]
struct PinnedLeafCertVerifier {
    expected_fp_hex: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedLeafCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let actual_fp = compute_cert_fingerprint(end_entity.as_ref());
        let matches: bool = actual_fp
            .as_bytes()
            .ct_eq(self.expected_fp_hex.as_bytes())
            .into();
        if matches {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::InvalidCertificate(
                rustls::CertificateError::BadSignature,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn vault_sync_config_dir(config_dir: &Path, vault_id: &str) -> Result<PathBuf, String> {
    let trimmed = vault_id.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(format!("Invalid vault_id for sync config path: '{vault_id}'"));
    }
    Ok(config_dir.join("sync").join(trimmed))
}

pub fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create sync config directory {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Failed to set 0700 permissions on {}: {e}", dir.display()))?;
    }
    Ok(())
}

pub fn write_private_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid target path: {}", path.display()))?;
    ensure_private_dir(parent)?;

    let tmp_path = parent.join(format!(".tmp-{}.part", uuid::Uuid::new_v4()));
    let write_res = (|| -> Result<(), String> {
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&tmp_path)
                .map_err(|e| format!("Failed to create private file {}: {e}", tmp_path.display()))?;
            f.write_all(bytes)
                .map_err(|e| format!("Failed to write private file {}: {e}", tmp_path.display()))?;
            f.sync_all()
                .map_err(|e| format!("Failed to sync private file {}: {e}", tmp_path.display()))?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&tmp_path, bytes)
                .map_err(|e| format!("Failed to write file {}: {e}", tmp_path.display()))?;
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to atomically persist {}: {err}",
            path.display()
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Failed to enforce 0600 permissions on {}: {e}", path.display()))?;
    }

    Ok(())
}

fn encode_pem(der: &[u8], header: &str, footer: &str) -> String {
    let b64 = BASE64_STD.encode(der);
    let mut out = String::with_capacity(header.len() + footer.len() + b64.len() + 32);
    out.push_str(header);
    out.push('\n');
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).expect("ascii base64"));
        out.push('\n');
    }
    out.push_str(footer);
    out.push('\n');
    out
}

fn decode_pem(pem: &str, header: &str, footer: &str) -> Result<Vec<u8>, String> {
    let mut in_block = false;
    let mut b64 = String::new();
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed == header {
            in_block = true;
            continue;
        }
        if trimmed == footer {
            break;
        }
        if in_block {
            b64.push_str(trimmed);
        }
    }
    if b64.is_empty() {
        return Err(format!("Missing PEM block '{header}'"));
    }
    BASE64_STD
        .decode(b64.as_bytes())
        .map_err(|e| format!("Invalid PEM base64 payload: {e}"))
}

/// Generates a fresh ECDSA P-256 keypair and self-signed X.509 v3 DER certificate signed with
/// `ecdsa-with-SHA256`, valid for 10 years, carrying `serverAuth` EKU and SANs for
/// `cubby-sync.local`, `localhost`, and `127.0.0.1`.
fn generate_self_signed_p256_cert(vault_id: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let rng = SystemRandom::new();
    let pkcs8_doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|_| "Failed to generate ECDSA P-256 keypair".to_string())?;
    let pkcs8_der = pkcs8_doc.as_ref().to_vec();
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pkcs8_der, &rng)
        .map_err(|_| "Failed to parse generated ECDSA P-256 keypair".to_string())?;
    let pub_key_bytes = key_pair.public_key().as_ref();

    // Serial number: 16 random bytes forced positive (< 0x80 MSB, non-zero).
    let mut serial = [0u8; 16];
    rng.fill(&mut serial)
        .map_err(|_| "Failed to generate random certificate serial".to_string())?;
    serial[0] = (serial[0] & 0x7f) | 0x01;

    // OID 1.2.840.10045.4.3.2 (ecdsa-with-SHA256)
    let sig_alg_id = der_seq(&[der_oid(&[1, 2, 840, 10045, 4, 3, 2])]);

    let cn = format!("Cubby Local Sync ({vault_id})");
    let name = der_x509_cn(&cn);

    let now = Utc::now();
    let not_before = now - Duration::minutes(5);
    let not_after = now + Duration::days(3650);
    let validity = der_seq(&[der_x509_time(&not_before), der_x509_time(&not_after)]);

    // SubjectPublicKeyInfo: SEQUENCE { SEQUENCE { id-ecPublicKey, prime256v1 }, BIT STRING }
    let spki_alg = der_seq(&[
        der_oid(&[1, 2, 840, 10045, 2, 1]),
        der_oid(&[1, 2, 840, 10045, 3, 1, 7]),
    ]);
    let spki = der_seq(&[spki_alg, der_bit_string(pub_key_bytes)]);

    // Extensions: basicConstraints, keyUsage (digitalSignature), extKeyUsage (serverAuth), SAN
    let ext_basic_constraints = der_extension(&[2, 5, 29, 19], true, &der_seq(&[]));
    let ext_key_usage = der_extension(&[2, 5, 29, 15], true, &der_tlv(0x03, &[0x07, 0x80]));
    let ext_eku = der_extension(
        &[2, 5, 29, 37],
        false,
        &der_seq(&[der_oid(&[1, 3, 6, 1, 5, 5, 7, 3, 1])]),
    );
    let ext_san = der_extension(
        &[2, 5, 29, 17],
        false,
        &der_seq(&[
            der_tlv(0x82, b"cubby-sync.local"),
            der_tlv(0x82, b"localhost"),
            der_tlv(0x87, &[127, 0, 0, 1]),
        ]),
    );
    let extensions = der_tlv(
        0xa3,
        &der_seq(&[ext_basic_constraints, ext_key_usage, ext_eku, ext_san]),
    );

    // TBSCertificate
    let version_v3 = der_tlv(0xa0, &der_integer(&[2]));
    let tbs_cert = der_seq(&[
        version_v3,
        der_integer(&serial),
        sig_alg_id.clone(),
        name.clone(),
        validity,
        name,
        spki,
        extensions,
    ]);

    let signature = key_pair
        .sign(&rng, &tbs_cert)
        .map_err(|_| "Failed to sign self-signed TLS certificate".to_string())?;

    let cert_der = der_seq(&[tbs_cert, sig_alg_id, der_bit_string(signature.as_ref())]);
    Ok((cert_der, pkcs8_der))
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 5 + content.len());
    out.push(tag);
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xff {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xffff {
        out.push(0x82);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x84);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
    out.extend_from_slice(content);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_integer(unsigned_be: &[u8]) -> Vec<u8> {
    let mut idx = 0;
    while idx + 1 < unsigned_be.len() && unsigned_be[idx] == 0 {
        idx += 1;
    }
    let slice = &unsigned_be[idx..];
    if slice.first().is_some_and(|&b| b & 0x80 != 0) {
        let mut padded = Vec::with_capacity(slice.len() + 1);
        padded.push(0);
        padded.extend_from_slice(slice);
        der_tlv(0x02, &padded)
    } else {
        der_tlv(0x02, slice)
    }
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(bytes.len() + 1);
    payload.push(0); // 0 unused trailing bits
    payload.extend_from_slice(bytes);
    der_tlv(0x03, &payload)
}

fn der_oid(arcs: &[u32]) -> Vec<u8> {
    assert!(arcs.len() >= 2);
    let mut body = Vec::new();
    body.push((arcs[0] * 40 + arcs[1]) as u8);
    for &arc in &arcs[2..] {
        let mut buf = [0u8; 5];
        let mut n = arc;
        let mut len = 0;
        buf[0] = (n & 0x7f) as u8;
        len += 1;
        n >>= 7;
        while n > 0 {
            buf[len] = ((n & 0x7f) as u8) | 0x80;
            len += 1;
            n >>= 7;
        }
        for i in (0..len).rev() {
            body.push(buf[i]);
        }
    }
    der_tlv(0x06, &body)
}

fn der_x509_cn(cn: &str) -> Vec<u8> {
    let atv = der_seq(&[der_oid(&[2, 5, 4, 3]), der_tlv(0x0c, cn.as_bytes())]);
    let rdn = der_tlv(0x31, &atv);
    der_seq(&[rdn])
}

/// Encodes an X.509 validity timestamp per RFC 5280 §4.1.2.5: `UTCTime` (`0x17`) for years
/// 1950..=2049 and `GeneralizedTime` (`0x18`) for 2050+.
fn der_x509_time(dt: &chrono::DateTime<Utc>) -> Vec<u8> {
    if (1950..=2049).contains(&dt.year()) {
        let s = format!(
            "{:02}{:02}{:02}{:02}{:02}{:02}Z",
            dt.year() % 100,
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second()
        );
        der_tlv(0x17, s.as_bytes())
    } else {
        let s = format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}Z",
            dt.year(),
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second()
        );
        der_tlv(0x18, s.as_bytes())
    }
}

fn der_extension(oid: &[u32], critical: bool, value_der: &[u8]) -> Vec<u8> {
    let mut fields = vec![der_oid(oid)];
    if critical {
        fields.push(der_tlv(0x01, &[0xff]));
    }
    fields.push(der_tlv(0x04, value_der));
    der_seq(&fields)
}
