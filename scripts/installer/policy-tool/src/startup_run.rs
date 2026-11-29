//! Retire exact Run values in user hives that Windows has already loaded.
#[path = "../../../../src/app/setup_run_key.rs"]
mod setup_run_key;

use crate::{MAX_PRIVILEGED_ENTRIES, checked_account_sid};
use std::{
    ffi::OsStr,
    io,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
    System::Registry::{HKEY_USERS, RegEnumKeyExW},
};

fn loaded_account_sids() -> Result<Vec<String>, String> {
    let mut sids = Vec::new();
    for index in 0..=MAX_PRIVILEGED_ENTRIES as u32 {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                HKEY_USERS,
                index,
                name.as_mut_ptr(),
                &mut length,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        match status {
            ERROR_NO_MORE_ITEMS => return Ok(sids),
            ERROR_SUCCESS => {
                if let Ok(name) = String::from_utf16(&name[..length as usize])
                    && checked_account_sid(OsStr::new(&name)).is_ok()
                {
                    sids.push(name);
                }
            }
            _ => {
                return Err(format!(
                    "Could not enumerate loaded Windows user hives: {}",
                    io::Error::from_raw_os_error(status as i32)
                ));
            }
        }
    }
    Err("The loaded Windows user hive inventory is too large.".into())
}

pub(super) fn remove_loaded(image: &Path) -> Result<(), String> {
    let command = setup_run_key::command(&image.as_os_str().encode_wide().collect::<Vec<_>>());
    for sid in loaded_account_sids()? {
        let sid_wide: Vec<_> = sid.encode_utf16().collect();
        setup_run_key::set(&sid_wide, "Prismestra", &command, false).map_err(|error| {
            format!("Could not retire the legacy Prismestra Run value for {sid}: {error}")
        })?;
    }
    Ok(())
}
