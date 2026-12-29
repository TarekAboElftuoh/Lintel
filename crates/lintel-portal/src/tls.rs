//! A short-lived, non-CA ECDSA P-256 leaf bound to one IP, served over TLS 1.3.

use std::net::IpAddr;
use std::sync::Arc;

use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, SanType,
};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroize;

use crate::PortalError;

/// Tolerated clock skew of the browser's device.
const BACKDATE: Duration = Duration::hours(1);
/// Lifetime from now; with `BACKDATE` the total stays under 30 days.
const LIFETIME: Duration = Duration::days(29);

/// Server TLS identity for one IP. The private key lives only in memory.
pub struct PortalTls {
    config: Arc<ServerConfig>,
    certificate: CertificateDer<'static>,
    ip: IpAddr,
    expires: OffsetDateTime,
}

impl PortalTls {
    pub fn mint(ip: IpAddr) -> Result<Self, PortalError> {
        let now = OffsetDateTime::now_utc();
        let mut key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, "Lintel portal");
        let mut params = CertificateParams::default();
        params.distinguished_name = name;
        params.subject_alt_names = vec![SanType::IpAddress(ip)];
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.not_before = now - BACKDATE;
        params.not_after = now + LIFETIME;
        let certificate = params.self_signed(&key)?.der().clone();
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        key.zeroize();

        // The audit mandates `ring`; rustls 0.23 deprecates it for lacking
        // post-quantum key exchange.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(vec![certificate.clone()], key_der)?;
        config.max_early_data_size = 0;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self {
            config: Arc::new(config),
            certificate,
            ip,
            expires: params.not_after,
        })
    }

    /// True once the interface IP changed or less than a day of validity is left.
    pub fn needs_refresh(&self, ip: IpAddr) -> bool {
        ip != self.ip || OffsetDateTime::now_utc() + Duration::days(1) >= self.expires
    }

    pub fn certificate(&self) -> &CertificateDer<'static> {
        &self.certificate
    }

    /// SHA-256 of the certificate, grouped for comparison on the PC screen.
    pub fn fingerprint(&self) -> String {
        let digest = ring::digest::digest(&ring::digest::SHA256, &self.certificate);
        let mut out = String::new();
        for (index, byte) in digest.as_ref().iter().enumerate() {
            if index > 0 && index % 2 == 0 {
                out.push(' ');
            }
            out.push_str(&format!("{byte:02X}"));
        }
        out
    }

    pub(crate) fn server_config(&self) -> Arc<ServerConfig> {
        Arc::clone(&self.config)
    }
}

const _: () = assert!(BACKDATE.whole_seconds() + LIFETIME.whole_seconds() <= 30 * 86_400);
