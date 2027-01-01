//! An ephemeral NaCl box per document. A page is still untrusted, even
//! after opening a message. Authentication, targeting and gestures stay native.
use super::{Form, Secret};
use base64::prelude::*;
use crypto_box::{aead::AeadInPlace, PublicKey, SalsaBox, SecretKey};
use floe::vault::{Error, Result};
use std::sync::Arc;
use zeroize::Zeroizing;

pub(in crate::desktop) type Recipient = Arc<SalsaBox>;

pub(in crate::desktop) struct Host {
    id: String,
    key: SecretKey,
}

impl Host {
    pub(in crate::desktop) fn new() -> Option<Self> {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *key).ok()?;
        Some(Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            key: SecretKey::from_slice(&key[..]).ok()?,
        })
    }

    pub(in crate::desktop) fn script(&self) -> String {
        let detect = include_str!("detect.js").replace("__FLOE_FORM__", &self.id);
        let public = BASE64_STANDARD.encode(self.key.public_key().as_bytes());
        format!("(()=>{{ if(self!==top || !isSecureContext)return; const module={{exports:{{}}}};\n{}\n{}\nconst wire=formWire(module.exports,'{public}');\n{detect}\n}})();",
            include_str!("nacl-fast.min.js"),include_str!("wire.js"))
    }

    pub(in crate::desktop) fn receive(&self, source: &str, body: &str) -> Option<Form> {
        if body.len() > 52 * 1024 {
            return None;
        }
        let mut parts = body.split(':');
        if parts.next()? != self.id {
            return None;
        }
        let peer = PublicKey::from_slice(&BASE64_STANDARD.decode(parts.next()?).ok()?).ok()?;
        let nonce: [u8; 24] = BASE64_STANDARD
            .decode(parts.next()?)
            .ok()?
            .try_into()
            .ok()?;
        let mut payload = Zeroizing::new(BASE64_STANDARD.decode(parts.next()?).ok()?);
        if nonce[0] != 0 || parts.next().is_some() {
            return None;
        }
        let session = Arc::new(SalsaBox::new(&peer, &self.key));
        session
            .decrypt_in_place((&nonce).into(), &[], &mut *payload)
            .ok()?;
        let mut form = super::parse_form(source, std::str::from_utf8(&payload).ok()?)?;
        form.recipient = Some(session);
        Some(form)
    }
}

pub(in crate::desktop) fn seal(
    session: &Recipient,
    site: &str,
    key: &str,
    kind: &str,
    args: impl serde::Serialize,
) -> Result<Secret> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    nonce[0] = 1;
    // Reserve for escaped secrets plus tag, avoiding reallocating plaintext.
    let mut payload = Zeroizing::new(Vec::with_capacity(80 * 1024));
    serde_json::to_writer(&mut *payload, &(site, key, kind, args)).map_err(|_| Error::Invalid)?;
    session
        .encrypt_in_place((&nonce).into(), &[], &mut *payload)
        .map_err(|_| Error::Unavailable)?;
    Ok(Secret::new(format!(
        "'{}','{}'",
        BASE64_STANDARD.encode(nonce),
        BASE64_STANDARD.encode(&*payload)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_form_round_trip_tampering_and_foreign_view() {
        let host = Host::new().unwrap();
        let page = Host::new().unwrap();
        let session = SalsaBox::new(&host.key.public_key(), &page.key);
        let site = "https://example.org";
        let key = format!("_floe_{}", uuid::Uuid::new_v4());
        let marker = "synthetic-form-secret";
        let mut bytes = serde_json::to_vec(&(site, &key, "save", "alice", marker)).unwrap();
        let nonce = [0u8; 24];
        session
            .encrypt_in_place((&nonce).into(), &[], &mut bytes)
            .unwrap();
        let body = format!(
            "{}:{}:{}:{}",
            host.id,
            BASE64_STANDARD.encode(page.key.public_key().as_bytes()),
            BASE64_STANDARD.encode(nonce),
            BASE64_STANDARD.encode(bytes)
        );
        assert!(!body.contains(marker));
        let form = host.receive(site, &body).unwrap();
        assert!(form.secret.as_str() == marker);
        assert!(host.receive("https://other.example", &body).is_none());
        assert!(page.receive(site, &body).is_none());
        assert!(host.receive(site, &body[..body.len() - 2]).is_none());
        assert!(host
            .receive(site, &format!("{}:{}", host.id, marker))
            .is_none());
        let sealed = seal(
            &form.recipient.unwrap(),
            site,
            &key,
            "login",
            ("alice", marker, 1),
        )
        .unwrap();
        assert!(!sealed.contains(marker));
        let (iv, cipher) = sealed.split_once(',').unwrap();
        let nonce: [u8; 24] = BASE64_STANDARD
            .decode(iv.trim_matches('\''))
            .unwrap()
            .try_into()
            .unwrap();
        let mut plain = Zeroizing::new(BASE64_STANDARD.decode(cipher.trim_matches('\'')).unwrap());
        session
            .decrypt_in_place((&nonce).into(), &[], &mut *plain)
            .unwrap();
        assert!(std::str::from_utf8(&plain).unwrap().contains(marker));
        println!("synthetic login: no cleartext marker in submit IPC or fill script arguments");
    }
}
