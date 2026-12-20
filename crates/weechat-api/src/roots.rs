//! The system's trusted root certificates, for rustls.
//!
//! On Linux they come from `rustls-native-certs` (the OpenSSL locations). Android keeps its
//! CAs elsewhere, one PEM file per certificate, which `rustls-native-certs` does not know
//! (it only finds Termux's bundle): [`system_roots`] reads those directories there. Wherever
//! none can be read (a minimal container, a distribution keeping them elsewhere), the Mozilla
//! set bundled with Blether is used instead.

use std::sync::{Arc, OnceLock};

use rustls::RootCertStore;
#[cfg(any(target_os = "android", test))]
use rustls::pki_types::CertificateDer;
#[cfg(any(target_os = "android", test))]
use rustls::pki_types::pem::PemObject;

/// Where Android keeps its trusted CAs: the Conscrypt APEX (Android 14 and later, updated
/// through Play system updates) first, then the system image.
#[cfg(target_os = "android")]
const ANDROID_CA_DIRS: &[&str] = &["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts"];

/// The trusted root certificates (empty if none can be found), read once per process: every
/// TLS connection (each reconnection attempt too) uses them, and reading hundreds of PEM
/// files each time is slow. Certificates installed meanwhile count from the next start.
pub fn system_roots() -> Arc<RootCertStore> {
    static ROOTS: OnceLock<Arc<RootCertStore>> = OnceLock::new();
    ROOTS.get_or_init(|| Arc::new(load_system_roots())).clone()
}

fn load_system_roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    #[cfg(target_os = "android")]
    {
        for dir in ANDROID_CA_DIRS {
            roots.add_parsable_certificates(certs_in_dir(std::path::Path::new(dir)));
            if !roots.is_empty() {
                break;
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let native = rustls_native_certs::load_native_certs();
        for e in &native.errors {
            tracing::warn!("system CA certificates: {e}");
        }
        for cert in native.certs {
            let _ = roots.add(cert);
        }
    }
    or_bundled(roots)
}

/// `roots`, or the bundled Mozilla set if it is empty.
fn or_bundled(mut roots: RootCertStore) -> RootCertStore {
    if roots.is_empty() {
        tracing::warn!("no system CA certificates found; using the bundled ones");
        roots.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    }
    roots
}

/// The certificates in the PEM files of a directory (Android's format: one certificate per
/// file, followed by a text dump of it, which the PEM reader skips).
#[cfg(any(target_os = "android", test))]
fn certs_in_dir(dir: &std::path::Path) -> Vec<CertificateDer<'static>> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .filter_map(|e| std::fs::read(e.ok()?.path()).ok())
        .flat_map(|bytes| CertificateDer::pem_slice_iter(&bytes).filter_map(Result::ok).collect::<Vec<_>>())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_system_roots_means_the_bundled_ones() {
        assert!(or_bundled(RootCertStore::empty()).len() > 100);
        let mut one = RootCertStore::empty();
        one.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS[..1].iter().cloned());
        assert_eq!(or_bundled(one).len(), 1, "the system's, when there are some");
    }

    /// A certificate as Android stores it: PEM, then `openssl x509 -text` output.
    #[test]
    fn reads_android_style_ca_files() {
        use base64::Engine;
        let dir = tempfile::tempdir().unwrap();
        let der = webpki_root_certs::TLS_SERVER_ROOT_CERTS[0].clone();
        let b64 = base64::engine::general_purpose::STANDARD.encode(der.as_ref());
        let lines: Vec<&str> = b64.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap()).collect();
        let file = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\nCertificate:\n    Data:\n        Version: 3 (0x2)\n",
            lines.join("\n")
        );
        std::fs::write(dir.path().join("5ad8a5d6.0"), file).unwrap();
        std::fs::write(dir.path().join("README"), "not a certificate").unwrap();
        let certs = certs_in_dir(dir.path());
        assert_eq!(certs.len(), 1);
        assert_eq!(certs[0].as_ref(), der.as_ref());
        assert!(certs_in_dir(&dir.path().join("missing")).is_empty());
    }
}
