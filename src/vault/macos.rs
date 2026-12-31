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
    fn verify(reason: &str, auth: &Gesture) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let reply = block2::RcBlock::new(move |ok: objc2::runtime::Bool, _: *mut NSError| {
            let _ = tx.send(ok.as_bool());
        });
        // SAFETY: LocalAuthentication copies the block. Its channel carries
        // only a boolean and lives through cancellation on a worker thread.
        let context = unsafe {
            let ctx = LAContext::new();
            ctx.setTouchIDAuthenticationAllowableReuseDuration(0.0);
            ctx.evaluatePolicy_localizedReason_reply(
                LAPolicy::DeviceOwnerAuthentication,
                &NSString::from_str(reason),
                &reply,
            );
            Self(ctx)
        };
        auth.wait_for_auth(rx)?;
        // SAFETY: subsequent Keychain access must reuse this proof or fail.
        unsafe { context.0.setInteractionNotAllowed(true) };
        Ok(context)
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
        let context = Presence::verify("Create a local floe vault", auth)?;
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
        let context = Presence::verify(reason, auth)?;
        let q = context.query(name);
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
