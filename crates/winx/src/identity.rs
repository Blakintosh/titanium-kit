//! The current user's identity: the SID, a security descriptor that admits only that user, and "does this process
//! belong to me". Behind the pipes' access control; not public itself.

use std::os::windows::io::OwnedHandle;

use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::PCWSTR;

use crate::Error;
use crate::handle::{own, raw, wide};

/// A `TOKEN_USER` copied out of a token. The SID inside points into the same buffer, so the two live together.
struct TokenUserBuf(Vec<u64>);

impl TokenUserBuf {
    fn sid(&self) -> PSID {
        // SAFETY: the buffer was filled by GetTokenInformation(TokenUser), so it starts with a TOKEN_USER; `u64`
        // elements give the alignment it needs.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

fn token_user(token: &OwnedHandle) -> Result<TokenUserBuf, Error> {
    let mut len = 0u32;
    // SAFETY: a size query: no buffer, `len` is ours. It fails with "insufficient buffer" by design.
    unsafe { GetTokenInformation(raw(token), TokenUser, None, 0, &raw mut len) }.ok();
    let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
    // SAFETY: `buf` is at least `len` bytes and 8-aligned; the token has TOKEN_QUERY.
    unsafe { GetTokenInformation(raw(token), TokenUser, Some(buf.as_mut_ptr().cast()), len, &raw mut len) }
        .map_err(|e| Error::win("GetTokenInformation", &e))?;
    Ok(TokenUserBuf(buf))
}

fn current_user() -> Result<TokenUserBuf, Error> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo-handle for this process is always valid; `token` is ours and owned below.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }
        .map_err(|e| Error::win("OpenProcessToken", &e))?;
    token_user(&own(token))
}

/// Whether process `pid` runs as the same user as this process.
pub(crate) fn process_is_current_user(pid: u32) -> Result<bool, Error> {
    let me = current_user()?;
    // SAFETY: plain open by id; the handle is owned and closed on return.
    let process = own(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .map_err(|e| Error::win("OpenProcess", &e))?);
    let mut token = HANDLE::default();
    // SAFETY: the process handle is live and has query access; `token` is ours and owned below.
    unsafe { OpenProcessToken(raw(&process), TOKEN_QUERY, &raw mut token) }
        .map_err(|e| Error::win("OpenProcessToken", &e))?;
    let them = token_user(&own(token))?;
    // SAFETY: both SIDs point into buffers that are alive for the call.
    Ok(unsafe { EqualSid(me.sid(), them.sid()) }.is_ok())
}

/// The SDDL for "only the current user, full access, nothing inherited": `D:P(A;;GA;;;<sid>)`. The user's own SID
/// is used rather than `OW` (owner rights), because an elevated process's owner is the Administrators group.
pub(crate) fn current_user_only_sddl() -> Result<String, Error> {
    let me = current_user()?;
    let mut text = windows::core::PWSTR::null();
    // SAFETY: the SID is valid; on success `text` is a LocalAlloc'd string freed below.
    unsafe { ConvertSidToStringSidW(me.sid(), &raw mut text) }.map_err(|e| Error::win("ConvertSidToStringSidW", &e))?;
    // SAFETY: `text` is a NUL-terminated string from the call above.
    let sid = unsafe { text.to_string() };
    // SAFETY: `text` was allocated by LocalAlloc and is not used again.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    let sid = sid.map_err(|_| Error::invalid_input("ConvertSidToStringSidW", "the SID is not valid UTF-16"))?;
    Ok(format!("D:P(A;;GA;;;{sid})"))
}

/// A self-relative security descriptor built from SDDL; freed on drop.
pub(crate) struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SecurityDescriptor {
    pub(crate) fn from_sddl(sddl: &str) -> Result<Self, Error> {
        let sddl = wide("ConvertStringSecurityDescriptorToSecurityDescriptorW", sddl.as_ref())?;
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `sddl` is NUL-terminated and outlives the call; on success the descriptor is LocalAlloc'd and
        // owned by `Self`.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &raw mut descriptor,
                None,
            )
        }
        .map_err(|e| Error::win("ConvertStringSecurityDescriptorToSecurityDescriptorW", &e))?;
        Ok(Self(descriptor))
    }

    /// Only the current user may open what is created with this.
    pub(crate) fn current_user_only() -> Result<Self, Error> {
        Self::from_sddl(&current_user_only_sddl()?)
    }

    /// Attributes pointing at this descriptor; valid while `self` is.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            #[allow(clippy::cast_possible_truncation)]
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by LocalAlloc in the conversion call and freed only here.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}
