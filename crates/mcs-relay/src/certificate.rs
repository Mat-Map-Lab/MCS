//! The certificate of web browser endpoints that are open to the network. MCS makes it itself, once,
//! and keeps it: a browser asks the first time whether to trust it, and again only for another one.
//! Works offline; no certificate authority knows it, so what proves it is its fingerprint, shown
//! beside the pairing code.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::digest;
use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

/// Its key too: only for the user of this PC.
const FILE: &str = "web-relay-certificate.pem";
const DAY: u64 = 24 * 60 * 60;
/// Apple's devices refuse more than 825.
const GOOD_FOR: u64 = 800 * DAY;
/// A new one is made this long before.
const RENEWED: u64 = 30 * DAY;
/// Browsers whose clock is behind this PC's take it too.
const BEFORE: u64 = 2 * DAY;
/// The first line of the file.
const UNTIL: &str = "MCS web browser endpoint, good until ";

#[derive(Clone)]
pub(crate) struct Certificate {
    pub config: Arc<ServerConfig>,
    /// SHA-256, as browsers show it: "AB:CD:…".
    pub fingerprint: String,
}

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// The one in `folder`, or a new one kept there. No folder, or one that can't be written: a new one
/// each time.
pub(crate) fn load_or_make(folder: Option<&Path>) -> io::Result<Certificate> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_secs();
    let path = folder.map(|f| f.join(FILE));
    if let Some(path) = &path {
        match std::fs::read_to_string(path) {
            Ok(pem) => match of_pem(&pem, now) {
                Ok(Some(c)) => return Ok(c),
                Ok(None) => log::info!("gcs relay: the certificate for browsers has run out: a new one"),
                Err(e) => log::warn!("gcs relay: the certificate for browsers can't be used, a new one: {e}"),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("gcs relay: could not read the certificate for browsers, a new one: {e}"),
        }
    }
    let pem = make(now)?;
    if let Some(path) = &path
        && let Err(e) = keep(path, &pem)
    {
        log::warn!("gcs relay: could not keep the certificate for browsers, they will ask again: {e}");
    }
    of_pem(&pem, now)?.ok_or_else(|| bad("a new certificate that has run out"))
}

fn make(now: u64) -> io::Result<String> {
    let mut p = CertificateParams::new(vec!["localhost".to_string()]).map_err(io::Error::other)?;
    // Nothing of this PC or its user: anyone who connects can read it.
    p.distinguished_name.push(DnType::CommonName, "MCS ground station");
    p.extended_key_usages.push(ExtendedKeyUsagePurpose::ServerAuth);
    let at = |secs| rcgen::date_time_ymd(1970, 1, 1) + Duration::from_secs(secs);
    let until = now + GOOD_FOR;
    (p.not_before, p.not_after) = (at(now.saturating_sub(BEFORE)), at(until));
    let key = KeyPair::generate().map_err(io::Error::other)?;
    let cert = p.self_signed(&key).map_err(io::Error::other)?;
    Ok(format!("{UNTIL}{until}\n{}{}", cert.pem(), key.serialize_pem()))
}

/// None: too old.
fn of_pem(pem: &str, now: u64) -> io::Result<Option<Certificate>> {
    let first = pem.lines().next().and_then(|l| l.strip_prefix(UNTIL));
    let until: u64 = first.and_then(|n| n.trim().parse().ok()).ok_or_else(|| bad("no date"))?;
    if until < now + RENEWED {
        return Ok(None);
    }
    let cert = CertificateDer::from_pem_slice(pem.as_bytes()).map_err(bad)?;
    let key = PrivateKeyDer::from_pem_slice(pem.as_bytes()).map_err(bad)?;
    let hash = digest::digest(&digest::SHA256, &cert);
    let fingerprint = hash.as_ref().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
    // Every browser that can run the page knows 1.3.
    let mut config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(bad)?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(bad)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Some(Certificate {
        config: Arc::new(config),
        fingerprint,
    }))
}

/// Whole or not at all, and never readable by others on the way.
fn keep(path: &Path, pem: &str) -> io::Result<()> {
    use std::io::Write;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    // On Windows the user's own folder is only theirs.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&new)?;
    f.write_all(pem.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_until_it_runs_out_or_is_broken() {
        let dir = std::env::temp_dir().join(format!("mcs-relay-certificate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = load_or_make(Some(&dir)).unwrap().fingerprint;
        assert_eq!(first.len(), 32 * 3 - 1);
        assert_eq!(load_or_make(Some(&dir)).unwrap().fingerprint, first, "kept");
        assert!(!dir.join(FILE).with_extension("new").exists());

        let pem = std::fs::read_to_string(dir.join(FILE)).unwrap();
        let until: u64 = pem.lines().next().unwrap().strip_prefix(UNTIL).unwrap().parse().unwrap();
        assert!(of_pem(&pem, until - RENEWED - 1).unwrap().is_some());
        assert!(of_pem(&pem, until - RENEWED + 1).unwrap().is_none(), "renewed in time");

        std::fs::write(dir.join(FILE), &pem[..pem.len() / 2]).unwrap();
        let other = load_or_make(Some(&dir)).unwrap().fingerprint;
        assert_ne!(other, first);
        assert_eq!(load_or_make(Some(&dir)).unwrap().fingerprint, other);
        assert_ne!(load_or_make(None).unwrap().fingerprint, other, "none kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
