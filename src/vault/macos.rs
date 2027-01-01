//! Use the data protection Keychain. An unsigned or unentitled build may
//! be denied. Do not retry with the legacy file Keychain.
use super::{
    crypto::{new_key, Key},
    Error, Gesture, Keystore, Result, AUTH_WINDOW,
};
use objc2::rc::Retained;
use objc2_core_foundation::{CFBoolean, CFData, CFMutableDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAPolicy};
use objc2_security::*;
use std::{
    ptr::{self, NonNull},
    sync::mpsc,
};

pub(super) struct Native;

struct Presence(Retained<LAContext>);
impl Drop for Presence {
    fn drop(&mut self) {
        // SAFETY: this operation owns the context and never reuses it.
        unsafe { self.0.invalidate() }
    }
}

impl Presence {
    fn evaluate(ctx: &LAContext, reason: &str, tx: mpsc::SyncSender<bool>) {
        let reply = block2::RcBlock::new(move |ok: objc2::runtime::Bool, error: *mut NSError| {
            let _ = tx.send(ok.as_bool() && error.is_null());
        });
        // SAFETY: LocalAuthentication copies the block and only the boolean
        // decision crosses the worker boundary.
        unsafe {
            ctx.evaluatePolicy_localizedReason_reply(
                LAPolicy::DeviceOwnerAuthentication,
                &NSString::from_str(reason),
                &reply,
            );
        }
    }

    // A successful Keychain lookup alone does not prove fresh presence.
    // Bind one explicit policy reply to one operation, then invalidate even
    // on denial, timeout, or cancellation during the Security call.
    fn verify(
        auth: &Gesture,
        evaluate: impl FnOnce(&LAContext, mpsc::SyncSender<bool>),
    ) -> Result<Self> {
        auth.check(AUTH_WINDOW)?;
        let (tx, rx) = mpsc::sync_channel(1);
        // SAFETY: a new context is owned exclusively by this operation.
        let context = Self(unsafe { LAContext::new() });
        unsafe {
            context
                .0
                .setTouchIDAuthenticationAllowableReuseDuration(0.0)
        };
        evaluate(&context.0, tx);
        auth.wait_for_auth(rx)?;
        // SAFETY: Keychain may use only this approval, with no further UI.
        unsafe { context.0.setInteractionNotAllowed(true) };
        Ok(context)
    }

    fn authorized_read(
        auth: &Gesture,
        evaluate: impl FnOnce(&LAContext, mpsc::SyncSender<bool>),
        read: impl FnOnce(&Presence) -> Result<Key>,
    ) -> Result<Key> {
        let context = Self::verify(auth, evaluate)?;
        let key = read(&context)?;
        auth.check(AUTH_WINDOW)?;
        Ok(key)
    }

    fn query(&self, name: &str) -> CFRetained<CFMutableDictionary<CFString, CFType>> {
        let q = CFMutableDictionary::<CFString, CFType>::empty();
        // SAFETY: the Security constants have process lifetime. The CFType
        // callbacks retain the objects, including the documented LAContext
        // object for kSecUseAuthenticationContext, until the query is dropped.
        unsafe {
            q.set(kSecClass, kSecClassGenericPassword);
            q.set(
                kSecAttrService,
                &CFString::from_str("org.floe.browser.vault.v1"),
            );
            q.set(kSecAttrAccount, &CFString::from_str(name));
            q.set(kSecUseDataProtectionKeychain, CFBoolean::new(true));
            q.set(kSecAttrSynchronizable, CFBoolean::new(false));
            CFMutableDictionary::set_value(
                Some(q.as_opaque()),
                ptr::from_ref(kSecUseAuthenticationContext).cast(),
                Retained::as_ptr(&self.0).cast(),
            );
        }
        q
    }
}

impl Keystore for Native {
    fn discard_unpublished(&self, name: &str) {
        // SAFETY: no UI, only a new UUID from interrupted setup.
        let context = Presence(unsafe { LAContext::new() });
        unsafe {
            context.0.setInteractionNotAllowed(true);
        }
        let q = context.query(name);
        unsafe {
            SecItemDelete(q.as_opaque());
        }
    }

    fn create(&self, name: &str, auth: &Gesture) -> Result<Key> {
        let context = Presence::verify(auth, |ctx, tx| {
            Presence::evaluate(ctx, "Create a local floe vault", tx)
        })?;
        let key = new_key()?;
        let q = context.query(name);
        // SAFETY: the accessibility constant is the required protection
        // object. No optional result or error pointer is requested.
        unsafe {
            let acl = SecAccessControl::with_flags(
                None,
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
                SecAccessControlCreateFlags::UserPresence,
                ptr::null_mut(),
            )
            .ok_or(Error::Unavailable)?;
            q.set(kSecAttrAccessControl, &acl);
            // The stable boxed key outlives the synchronous query. CF must
            // neither free the bytes nor keep a second copy in our buffer.
            let data = CFData::with_bytes_no_copy(
                None,
                key.as_ptr(),
                key.len() as isize,
                objc2_core_foundation::kCFAllocatorNull,
            )
            .ok_or(Error::Unavailable)?;
            q.set(kSecValueData, &data);
            auth.check(AUTH_WINDOW)?;
            if SecItemAdd(q.as_opaque(), ptr::null_mut()) != 0 {
                return Err(Error::Unavailable);
            }
        }
        drop(q);
        Ok(key)
    }

    fn load(&self, name: &str, reason: &str, auth: &Gesture) -> Result<Key> {
        Presence::authorized_read(
            auth,
            |ctx, tx| Presence::evaluate(ctx, reason, tx),
            |context| context.read(name, auth),
        )
    }
}

impl Presence {
    fn read(&self, name: &str, auth: &Gesture) -> Result<Key> {
        let q = self.query(name);
        let mut raw = ptr::null();
        // SAFETY: request exactly one data object. The Copy rule transfers
        // ownership of the result. Check its runtime type and size before use.
        unsafe {
            q.set(kSecReturnData, CFBoolean::new(true));
            auth.check(AUTH_WINDOW)?;
            let status = SecItemCopyMatching(q.as_opaque(), &mut raw);
            if status == errSecItemNotFound {
                return Err(Error::Unavailable);
            }
            if status != 0 {
                return Err(Error::Denied);
            }
            let result =
                CFRetained::from_raw(NonNull::new(raw.cast_mut()).ok_or(Error::Unavailable)?);
            let data = result.downcast_ref::<CFData>().ok_or(Error::Corrupt)?;
            let mut key = Key::default();
            if data.len() != key.len() {
                return Err(Error::Corrupt);
            }
            key.copy_from_slice(data.as_bytes_unchecked());
            Ok(key)
        }
    }
}

#[cfg(test)]
fn test_vault() -> std::sync::Arc<super::Vault> {
    std::sync::Arc::new(super::Vault {
        scope: None,
        path: Default::default(),
        keys: Box::new(Native),
        epoch: Default::default(),
        pending: Default::default(),
    })
}

#[test]
fn fresh_approval_is_required_even_when_keychain_would_return_cached_bytes() {
    use objc2::Message;
    let vault = test_vault();
    let approved = |_: &LAContext, tx: mpsc::SyncSender<bool>| tx.send(true).unwrap();
    let cached = |_: &Presence| Ok(Key::default());
    let mut first = None;
    Presence::authorized_read(
        &vault.user_gesture(),
        |ctx, tx| {
            first = Some(ctx.retain());
            approved(ctx, tx);
        },
        cached,
    )
    .unwrap();
    let denied = Presence::authorized_read(
        &vault.user_gesture(),
        |ctx, tx| {
            assert!(!std::ptr::eq(ctx, &**first.as_ref().unwrap()));
            tx.send(false).unwrap();
        },
        |_| panic!("must not query Keychain after cancellation"),
    );
    assert!(matches!(denied, Err(Error::Denied)));

    let gesture = vault.user_gesture();
    let late = Presence::authorized_read(&gesture, approved, |ctx| {
        gesture.cancellation().cancel();
        cached(ctx)
    });
    assert!(matches!(late, Err(Error::Stale)));
}
