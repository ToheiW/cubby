//! Pinned-TLS `rustls::ClientConfig` builder for LAN / Tailscale peer sync (`ADR-0015`).
//!
//! Verifies the MacBook's leaf certificate SHA-256 fingerprint in constant time (`subtle`) while
//! enforcing full TLS 1.2 / 1.3 cryptographic handshake signature verification, independent of
//! rotating DHCP LAN IP addresses or Bonjour hostnames.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use cubby_core::vault::compute_bytes_sha256;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::{DigitallySignedStruct, Error as RustlsError, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use subtle::ConstantTimeEq;

use crate::error::CubbyFfiError;

/// Normalizes and validates a 64-character lowercase SHA-256 hex certificate fingerprint.
pub fn normalize_cert_fingerprint(raw: &str) -> Result<String, CubbyFfiError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.len() != 64
        || !normalized
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(CubbyFfiError::Validation {
            message: format!("Invalid TLS certificate SHA-256 fingerprint: '{raw}'"),
        });
    }
    Ok(normalized)
}

/// Builds a `rustls::ClientConfig` pinning the peer server's leaf certificate SHA-256 digest
/// in constant time while preserving full TLS 1.2/1.3 handshake signature verification.
///
/// Returns `(client_config, pin_mismatch_flag)` so callers can classify TLS pin rejections
/// deterministically as [`CubbyFfiError::TlsPinMismatch`].
#[allow(deprecated)]
pub fn build_pinned_client_config(
    expected_cert_fingerprint: &str,
) -> Result<(rustls::ClientConfig, Arc<AtomicBool>), CubbyFfiError> {
    let normalized = normalize_cert_fingerprint(expected_cert_fingerprint)?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let pin_mismatch = Arc::new(AtomicBool::new(false));
    let verifier = Arc::new(PinnedLeafCertVerifier {
        expected_fp_hex: normalized,
        provider: Arc::clone(&provider),
        pin_mismatch: Arc::clone(&pin_mismatch),
    });

    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Failed to configure TLS client protocol versions: {e}"),
        })?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok((config, pin_mismatch))
}

#[derive(Debug)]
struct PinnedLeafCertVerifier {
    expected_fp_hex: String,
    provider: Arc<CryptoProvider>,
    pin_mismatch: Arc<AtomicBool>,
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
            self.pin_mismatch.store(false, Ordering::SeqCst);
            Ok(ServerCertVerified::assertion())
        } else {
            self.pin_mismatch.store(true, Ordering::SeqCst);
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

fn compute_cert_fingerprint(cert_der: &[u8]) -> String {
    compute_bytes_sha256(cert_der)
}
