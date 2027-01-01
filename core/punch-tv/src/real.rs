//! Whether a TV is one that Google let take part in Cast. Anybody in the same
//! network can say that they are a TV, and would get to see the screen.
//!
//! The TV signs the certificate of this very connection with a key that its
//! maker put in, and Google vouches for that key. Devices that are only known by
//! SHA-1, which can be forged today, do not count.

use crate::message::{fields, Fields, Value};
use anyhow::{bail, Context};
use rustls::pki_types::{CertificateDer, SignatureVerificationAlgorithm, TrustAnchor, UnixTime};
use webpki::{anchor_from_trusted_cert, EndEntityCert, KeyUsage};

/// From the Open Screen project, `cast/common/certificate`.
const ROOTS: [&[u8]; 2] = [
    include_bytes!("../roots/cast.der"),
    include_bytes!("../roots/eureka.der"),
];
const SHA256: u64 = 1;

/// What the TV has to answer.
pub fn challenge(nonce: &[u8]) -> Vec<u8> {
    let mut asked = Fields::default();
    asked.bytes(2, nonce);
    asked.number(3, SHA256);
    let mut all = Fields::default();
    all.bytes(1, &asked.0);
    all.0
}

pub fn check(answer: &[u8], nonce: &[u8], connection: &[u8]) -> anyhow::Result<()> {
    let roots = ROOTS.map(CertificateDer::from);
    #[cfg(test)]
    let roots = {
        let own = std::env::var("PUNCH_TEST_ROOT").ok();
        let own = own.map(|it| CertificateDer::from(std::fs::read(it).unwrap()));
        roots.into_iter().chain(own).collect::<Vec<_>>()
    };
    let anchors = roots
        .iter()
        .map(anchor_from_trusted_cert)
        .collect::<Result<Vec<_>, _>>()?;
    let signature = webpki::ring::RSA_PKCS1_2048_8192_SHA256;
    let now = UnixTime::now();
    check_with(answer, nonce, connection, &anchors, signature, now)
}

fn check_with(
    answer: &[u8],
    nonce: &[u8],
    connection: &[u8],
    anchors: &[TrustAnchor<'_>],
    algorithm: &dyn SignatureVerificationAlgorithm,
    now: UnixTime,
) -> anyhow::Result<()> {
    let mut response = None;
    for field in fields(answer)? {
        match field {
            (2, Value::Bytes(it)) => response = Some(it),
            (3, _) => bail!("the TV cannot prove what it is"),
            _ => {}
        }
    }
    let (mut signature, mut device, mut between) = (None, None, Vec::new());
    let (mut said, mut hash) = (None, 0);
    for field in fields(response.context("the TV did not answer")?)? {
        match field {
            (1, Value::Bytes(it)) => signature = Some(it),
            (2, Value::Bytes(it)) => device = Some(CertificateDer::from(it)),
            (3, Value::Bytes(it)) => between.push(CertificateDer::from(it)),
            (5, Value::Bytes(it)) => said = Some(it),
            (6, Value::Number(it)) => hash = it,
            _ => {}
        }
    }
    // Otherwise an answer from another time would do.
    anyhow::ensure!(said == Some(nonce), "the TV answered something else");
    anyhow::ensure!(hash == SHA256, "the TV only knows an old signature");
    let device = device.context("the TV has no certificate")?;
    let device = EndEntityCert::try_from(&device)?;
    device.verify_for_usage(
        &[algorithm],
        anchors,
        &between,
        now,
        KeyUsage::client_auth(),
        None,
        None,
    )?;
    let signed = [nonce, connection].concat();
    let signature = signature.context("the TV did not sign")?;
    Ok(device.verify_signature(algorithm, &signed, signature)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
        KeyPair, KeyUsagePurpose, SigningKey,
    };

    fn named(name: &str, authority: bool) -> CertificateParams {
        let mut it = CertificateParams::default();
        it.distinguished_name.push(DnType::CommonName, name);
        if authority {
            it.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            it.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        } else {
            it.key_usages = vec![KeyUsagePurpose::DigitalSignature];
            it.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        }
        it
    }

    fn answer(signature: &[u8], device: &[u8], between: &[u8], nonce: &[u8], hash: u64) -> Vec<u8> {
        let mut response = Fields::default();
        response.bytes(1, signature);
        response.bytes(2, device);
        response.bytes(3, between);
        response.bytes(5, nonce);
        response.number(6, hash);
        let mut all = Fields::default();
        all.bytes(2, &response.0);
        all.0
    }

    #[test]
    fn only_a_tv_that_somebody_vouches_for() {
        let keys: Vec<_> = (0..3)
            .map(|_| KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap())
            .collect();
        let [root, maker, device] = &keys[..] else {
            unreachable!()
        };
        let root_cert = named("root", true).self_signed(root).unwrap();
        let root_issuer = Issuer::new(named("root", true), root);
        let maker_cert = named("maker", true).signed_by(maker, &root_issuer).unwrap();
        let maker_issuer = Issuer::new(named("maker", true), maker);
        let device_cert = named("device", false)
            .signed_by(device, &maker_issuer)
            .unwrap();
        let (nonce, connection) = ([7; 16], b"the certificate of the connection");
        let signature = device.sign(&[&nonce[..], connection].concat()).unwrap();

        let anchor = anchor_from_trusted_cert(root_cert.der()).unwrap();
        let algorithm = webpki::ring::ECDSA_P256_SHA256;
        let check = |answer: &[u8], nonce: &[u8], connection: &[u8], anchor: &TrustAnchor<'_>| {
            let anchors = std::slice::from_ref(anchor);
            check_with(
                answer,
                nonce,
                connection,
                anchors,
                algorithm,
                UnixTime::now(),
            )
        };
        let (own, between) = (device_cert.der(), maker_cert.der());
        let good = answer(&signature, own, between, &nonce, SHA256);
        check(&good, &nonce, connection, &anchor).unwrap();

        // Another connection: somebody in the middle passes the answer on.
        check(&good, &nonce, b"another certificate", &anchor).unwrap_err();
        check(&good, &[8; 16], connection, &anchor).unwrap_err();
        let old = answer(&signature, own, between, &nonce, 0);
        check(&old, &nonce, connection, &anchor).unwrap_err();
        let alone = answer(&signature, own, own, &nonce, SHA256);
        check(&alone, &nonce, connection, &anchor).unwrap_err();
        // Somebody vouches for themselves.
        let real = ROOTS.map(CertificateDer::from);
        for root in &real {
            let anchor = anchor_from_trusted_cert(root).unwrap();
            check(&good, &nonce, connection, &anchor).unwrap_err();
        }
        for end in 0..good.len() {
            check(&good[..end], &nonce, connection, &anchor).unwrap_err();
        }
        assert!(super::check(&good, &nonce, connection).is_err());
    }
}
