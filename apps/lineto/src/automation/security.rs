use std::{ffi::c_void, io, mem::size_of, ptr};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: The pointer was allocated by one of the Win32 conversion routines.
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn user_sid() -> io::Result<String> {
    let mut token = ptr::null_mut();
    // SAFETY: GetCurrentProcess is a valid pseudo-handle and token is a writable out parameter.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut length = 0;
    // SAFETY: Win32 supports a zero-length query to determine the required buffer size.
    unsafe {
        GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut length);
    }
    let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    // SAFETY: The buffer has TOKEN_USER alignment and at least length bytes.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: token was returned by OpenProcessToken.
    unsafe {
        CloseHandle(token);
    }
    if ok == 0 {
        return Err(error);
    }
    let mut sid = ptr::null_mut();
    // SAFETY: A successful TokenUser query returned a TOKEN_USER containing a SID valid while buffer lives.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _owner = Local(sid.cast());
    // SAFETY: The conversion routine returned a NUL-terminated UTF-16 buffer.
    let size = (0..)
        .find(|&i| unsafe { *sid.add(i) } == 0)
        .unwrap_or_default();
    Ok(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(sid, size)
    }))
}

pub fn create(address: &str) -> io::Result<NamedPipeServer> {
    let descriptor: Vec<_> = format!("D:P(A;;GA;;;{})", user_sid()?)
        .encode_utf16()
        .chain([0])
        .collect();
    let mut pointer = ptr::null_mut();
    // SAFETY: descriptor is NUL terminated and pointer is a writable out parameter.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut pointer,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let _owner = Local(pointer);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: pointer,
        bInheritHandle: 0,
    };
    // SAFETY: Both the descriptor and attributes remain alive for this call.
    unsafe {
        ServerOptions::new()
            .max_instances(1)
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                address,
                (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}
