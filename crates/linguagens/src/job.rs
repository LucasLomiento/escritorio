//! No Windows, cada servidor vai num Job Object que encerra tudo quando o último handle fecha: o servidor e o que ele
//! abriu (o `cargo check` do rust-analyzer, o `tsserver` do typescript-language-server) morrem juntos quando o app
//! larga o job, mesmo se o app cair. Nos outros sistemas o servidor sai sozinho quando a entrada dele fecha.

/// Só guardado: soltar fecha o handle, e o sistema encerra o que estiver no job.
#[cfg(windows)]
pub struct Job {
    _handle: std::os::windows::io::OwnedHandle,
}

#[cfg(not(windows))]
pub struct Job;

#[cfg(windows)]
pub fn prender(filho: &std::process::Child) -> Option<Job> {
    use std::ffi::c_void;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // SAFETY: cria um job anônimo e põe nele o processo filho (handle vivo, emprestado do `Child`); a estrutura de
    // limites é montada aqui e só lida pela chamada.
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return None;
        }
        let job = OwnedHandle::from_raw_handle(h as RawHandle);
        let mut limites: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            &limites as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 || AssignProcessToJobObject(h, filho.as_raw_handle() as HANDLE) == 0 {
            return None;
        }
        Some(Job { _handle: job })
    }
}

#[cfg(not(windows))]
pub fn prender(_filho: &std::process::Child) -> Option<Job> {
    Some(Job)
}
