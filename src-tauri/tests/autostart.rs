//! Changes the real autostart entry, but in a registry of its own.
//!
//! `RegOverridePredefKey` swaps the roots for this whole process, so the user's entry stays out of
//! reach. That is also why this file has a single test.

use cliprefine_lib::autostart;
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, REG_OPTION_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RRF_RT_REG_SZ, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW,
    RegOverridePredefKey, RegSetValueExW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run");
const RUN_PARENT: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion");
const NAME: PCWSTR = w!("ClipRefine");

/// Everyone can do anything, as an administrator can.
const WRITABLE: PCWSTR = w!("D:(A;;KA;;;WD)");
/// Everyone can only read, or delete the key itself to clean up.
const READ_ONLY: PCWSTR = w!("D:(A;;KRSD;;;WD)");

/// Volatile, so that Windows forgets the key even if this test is killed.
fn create(parent: HKEY, path: PCWSTR, access: PCWSTR) -> HKEY {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut key = HKEY::default();
    // SAFETY: every pointer outlives the call that uses it. The descriptor and the key are left to
    // the end of the process.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            access,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .unwrap();
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        RegCreateKeyExW(
            parent,
            path,
            0,
            None,
            REG_OPTION_VOLATILE,
            KEY_ALL_ACCESS,
            Some(&security),
            &mut key,
            None,
        )
        .ok()
        .unwrap();
    }
    key
}

fn write(run: HKEY, name: PCWSTR) {
    let command = [b'x', 0, 0, 0];
    // SAFETY: `run` is open and the name is a constant.
    unsafe { RegSetValueExW(run, name, 0, REG_SZ, Some(&command)) }
        .ok()
        .unwrap();
}

fn read(root: HKEY, name: PCWSTR) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: `size` is the size of the buffer.
    let result = unsafe {
        RegGetValueW(
            root,
            RUN,
            name,
            RRF_RT_REG_SZ,
            Some(&mut kind),
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let length = (size as usize / 2).saturating_sub(1);
    result
        .is_ok()
        .then(|| String::from_utf16_lossy(&text[..length]))
}

struct TestRegistry {
    path: HSTRING,
    root: HKEY,
}

impl TestRegistry {
    fn new() -> Self {
        let path = HSTRING::from(format!(r"Software\ClipRefine-test-{}", std::process::id()));
        let root = create(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), WRITABLE);
        Self { path, root }
    }

    /// Puts a new, empty key in place of `root` and returns its `Run` key.
    fn replace(&self, root: HKEY, name: PCWSTR, access: PCWSTR) -> HKEY {
        let replacement = create(self.root, name, WRITABLE);
        // First with full access: the keys on the way to a read-only one have to accept it.
        create(replacement, RUN_PARENT, WRITABLE);
        let run = create(replacement, RUN, access);
        // SAFETY: `replacement` stays open to the end of the process.
        unsafe { RegOverridePredefKey(root, replacement) }
            .ok()
            .unwrap();
        // Without this, a swap that did nothing would change the user's own entry.
        write(run, w!("swapped"));
        assert!(read(root, w!("swapped")).is_some());
        run
    }
}

impl Drop for TestRegistry {
    fn drop(&mut self) {
        // SAFETY: a null key brings the real roots back. Only the key made above is deleted.
        unsafe {
            let _ = RegOverridePredefKey(HKEY_LOCAL_MACHINE, HKEY::default());
            let _ = RegOverridePredefKey(HKEY_CURRENT_USER, HKEY::default());
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &self.path);
        }
    }
}

#[test]
fn autostart_belongs_to_the_user_alone() {
    let registry = TestRegistry::new();
    registry.replace(HKEY_CURRENT_USER, w!("user"), WRITABLE);
    let machine = registry.replace(HKEY_LOCAL_MACHINE, w!("admin"), WRITABLE);

    // As an administrator, who could also write the entry for every account.
    autostart::set(true).unwrap();
    assert_eq!(read(HKEY_LOCAL_MACHINE, NAME), None);
    let command = read(HKEY_CURRENT_USER, NAME).unwrap();
    assert!(command.ends_with(" --hidden"), "{command}");
    assert_eq!(autostart::is_enabled(), Ok(true));

    autostart::set(false).unwrap();
    assert_eq!(read(HKEY_CURRENT_USER, NAME), None);
    assert_eq!(autostart::is_enabled(), Ok(false));

    // An entry for every account that an earlier version left behind.
    write(machine, NAME);
    assert_eq!(autostart::is_enabled(), Ok(true));
    autostart::set(false).unwrap();
    assert_eq!(read(HKEY_LOCAL_MACHINE, NAME), None);

    // The same entry, but without the right to remove it.
    let machine = registry.replace(HKEY_LOCAL_MACHINE, w!("standard"), READ_ONLY);
    write(machine, NAME);
    let refused = autostart::set(false).unwrap_err();
    assert!(refused.contains("관리자 권한"), "{refused}");
    assert_eq!(autostart::is_enabled(), Ok(true));
}
