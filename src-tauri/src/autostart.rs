//! Starting ClipRefine when the user signs in.

use auto_launch::{AutoLaunch, WindowsEnableMode};

/// The installer removes the entry with this name, so it has to be the product name.
const NAME: &str = "ClipRefine";

fn entry() -> Result<AutoLaunch, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let program = program.to_string_lossy();
    Ok(AutoLaunch::new(
        NAME,
        &program,
        WindowsEnableMode::CurrentUser,
        &[crate::HIDDEN],
    ))
}

pub fn is_enabled() -> Result<bool, String> {
    entry()?.is_enabled().map_err(|e| e.to_string())
}

pub fn set(enabled: bool) -> Result<(), String> {
    let entry = entry()?;
    let changed = if enabled {
        entry.enable()
    } else {
        entry.disable()
    };
    changed.map_err(|e| e.to_string())?;
    // `disable` says nothing when it may not remove an entry for every account, which earlier
    // versions made when they ran as an administrator.
    if is_enabled()? != enabled {
        return Err(
            "모든 계정에 등록된 자동 실행은 ClipRefine을 관리자 권한으로 실행해야 바꿀 수 있습니다."
                .into(),
        );
    }
    Ok(())
}
