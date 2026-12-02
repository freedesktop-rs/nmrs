use std::{collections::HashMap, fmt, path::PathBuf};

use zbus::zvariant::{OwnedValue, Value};

use crate::ConnectionError;
use crate::api::models::redact_option;

/// Editable IEEE 802.1X authentication settings.
#[non_exhaustive]
#[derive(Clone, Default)]
pub struct IeeeAuthSection {
    /// The NetworkManager `802-1x.eap` property.
    pub eap: Vec<IeeeAuthEap>,
    /// The NetworkManager `802-1x.anonymous-identity` property.
    pub anonymous_identity: Option<String>,
    /// The NetworkManager `802-1x.domain-match` property.
    pub domain_match: Option<String>,
    /// The NetworkManager `802-1x.identity` property.
    pub identity: Option<String>,
    /// The NetworkManager `802-1x.password` property.
    pub password: Option<String>,
    /// The NetworkManager `802-1x.ca-cert` property.
    pub ca_cert: Option<IeeeAuthCert>,
    /// The NetworkManager `802-1x.client-cert` property.
    pub client_cert: Option<IeeeAuthCert>,
    /// The NetworkManager `802-1x.private-key` property.
    pub private_key: Option<IeeeAuthCert>,
    /// The NetworkManager `802-1x.phase2-auth` property.
    pub phase2_auth: Option<IeeeAuthPhaseTwoAuth>,
    /// The NetworkManager `802-1x.altsubject-matches` property.
    pub altsubject_matches: Vec<String>,
    /// The NetworkManager `802-1x.auth-timeout` property.
    pub auth_timeout: i32,
    /// The NetworkManager `802-1x.ca-cert-password` property.
    pub ca_cert_password: Option<String>,
    /// The NetworkManager `802-1x.ca-cert-password-flags` property.
    pub ca_cert_password_flags: u32,
    /// The NetworkManager `802-1x.ca-path` property.
    pub ca_path: Option<String>,
    /// The NetworkManager `802-1x.client-cert-password` property.
    pub client_cert_password: Option<String>,
    /// The NetworkManager `802-1x.client-cert-password-flags` property.
    pub client_cert_password_flags: u32,
    /// The NetworkManager `802-1x.domain-suffix-match` property.
    pub domain_suffix_match: Option<String>,
    /// The NetworkManager `802-1x.optional` property.
    pub optional: bool,
    /// The NetworkManager `802-1x.pac-file` property.
    pub pac_file: Option<String>,
    /// The NetworkManager `802-1x.password-flags` property.
    pub password_flags: u32,
    /// The NetworkManager `802-1x.password-raw` property.
    pub password_raw: Option<Vec<u8>>,
    /// The NetworkManager `802-1x.password-raw-flags` property.
    pub password_raw_flags: u32,
    /// The NetworkManager `802-1x.phase1-auth-flags` property.
    pub phase1_auth_flags: u32,
    /// The NetworkManager `802-1x.phase1-fast-provisioning` property.
    pub phase1_fast_provisioning: Option<String>,
    /// The NetworkManager `802-1x.phase1-peaplabel` property.
    pub phase1_peaplabel: Option<String>,
    /// The NetworkManager `802-1x.phase1-peapver` property.
    pub phase1_peapver: Option<String>,
    /// The NetworkManager `802-1x.phase2-altsubject-matches` property.
    pub phase2_altsubject_matches: Vec<String>,
    /// The NetworkManager `802-1x.phase2-autheap` property.
    pub phase2_autheap: Option<IeeeAuthPhaseTwoAutheap>,
    /// The NetworkManager `802-1x.phase2-ca-cert` property.
    pub phase2_ca_cert: Option<IeeeAuthCert>,
    /// The NetworkManager `802-1x.phase2-ca-cert-password` property.
    pub phase2_ca_cert_password: Option<String>,
    /// The NetworkManager `802-1x.phase2-ca-cert-password-flags` property.
    pub phase2_ca_cert_password_flags: u32,
    /// The NetworkManager `802-1x.phase2-ca-path` property.
    pub phase2_ca_path: Option<String>,
    /// The NetworkManager `802-1x.phase2-client-cert` property.
    pub phase2_client_cert: Option<IeeeAuthCert>,
    /// The NetworkManager `802-1x.phase2-client-cert-password` property.
    pub phase2_client_cert_password: Option<String>,
    /// The NetworkManager `802-1x.phase2-client-cert-password-flags` property.
    pub phase2_client_cert_password_flags: u32,
    /// The NetworkManager `802-1x.phase2-domain-match` property.
    pub phase2_domain_match: Option<String>,
    /// The NetworkManager `802-1x.phase2-domain-suffix-match` property.
    pub phase2_domain_suffix_match: Option<String>,
    /// The NetworkManager `802-1x.phase2-private-key` property.
    pub phase2_private_key: Option<IeeeAuthCert>,
    /// The NetworkManager `802-1x.phase2-private-key-password` property.
    pub phase2_private_key_password: Option<String>,
    /// The NetworkManager `802-1x.phase2-private-key-password-flags` property.
    pub phase2_private_key_password_flags: u32,
    /// The NetworkManager `802-1x.phase2-subject-match` property.
    pub phase2_subject_match: Option<String>,
    /// The NetworkManager `802-1x.pin` property.
    pub pin: Option<String>,
    /// The NetworkManager `802-1x.pin-flags` property.
    pub pin_flags: u32,
    /// The NetworkManager `802-1x.private-key-password` property.
    pub private_key_password: Option<String>,
    /// The NetworkManager `802-1x.private-key-password-flags` property.
    pub private_key_password_flags: u32,
    /// The NetworkManager `802-1x.subject-match` property.
    pub subject_match: Option<String>,
    /// The NetworkManager `802-1x.system-ca-certs` property.
    pub system_ca_certs: bool,
}

impl fmt::Debug for IeeeAuthSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IeeeAuthSection")
            .field("eap", &self.eap)
            .field("anonymous_identity", &self.anonymous_identity)
            .field("domain_match", &self.domain_match)
            .field("identity", &self.identity)
            .field("password", &redact_option(&self.password))
            .field("ca_cert", &self.ca_cert)
            .field("client_cert", &self.client_cert)
            .field("private_key", &self.private_key)
            .field("phase2_auth", &self.phase2_auth)
            .field("altsubject_matches", &self.altsubject_matches)
            .field("auth_timeout", &self.auth_timeout)
            .field("ca_cert_password", &redact_option(&self.ca_cert_password))
            .field("ca_cert_password_flags", &self.ca_cert_password_flags)
            .field("ca_path", &self.ca_path)
            .field(
                "client_cert_password",
                &redact_option(&self.client_cert_password),
            )
            .field(
                "client_cert_password_flags",
                &self.client_cert_password_flags,
            )
            .field("domain_suffix_match", &self.domain_suffix_match)
            .field("optional", &self.optional)
            .field("pac_file", &self.pac_file)
            .field("password_flags", &self.password_flags)
            .field("password_raw", &redact_option(&self.password_raw))
            .field("password_raw_flags", &self.password_raw_flags)
            .field("phase1_auth_flags", &self.phase1_auth_flags)
            .field("phase1_fast_provisioning", &self.phase1_fast_provisioning)
            .field("phase1_peaplabel", &self.phase1_peaplabel)
            .field("phase1_peapver", &self.phase1_peapver)
            .field("phase2_altsubject_matches", &self.phase2_altsubject_matches)
            .field("phase2_autheap", &self.phase2_autheap)
            .field("phase2_ca_cert", &self.phase2_ca_cert)
            .field(
                "phase2_ca_cert_password",
                &redact_option(&self.phase2_ca_cert_password),
            )
            .field(
                "phase2_ca_cert_password_flags",
                &self.phase2_ca_cert_password_flags,
            )
            .field("phase2_ca_path", &self.phase2_ca_path)
            .field("phase2_client_cert", &self.phase2_client_cert)
            .field(
                "phase2_client_cert_password",
                &redact_option(&self.phase2_client_cert_password),
            )
            .field(
                "phase2_client_cert_password_flags",
                &self.phase2_client_cert_password_flags,
            )
            .field("phase2_domain_match", &self.phase2_domain_match)
            .field(
                "phase2_domain_suffix_match",
                &self.phase2_domain_suffix_match,
            )
            .field("phase2_private_key", &self.phase2_private_key)
            .field(
                "phase2_private_key_password",
                &redact_option(&self.phase2_private_key_password),
            )
            .field(
                "phase2_private_key_password_flags",
                &self.phase2_private_key_password_flags,
            )
            .field("phase2_subject_match", &self.phase2_subject_match)
            .field("pin", &redact_option(&self.pin))
            .field("pin_flags", &self.pin_flags)
            .field(
                "private_key_password",
                &redact_option(&self.private_key_password),
            )
            .field(
                "private_key_password_flags",
                &self.private_key_password_flags,
            )
            .field("subject_match", &self.subject_match)
            .field("system_ca_certs", &self.system_ca_certs)
            .finish()
    }
}

impl From<IeeeAuthSection> for HashMap<&str, Value<'_>> {
    fn from(value: IeeeAuthSection) -> Self {
        let mut ieee_auth = HashMap::new();
        insert_value!(
            ieee_auth,
            "eap",
            value.eap.iter().map(|x| x.to_string()).collect::<Vec<_>>()
        );
        insert_opt!(ieee_auth, "identity", value.identity);
        insert_opt!(ieee_auth, "anonymous-identity", value.anonymous_identity);
        insert_opt!(ieee_auth, "domain-match", value.domain_match);
        insert_opt!(ieee_auth, "password", value.password);
        insert_opt!(
            ieee_auth,
            "ca-cert",
            value.ca_cert.map(IeeeAuthCert::into_bytes)
        );
        insert_opt!(
            ieee_auth,
            "client-cert",
            value.client_cert.map(IeeeAuthCert::into_bytes)
        );
        insert_opt!(
            ieee_auth,
            "private-key",
            value.private_key.map(IeeeAuthCert::into_bytes)
        );
        insert_opt!(
            ieee_auth,
            "phase2-auth",
            value.phase2_auth.map(|v| v.to_string())
        );
        if !value.altsubject_matches.is_empty() {
            insert_value!(ieee_auth, "altsubject-matches", value.altsubject_matches);
        }
        insert_value!(ieee_auth, "auth-timeout", value.auth_timeout);
        insert_opt!(ieee_auth, "ca-cert-password", value.ca_cert_password);
        insert_value!(
            ieee_auth,
            "ca-cert-password-flags",
            value.ca_cert_password_flags
        );
        insert_opt!(ieee_auth, "ca-path", value.ca_path);
        insert_opt!(
            ieee_auth,
            "client-cert-password",
            value.client_cert_password
        );
        insert_value!(
            ieee_auth,
            "client-cert-password-flags",
            value.client_cert_password_flags
        );
        insert_opt!(ieee_auth, "domain-suffix-match", value.domain_suffix_match);
        insert_value!(ieee_auth, "optional", value.optional);
        insert_opt!(ieee_auth, "pac-file", value.pac_file);
        insert_value!(ieee_auth, "password-flags", value.password_flags);
        insert_opt!(ieee_auth, "password-raw", value.password_raw);
        insert_value!(ieee_auth, "password-raw-flags", value.password_raw_flags);
        insert_value!(ieee_auth, "phase1-auth-flags", value.phase1_auth_flags);
        insert_opt!(
            ieee_auth,
            "phase1-fast-provisioning",
            value.phase1_fast_provisioning
        );
        insert_opt!(ieee_auth, "phase1-peaplabel", value.phase1_peaplabel);
        insert_opt!(ieee_auth, "phase1-peapver", value.phase1_peapver);
        if !value.phase2_altsubject_matches.is_empty() {
            insert_value!(
                ieee_auth,
                "phase2-altsubject-matches",
                value.phase2_altsubject_matches
            );
        }
        insert_opt!(
            ieee_auth,
            "phase2-autheap",
            value.phase2_autheap.map(|v| v.to_string())
        );
        insert_opt!(
            ieee_auth,
            "phase2-ca-cert",
            value.phase2_ca_cert.map(IeeeAuthCert::into_bytes)
        );
        insert_opt!(
            ieee_auth,
            "phase2-ca-cert-password",
            value.phase2_ca_cert_password
        );
        insert_value!(
            ieee_auth,
            "phase2-ca-cert-password-flags",
            value.phase2_ca_cert_password_flags
        );
        insert_opt!(ieee_auth, "phase2-ca-path", value.phase2_ca_path);
        insert_opt!(
            ieee_auth,
            "phase2-client-cert",
            value.phase2_client_cert.map(IeeeAuthCert::into_bytes)
        );
        insert_opt!(
            ieee_auth,
            "phase2-client-cert-password",
            value.phase2_client_cert_password
        );
        insert_value!(
            ieee_auth,
            "phase2-client-cert-password-flags",
            value.phase2_client_cert_password_flags
        );
        insert_opt!(ieee_auth, "phase2-domain-match", value.phase2_domain_match);
        insert_opt!(
            ieee_auth,
            "phase2-domain-suffix-match",
            value.phase2_domain_suffix_match
        );
        insert_opt!(
            ieee_auth,
            "phase2-private-key",
            value.phase2_private_key.map(IeeeAuthCert::into_bytes)
        );
        insert_opt!(
            ieee_auth,
            "phase2-private-key-password",
            value.phase2_private_key_password
        );
        insert_value!(
            ieee_auth,
            "phase2-private-key-password-flags",
            value.phase2_private_key_password_flags
        );
        insert_opt!(
            ieee_auth,
            "phase2-subject-match",
            value.phase2_subject_match
        );
        insert_opt!(ieee_auth, "pin", value.pin);
        insert_value!(ieee_auth, "pin-flags", value.pin_flags);
        insert_opt!(
            ieee_auth,
            "private-key-password",
            value.private_key_password
        );
        insert_value!(
            ieee_auth,
            "private-key-password-flags",
            value.private_key_password_flags
        );
        insert_opt!(ieee_auth, "subject-match", value.subject_match);
        insert_value!(ieee_auth, "system-ca-certs", value.system_ca_certs);
        ieee_auth
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for IeeeAuthSection {
    type Error = ConnectionError;
    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        Ok(IeeeAuthSection {
            eap: extract_vec_field_or_default!(value, "eap", String)?
                .into_iter()
                .map(IeeeAuthEap::from)
                .collect(),
            identity: extract_optional_field!(value, "identity", String)?,
            anonymous_identity: extract_optional_field!(value, "anonymous-identity", String)?,
            domain_match: extract_optional_field!(value, "domain-match", String)?,
            password: extract_optional_field!(value, "password", String)?,
            ca_cert: extract_optional_vec_field!(value, "ca-cert", u8)?
                .map(IeeeAuthCert::from_bytes),
            client_cert: extract_optional_vec_field!(value, "client-cert", u8)?
                .map(IeeeAuthCert::from_bytes),
            private_key: extract_optional_vec_field!(value, "private-key", u8)?
                .map(IeeeAuthCert::from_bytes),
            phase2_auth: extract_optional_field!(value, "phase2-auth", String)?
                .map(IeeeAuthPhaseTwoAuth::from),
            altsubject_matches: extract_vec_field_or_default!(value, "altsubject-matches", String)?,
            auth_timeout: extract_field!(value, "auth-timeout", i32).unwrap_or(0),
            ca_cert_password: extract_optional_field!(value, "ca-cert-password", String)?,
            ca_cert_password_flags: extract_field!(value, "ca-cert-password-flags", u32)
                .unwrap_or(0),
            ca_path: extract_optional_field!(value, "ca-path", String)?,
            client_cert_password: extract_optional_field!(value, "client-cert-password", String)?,
            client_cert_password_flags: extract_field!(value, "client-cert-password-flags", u32)
                .unwrap_or(0),
            domain_suffix_match: extract_optional_field!(value, "domain-suffix-match", String)?,
            optional: extract_field!(value, "optional", bool).unwrap_or(false),
            pac_file: extract_optional_field!(value, "pac-file", String)?,
            password_flags: extract_field!(value, "password-flags", u32).unwrap_or(0),
            password_raw: extract_optional_vec_field!(value, "password-raw", u8)?,
            password_raw_flags: extract_field!(value, "password-raw-flags", u32).unwrap_or(0),
            phase1_auth_flags: extract_field!(value, "phase1-auth-flags", u32).unwrap_or(0),
            phase1_fast_provisioning: extract_optional_field!(
                value,
                "phase1-fast-provisioning",
                String
            )?,
            phase1_peaplabel: extract_optional_field!(value, "phase1-peaplabel", String)?,
            phase1_peapver: extract_optional_field!(value, "phase1-peapver", String)?,
            phase2_altsubject_matches: extract_vec_field_or_default!(
                value,
                "phase2-altsubject-matches",
                String
            )?,
            phase2_autheap: extract_optional_field!(value, "phase2-autheap", String)?
                .map(IeeeAuthPhaseTwoAutheap::from),
            phase2_ca_cert: extract_optional_vec_field!(value, "phase2-ca-cert", u8)?
                .map(IeeeAuthCert::from_bytes),
            phase2_ca_cert_password: extract_optional_field!(
                value,
                "phase2-ca-cert-password",
                String
            )?,
            phase2_ca_cert_password_flags: extract_field!(
                value,
                "phase2-ca-cert-password-flags",
                u32
            )
            .unwrap_or(0),
            phase2_ca_path: extract_optional_field!(value, "phase2-ca-path", String)?,
            phase2_client_cert: extract_optional_vec_field!(value, "phase2-client-cert", u8)?
                .map(IeeeAuthCert::from_bytes),
            phase2_client_cert_password: extract_optional_field!(
                value,
                "phase2-client-cert-password",
                String
            )?,
            phase2_client_cert_password_flags: extract_field!(
                value,
                "phase2-client-cert-password-flags",
                u32
            )
            .unwrap_or(0),
            phase2_domain_match: extract_optional_field!(value, "phase2-domain-match", String)?,
            phase2_domain_suffix_match: extract_optional_field!(
                value,
                "phase2-domain-suffix-match",
                String
            )?,
            phase2_private_key: extract_optional_vec_field!(value, "phase2-private-key", u8)?
                .map(IeeeAuthCert::from_bytes),
            phase2_private_key_password: extract_optional_field!(
                value,
                "phase2-private-key-password",
                String
            )?,
            phase2_private_key_password_flags: extract_field!(
                value,
                "phase2-private-key-password-flags",
                u32
            )
            .unwrap_or(0),
            phase2_subject_match: extract_optional_field!(value, "phase2-subject-match", String)?,
            pin: extract_optional_field!(value, "pin", String)?,
            pin_flags: extract_field!(value, "pin-flags", u32).unwrap_or(0),
            private_key_password: extract_optional_field!(value, "private-key-password", String)?,
            private_key_password_flags: extract_field!(value, "private-key-password-flags", u32)
                .unwrap_or(0),
            subject_match: extract_optional_field!(value, "subject-match", String)?,
            system_ca_certs: extract_field!(value, "system-ca-certs", bool).unwrap_or(false),
        })
    }
}

/// An 802.1X certificate or private key, in one of the forms NetworkManager
/// stores it. All three share one byte array on D-Bus and are told apart by
/// their prefix.
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub enum IeeeAuthCert {
    /// A file on disk. Stored as `file://`, the path, and a trailing NUL.
    Path(PathBuf),
    /// The certificate or key data itself.
    Blob(Vec<u8>),
    /// A PKCS#11 URI, including its `pkcs11:` scheme. Stored with a trailing
    /// NUL.
    Pkcs11(String),
}

impl IeeeAuthCert {
    const PATH_PREFIX: &[u8] = b"file://";
    const PKCS11_PREFIX: &str = "pkcs11:";

    /// Anything that is not a well-formed path or URI is a blob, so no stored
    /// value is ever rejected or altered.
    fn from_bytes(bytes: Vec<u8>) -> Self {
        if let Some(path) = bytes
            .strip_prefix(Self::PATH_PREFIX)
            .and_then(nul_terminated_utf8)
        {
            return Self::Path(PathBuf::from(path));
        }
        match nul_terminated_utf8(&bytes) {
            Some(uri) if uri.starts_with(Self::PKCS11_PREFIX) => Self::Pkcs11(uri.to_string()),
            _ => Self::Blob(bytes),
        }
    }

    fn into_bytes(self) -> Vec<u8> {
        match self {
            Self::Path(path) => {
                let mut bytes = Self::PATH_PREFIX.to_vec();
                bytes.extend_from_slice(path.to_string_lossy().as_bytes());
                bytes.push(0);
                bytes
            }
            Self::Blob(bytes) => bytes,
            Self::Pkcs11(uri) => {
                let mut bytes = uri.into_bytes();
                bytes.push(0);
                bytes
            }
        }
    }
}

impl fmt::Debug for IeeeAuthCert {
    /// A blob can be a private key, so only its length is shown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Self::Blob(blob) => write!(f, "Blob({} bytes)", blob.len()),
            Self::Pkcs11(uri) => f.debug_tuple("Pkcs11").field(uri).finish(),
        }
    }
}

/// The text before a single trailing NUL, if there is some and it is UTF-8.
fn nul_terminated_utf8(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes.strip_suffix(&[0])?).ok()?;
    (!text.is_empty() && !text.contains('\0')).then_some(text)
}

string_enum!(IeeeAuthEap {
    Peap => "peap",
    Ttls => "ttls",
    Tls => "tls",
    Leap => "leap",
    Md5 => "md5",
    Pwd => "pwd",
    Fast => "fast",
    Sim => "sim",
    External => "external",
});

string_enum!(IeeeAuthPhaseTwoAuth {
    Pap => "pap",
    Chap => "chap",
    Mschap => "mschap",
    MschapV2 => "mschapv2",
    Gtc => "gtc",
    Otp => "otp",
    Md5 => "md5",
    Tls => "tls",
});

string_enum!(IeeeAuthPhaseTwoAutheap {
    Md5 => "md5",
    MschapV2 => "mschapv2",
    Otp => "otp",
    Gtc => "gtc",
    Tls => "tls",
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_what_an_empty_section_parses_to() {
        let parsed = IeeeAuthSection::try_from(&HashMap::new()).expect("empty section parses");
        assert_eq!(
            HashMap::<&str, Value<'_>>::from(IeeeAuthSection::default()),
            HashMap::<&str, Value<'_>>::from(parsed)
        );
    }

    #[test]
    fn certificates_keep_the_form_they_were_stored_in() {
        for (stored, expected) in [
            (
                &b"file:///etc/ssl/certs/ca.pem\0"[..],
                IeeeAuthCert::Path(PathBuf::from("/etc/ssl/certs/ca.pem")),
            ),
            (
                b"pkcs11:token=corp;object=client\0",
                IeeeAuthCert::Pkcs11("pkcs11:token=corp;object=client".into()),
            ),
            (
                b"-----BEGIN CERTIFICATE-----",
                IeeeAuthCert::Blob(b"-----BEGIN CERTIFICATE-----".to_vec()),
            ),
            // A path without its NUL is not one NetworkManager would follow.
            (
                b"file:///etc/ssl/certs/ca.pem",
                IeeeAuthCert::Blob(b"file:///etc/ssl/certs/ca.pem".to_vec()),
            ),
        ] {
            let cert = IeeeAuthCert::from_bytes(stored.to_vec());
            assert_eq!(cert, expected);
            assert_eq!(cert.into_bytes(), stored);
        }
    }

    #[test]
    fn debug_does_not_print_blob_contents() {
        let debug = format!("{:?}", IeeeAuthCert::Blob(b"SECRET KEY".to_vec()));
        assert_eq!(debug, "Blob(10 bytes)");
    }
}
