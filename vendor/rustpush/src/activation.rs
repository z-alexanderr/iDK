use keystore::{KeystoreAccessRules, KeystoreDigest, KeystorePadding, KeystorePublicKey, KeystoreSignKey, RsaKey};
use openssl::{hash::MessageDigest, nid::Nid, pkey::{PKey, Params}, rsa::{Padding, Rsa}, sign::Signer, x509::{X509, X509Name, X509Req}};
use plist::{Data, Value};
use rand::{seq::SliceRandom, thread_rng};
use rasn::types::Oid;
use regex::Regex;
use reqwest::Version;
use serde::Serialize;
use x509_cert::{attr::AttributeTypeAndValue, der::{Decode, Encode, EncodePem, asn1::{BitString, Null, SetOfVec, Utf8StringRef}, pem::LineEnding}, name::{Name, RdnSequence, RelativeDistinguishedName}, request::{CertReq, CertReqInfo}, spki::{AlgorithmIdentifier, ObjectIdentifier, SubjectPublicKeyInfo}};

use crate::{OSConfig, PushError, util::{KeyPair, KeyPairNew, REQWEST, get_nested_value, plist_to_buf, plist_to_string}};

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ActivationInfo {
    pub activation_randomness: String,
    pub activation_state: &'static str,
    pub build_version: String,
    pub device_cert_request: Data,
    pub device_class: String,
    pub product_type: String,
    pub product_version: String,
    pub serial_number: String,
    #[serde(rename = "UniqueDeviceID")]
    pub unique_device_id: String
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ActivationRequest {
    activation_info_complete: bool,
    #[serde(rename = "ActivationInfoXML")]
    activation_info_xml: Data,
    fair_play_cert_chain: Data,
    fair_play_signature: Data
}

macro_rules! include_cert {
    ($name:literal) => {
        (include_bytes!(concat!("../../macos-activation-signer/assets/", $name, ".crt")), include_bytes!(concat!("../../macos-activation-signer/assets/", $name, ".der")))
    };
}

// Generic macOS software identities, not a user's device/account identity.
// Pinned LGPL source, native vectors and reproducible generator accompany the assets.
const FAIRPLAY_KEYS: &[(&'static [u8], &'static [u8])] = &[
    include_cert!("0"), include_cert!("1"), include_cert!("2"), include_cert!("3"),
    include_cert!("4"), include_cert!("5"), include_cert!("6"), include_cert!("7"),
    include_cert!("8"), include_cert!("9"),
];

fn fairplay_sign(data: &[u8]) -> Result<(&'static [u8], Vec<u8>), PushError> {
    let identity = FAIRPLAY_KEYS.choose(&mut thread_rng()).expect("no keys!");
    sign_activation_identity(data, identity)
}

fn sign_activation_identity(data: &[u8], (cert, key): &(&'static [u8], &'static [u8])) -> Result<(&'static [u8], Vec<u8>), PushError> {
    let key = PKey::private_key_from_der(key)?;

    let mut signer = Signer::new(MessageDigest::sha1(), &key)?;
    signer.set_rsa_padding(Padding::PKCS1)?;
    Ok((*cert, signer.sign_oneshot_to_vec(data)?))
}

fn parse_activation_record(response: &str) -> Result<Value, PushError> {
    // Apple's error documents contain a multiline Protocol and a stable ErrorKey.
    // Preserve only the bounded machine-readable code, not the response body.
    let error = Regex::new(r"ErrorKey:\s*(?:<[^>]*>\s*)*([A-Z][A-Z0-9_]{0,95})")
        .unwrap().captures(response).map(|c| c[1].to_owned());
    if let Some(code) = error {
        return Err(PushError::AlbertActivationRejected(code));
    }
    let protocol = Regex::new(r"(?s)<Protocol>(.*?)</Protocol>").unwrap();
    let captures = protocol.captures(response).ok_or(PushError::AlbertCertParseError)?;
    let parsed: Value = plist::from_bytes(captures[1].as_bytes())?;
    if parsed.as_dictionary().is_some_and(|dictionary| dictionary.is_empty()) {
        return Err(PushError::AlbertEmptyActivationResponse);
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "../../macos-activation-signer/vectors.rs"]
mod native_activation_vectors;

#[cfg(test)]
mod activation_signer_tests {
    use super::*;

    #[test]
    fn signatures_match_native_mac_for_all_ten_software_identities() {
        assert_eq!(FAIRPLAY_KEYS.len(), 10);
        let mut covered = [false; 10];
        for &(index, payload, expected) in native_activation_vectors::VECTORS {
            let (_, actual) = sign_activation_identity(payload, &FAIRPLAY_KEYS[index]).unwrap();
            assert_eq!(actual, expected, "native signature mismatch for identity {index}");
            covered[index] = true;
        }
        assert!(covered.into_iter().all(|value| value));
    }

    #[test]
    fn every_software_signing_key_matches_its_certificate() {
        assert_eq!(FAIRPLAY_KEYS.len(), 10);
        for &(chain, key) in FAIRPLAY_KEYS {
            let key = PKey::private_key_from_der(key).unwrap();
            assert!(key.rsa().unwrap().check_key().unwrap());
            let certificate = X509::from_der(chain).unwrap();
            assert!(key.public_eq(&certificate.public_key().unwrap()));
            assert!(certificate.subject_name().entries().any(|entry|
                entry.data().as_utf8().unwrap().starts_with("APN.")));
        }
    }
}

#[cfg(test)]
mod activation_response_tests {
    use super::*;

    #[test]
    fn multiline_protocol_is_parsed() {
        let response = "<Document>\n<Protocol><plist version=\"1.0\">\n<dict><key>ok</key><true/></dict>\n</plist></Protocol></Document>";
        assert_eq!(parse_activation_record(response).unwrap().as_dictionary().unwrap()["ok"].as_boolean(), Some(true));
    }

    #[test]
    fn explicit_rejection_is_not_hidden_by_empty_protocol() {
        let response = "<Protocol><plist version=\"1.0\">\n<dict/>\n</plist></Protocol><TextView>ErrorKey: <SetFontStyle normalStyle=\"gray\">SIGNATURE_VERIFICATION_FAILED</SetFontStyle></TextView>";
        assert!(matches!(parse_activation_record(response), Err(PushError::AlbertActivationRejected(code)) if code == "SIGNATURE_VERIFICATION_FAILED"));
    }

    #[test]
    fn empty_and_malformed_responses_are_distinct() {
        assert!(matches!(parse_activation_record("<Protocol><plist version=\"1.0\">\n<dict/>\n</plist></Protocol>"), Err(PushError::AlbertEmptyActivationResponse)));
        assert!(matches!(parse_activation_record("<html>unavailable</html>"), Err(PushError::AlbertCertParseError)));
    }
}

pub async fn activate(os_config: &dyn OSConfig) -> Result<KeyPairNew<RsaKey>, PushError> {
    let key = RsaKey::overwrite(&format!("activation:{}", os_config.get_serial_number()), 1024, KeystoreAccessRules {
        signature_padding: vec![KeystorePadding::PKCS1],
        digests: vec![KeystoreDigest::Sha1],
        can_sign: true,
        ..Default::default()
    })?;

    let public_key = SubjectPublicKeyInfo::from_der(&key.get_public_key()?).unwrap();
    let request = CertReqInfo {
        version: x509_cert::request::Version::V1,
        subject: RdnSequence(vec![
            RelativeDistinguishedName(SetOfVec::from_iter([
                AttributeTypeAndValue {
                    oid: ObjectIdentifier::new("2.5.4.3").unwrap(),
                    value: Utf8StringRef::new("Client Push Certificate").unwrap().into(),
                }
            ]).unwrap())
        ]),
        public_key,
        attributes: SetOfVec::new(),
    };

    let req_info = request.to_der().unwrap();

    let sign = key.sign(KeystoreDigest::Sha1, KeystorePadding::PKCS1, &req_info)?;

    let result = CertReq {
        info: request,
        algorithm: AlgorithmIdentifier {
            oid: ObjectIdentifier::new("1.2.840.113549.1.1.5").unwrap(),
            parameters: Some(Null.into()),
        },
        signature: BitString::from_bytes(&sign).unwrap(),
    };
    
    let csr = result.to_pem(LineEnding::LF).unwrap();

    let activation = os_config.build_activation_info(csr.into_bytes());
    let activation_bytes = plist_to_buf(&activation)?;

    let (fair_play_cert_chain, fair_play_signature) = fairplay_sign(&activation_bytes)?;
    
    let request = ActivationRequest {
        activation_info_complete: true,
        activation_info_xml: activation_bytes.into(),
        fair_play_cert_chain: fair_play_cert_chain.to_vec().into(),
        fair_play_signature: fair_play_signature.into(),
    };

    #[derive(Serialize)]
    #[serde(rename_all = "kebab-case")]
    struct FormBody {
        activation_info: String,
    }

    let request = REQWEST
        .post(format!("https://albert.apple.com/deviceservices/deviceActivation?device={}", os_config.get_activation_device()))
        .header("User-Agent", os_config.get_normal_ua("ApplePushService/4.0"))
        .form(&FormBody { activation_info: plist_to_string(&request)? })
        .send().await?
        .error_for_status()?
        .text().await?;

    let parsed = parse_activation_record(&request)?;

    let certificate = get_nested_value(&parsed, &["device-activation", "activation-record", "DeviceCertificate"]).and_then(|v| v.as_data()).ok_or(PushError::AlbertCertParseError)?;

    Ok(KeyPairNew {
        cert: X509::from_pem(certificate)?.to_der()?,
        private: key
    })
}

