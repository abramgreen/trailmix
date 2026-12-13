//! Child processes: no console window, below-normal priority, and tied to a
//! Job Object so ffmpeg dies with TrailMix even if TrailMix crashes.

use std::{path::Path, process::Stdio, sync::OnceLock};

use tokio::process::{Child, Command};

pub fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    cmd
}

#[cfg(windows)]
pub fn adopt(child: &Child) {
    use windows::Win32::{Foundation::HANDLE, System::JobObjects::AssignProcessToJobObject};
    if let (Some(job), Some(process)) = (job(), child.raw_handle()) {
        unsafe {
            let _ = AssignProcessToJobObject(HANDLE(job as _), HANDLE(process));
        }
    }
}

#[cfg(not(windows))]
pub fn adopt(_child: &Child) {}

/// The job handle, stored as an integer so it can live in a static. It is
/// never closed: the OS closes it at exit, which kills every child.
#[cfg(windows)]
fn job() -> Option<usize> {
    use windows::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    static JOB: OnceLock<Option<usize>> = OnceLock::new();
    *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .ok()?;
        Some(job.0 as usize)
    })
}
