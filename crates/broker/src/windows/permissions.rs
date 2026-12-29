//! Explicit user + SYSTEM ACLs on cache directories. Parser grants are restricted
//! to one random, temporary AppContainer profile per invocation.
use super::{os_error, wide};
use mirelle_core::{Code, Result};
use std::{
    fs::File,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::Threading::*,
};

struct Allocation(PSECURITY_DESCRIPTOR);
impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: allocations in this wrapper all require LocalFree.
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub(super) fn token(process: HANDLE) -> Result<OwnedHandle> {
    let mut raw = null_mut();
    // SAFETY: the output is a fresh handle on success, transferred exactly once.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut raw) == 0 {
            return Err(Code::Isolation);
        }
        Ok(OwnedHandle::from_raw_handle(raw))
    }
}

pub(super) fn token_info(token: &OwnedHandle, kind: TOKEN_INFORMATION_CLASS) -> Result<Vec<usize>> {
    let mut n = 0;
    // SAFETY: a size query followed by a suitably aligned, length-checked buffer.
    unsafe {
        GetTokenInformation(token.as_raw_handle(), kind, null_mut(), 0, &mut n);
        if n == 0 || n > 65536 {
            return Err(Code::Isolation);
        }
        let mut data = vec![0usize; (n as usize).div_ceil(size_of::<usize>())];
        if GetTokenInformation(
            token.as_raw_handle(),
            kind,
            data.as_mut_ptr().cast(),
            n,
            &mut n,
        ) == 0
        {
            return Err(Code::Isolation);
        }
        Ok(data)
    }
}

pub(super) fn sid_text(sid: PSID) -> Result<String> {
    let mut s = null_mut();
    // SAFETY: callers supply a valid token SID or one allocated by userenv.
    unsafe {
        if sid.is_null() || ConvertSidToStringSidW(sid, &mut s) == 0 {
            return Err(Code::Isolation);
        }
        let _memory = Allocation(s.cast());
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1;
        }
        String::from_utf16(std::slice::from_raw_parts(s, n)).map_err(|_| Code::Isolation)
    }
}

fn owner() -> Result<String> {
    // SAFETY: TokenUser returns a TOKEN_USER structure pointing into the buffer.
    unsafe {
        let t = token(GetCurrentProcess())?;
        let info = token_info(&t, TokenUser)?;
        sid_text((*info.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

fn descriptor(extra: &str, label: &str) -> Result<Allocation> {
    let s = wide(format!(
        "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{}){extra}{label}",
        owner()?
    ));
    let mut sd = null_mut();
    // SAFETY: input is terminated and the output becomes an owned allocation.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            s.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(Code::Isolation);
    }
    Ok(Allocation(sd))
}

fn dacl(sd: PSECURITY_DESCRIPTOR) -> Result<*mut ACL> {
    let mut acl = null_mut();
    let (mut present, mut defaulted) = (0, 0);
    // SAFETY: ACL remains owned by the enclosing security descriptor.
    if unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut acl, &mut defaulted) } == 0
        || present == 0
        || acl.is_null()
    {
        return Err(Code::Isolation);
    }
    Ok(acl)
}

pub(crate) fn private_dir(path: &Path) -> Result<()> {
    let sd = descriptor("", "")?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    // SAFETY: create with restrictive permissions from the first instant.
    if unsafe { CreateDirectoryW(wide(path).as_ptr(), &attrs) } == 0 {
        return Err(os_error());
    }
    Ok(())
}

fn apply_dir(path: &Path, rights: &str, low: bool) -> Result<()> {
    let sd = descriptor(rights, if low { "S:(ML;OICI;NW;;;LW)" } else { "" })?;
    let mut sacl = null_mut();
    let mut flags = PROTECTED_DACL_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // SAFETY: both ACLs and the path remain live until SetNamedSecurityInfoW returns.
    unsafe {
        if low {
            let (mut present, mut defaulted) = (0, 0);
            if GetSecurityDescriptorSacl(sd.0, &mut present, &mut sacl, &mut defaulted) == 0
                || present == 0
                || sacl.is_null()
            {
                return Err(Code::Isolation);
            }
            flags |= LABEL_SECURITY_INFORMATION;
        }
        if SetNamedSecurityInfoW(
            wide(path).as_ptr(),
            SE_FILE_OBJECT,
            flags,
            null_mut(),
            null_mut(),
            dacl(sd.0)?,
            sacl,
        ) != 0
        {
            return Err(Code::Isolation);
        }
    }
    Ok(())
}

fn grant(root: &Path, sid: PSID, with_tools: bool) -> Result<()> {
    let who = sid_text(sid)?;
    // No inheritable ACE on the root. Each child has its own narrower policy.
    apply_dir(root, &format!("(A;;GRGX;;;{who})"), false)?;
    apply_dir(&root.join("in"), &format!("(A;OICI;GRGX;;;{who})"), false)?;
    if with_tools {
        apply_dir(
            &root.join("tools"),
            &format!("(A;OICI;GRGX;;;{who})"),
            false,
        )?;
    }
    // On out itself: list, traverse and create files only. On new files:
    // read/write data, without granting deletion of the parent or changing ACLs.
    apply_dir(
        &root.join("out"),
        &format!("(A;;0x1200ab;;;{who})(A;OIIO;GRGW;;;{who})"),
        true,
    )
}

fn revoke(root: &Path, with_tools: bool) -> Result<()> {
    // Try every directory even if a previous one could not be restored.
    // The last grant must never survive solely because the first one failed.
    let mut result = Ok(());
    if with_tools {
        result = result.and(apply_dir(&root.join("tools"), "", false));
    }
    for dir in [root.join("in"), root.join("out")] {
        result = result.and(apply_dir(&dir, "", false));
    }
    result.and(apply_dir(root, "", false))
}

/// The worker cannot be started with a partial grant. Cleanup also runs
/// when setting the last ACL fails or the broker thread unwinds.
pub(super) fn with_grant(
    root: &Path,
    sid: PSID,
    with_tools: bool,
    work: impl FnOnce() -> Result<()>,
) -> Result<()> {
    struct Restore<'a> {
        root: &'a Path,
        tools: bool,
        pending: bool,
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            if self.pending {
                let _ = revoke(self.root, self.tools);
            }
        }
    }
    let mut guard = Restore {
        root,
        tools: with_tools,
        pending: true,
    };
    let result = grant(root, sid, with_tools).and_then(|()| work());
    revoke(root, with_tools)?;
    guard.pending = false;
    result
}

pub(super) fn reset_private(file: &File) -> Result<()> {
    apply_handle(file, descriptor("", "")?.0)
}

fn apply_handle(file: &File, sd: PSECURITY_DESCRIPTOR) -> Result<()> {
    // SAFETY: the file grants WRITE_DAC and the live descriptor owns its ACL.
    let status = unsafe {
        SetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl(sd)?,
            null(),
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(Code::Access)
    }
}

/// Compute the DACL of a normal, newly created child of the chosen parent.
/// This avoids leaking the private stage's ACL into a user-visible folder.
pub(super) struct Destination(PSECURITY_DESCRIPTOR);
impl Destination {
    pub(super) fn inherit(parent: &File, directory: bool) -> Result<Self> {
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ,
            GenericWrite: FILE_GENERIC_WRITE,
            GenericExecute: FILE_GENERIC_EXECUTE,
            GenericAll: FILE_ALL_ACCESS,
        };
        let mut sd = null_mut();
        let mut child = null_mut();
        // SAFETY: all handles and descriptors are valid for this call. The
        // inherited descriptor uses a different deallocator from GetSecurityInfo.
        unsafe {
            if GetSecurityInfo(
                parent.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut sd,
            ) != 0
            {
                return Err(Code::Access);
            }
            let _parent = Allocation(sd);
            let t = token(GetCurrentProcess())?;
            if CreatePrivateObjectSecurityEx(
                sd,
                null_mut(),
                &mut child,
                null(),
                i32::from(directory),
                SEF_DACL_AUTO_INHERIT | SEF_AVOID_PRIVILEGE_CHECK,
                t.as_raw_handle(),
                &mapping,
            ) == 0
            {
                return Err(Code::Access);
            }
        }
        Ok(Self(child))
    }
    pub(super) fn apply(&self, file: &File) -> Result<()> {
        // Propagate the destination ACL to existing staged children first.
        // SetSecurityInfo strips the INHERITED_ACE bits on the protected
        // root. Apply the complete descriptor to retain their provenance.
        apply_handle(file, self.0)?;
        let flags = SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ | SE_DACL_PROTECTED;
        // SAFETY: we own the child descriptor and the handle has WRITE_DAC.
        unsafe {
            if SetSecurityDescriptorControl(self.0, flags, flags) == 0
                || SetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, self.0)
                    == 0
            {
                reset_private(file)?;
                return Err(Code::Access);
            }
        }
        Ok(())
    }
}
impl Drop for Destination {
    fn drop(&mut self) {
        // SAFETY: owned result of CreatePrivateObjectSecurityEx.
        unsafe {
            DestroyPrivateObjectSecurity(&raw mut self.0);
        }
    }
}

/// Read back the installed ACL, including inherited entries. Only compare
/// within the test process. Never copy the account or SID into a test log.
#[cfg(test)]
fn access_text(path: &Path) -> Result<String> {
    let mut sd = null_mut();
    let mut encoded = null_mut();
    let mut length = 0;
    // SAFETY: both Win32 outputs are separately LocalFree-owned. Borrow
    // the wide string inside that lifetime and exclude the final NUL.
    unsafe {
        if GetNamedSecurityInfoW(
            wide(path).as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        ) != ERROR_SUCCESS
            || sd.is_null()
        {
            return Err(Code::Isolation);
        }
        let _sd = Allocation(sd);
        if ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut encoded,
            &mut length,
        ) == 0
            || encoded.is_null()
        {
            return Err(Code::Isolation);
        }
        let _encoded = Allocation(encoded.cast());
        if !(1..=1048576).contains(&length) {
            return Err(Code::Isolation);
        }
        let mut n = 0;
        while n < length as usize && *encoded.add(n) != 0 {
            n += 1;
        }
        let data = std::slice::from_raw_parts(encoded, n);
        String::from_utf16(data).map_err(|_| Code::Isolation)
    }
}

#[cfg(test)]
pub(super) fn names_worker(path: &Path, sid: PSID) -> Result<bool> {
    Ok(access_text(path)?.contains(&format!(";{})", sid_text(sid)?)))
}

#[cfg(test)]
mod publication;
