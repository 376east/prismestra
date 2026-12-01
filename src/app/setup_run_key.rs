//! The installed app and the CRT-independent Setup helper use the same Run-value rule.
use std::{
    ffi::c_void,
    io,
    ptr::{null, null_mut},
};

type Hkey = *mut c_void;
const HKEY_USERS: Hkey = -2147483645i32 as isize as Hkey;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_MORE_DATA: i32 = 234;
const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;
const KEY_CREATE_SUB_KEY: u32 = 0x0004;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        root: Hkey,
        name: *const u16,
        options: u32,
        access: u32,
        key: *mut Hkey,
    ) -> i32;
    fn RegCreateKeyExW(
        root: Hkey,
        name: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        access: u32,
        attributes: *const c_void,
        key: *mut Hkey,
        disposition: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        name: *const u16,
        reserved: *const u32,
        kind: *mut u32,
        data: *mut u8,
        bytes: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: Hkey,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        bytes: u32,
    ) -> i32;
    fn RegDeleteValueW(key: Hkey, name: *const u16) -> i32;
}

struct Key(Hkey);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn open_key(root: Hkey, name: &[u16], access: u32) -> io::Result<Option<Key>> {
    let mut key = null_mut();
    let status = unsafe { RegOpenKeyExW(root, name.as_ptr(), 0, access, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    checked(status)?;
    Ok(Some(Key(key)))
}

fn open_user_hive(sid: &[u16], access: u32) -> io::Result<Key> {
    let sid: Vec<_> = sid.iter().copied().chain([0]).collect();
    // Open the verified, already loaded user hive. Never fall back to .DEFAULT.
    open_key(HKEY_USERS, &sid, access)?
        .ok_or_else(|| io::Error::from_raw_os_error(ERROR_FILE_NOT_FOUND))
}

fn run_path() -> Vec<u16> {
    r"Software\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain([0])
        .collect()
}

fn checked(status: i32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

#[derive(PartialEq, Eq)]
enum RunValue {
    Absent,
    Owned,
    Other,
}

fn run_value(key: &Key, name: &[u16], command: &[u16]) -> io::Result<RunValue> {
    let mut kind = 0;
    let mut buffer = vec![0u16; command.len() + 1];
    let mut size = (buffer.len() * size_of::<u16>()) as u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            null(),
            &mut kind,
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND => Ok(RunValue::Absent),
        ERROR_MORE_DATA => Ok(RunValue::Other),
        _ => {
            checked(status)?;
            let owns_value = size.is_multiple_of(2)
                && matches!(kind, REG_SZ | REG_EXPAND_SZ)
                && buffer
                    .get(..size as usize / 2)
                    .is_some_and(|data| data.strip_suffix(&[0]).unwrap_or(data) == command);
            Ok(if owns_value {
                RunValue::Owned
            } else {
                RunValue::Other
            })
        }
    }
}

// The standalone Setup helper imports this module but only calls set().
#[allow(dead_code)]
pub(super) fn contains(sid: &[u16], name: &str, command: &[u16]) -> io::Result<bool> {
    let hive = open_user_hive(sid, KEY_QUERY_VALUE)?;
    let Some(key) = open_key(hive.0, &run_path(), KEY_QUERY_VALUE)? else {
        return Ok(false);
    };
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    Ok(run_value(&key, &name, command)? == RunValue::Owned)
}

pub(super) fn set(sid: &[u16], name: &str, command: &[u16], enable: bool) -> io::Result<i32> {
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    let run = run_path();
    let hive_access = if enable {
        KEY_CREATE_SUB_KEY
    } else {
        KEY_QUERY_VALUE
    };
    let hive = open_user_hive(sid, hive_access)?;
    let access = KEY_QUERY_VALUE | KEY_SET_VALUE;
    let key = if enable {
        let mut key = null_mut();
        checked(unsafe {
            RegCreateKeyExW(
                hive.0,
                run.as_ptr(),
                0,
                null(),
                0,
                access,
                null(),
                &mut key,
                null_mut(),
            )
        })?;
        Key(key)
    } else {
        let Some(key) = open_key(hive.0, &run, KEY_QUERY_VALUE)? else {
            return Ok(0);
        };
        key
    };
    let value = run_value(&key, &name, command)?;
    if enable {
        if value == RunValue::Other {
            return Ok(2);
        }
        let data: Vec<u16> = command.iter().copied().chain([0]).collect();
        checked(unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * size_of::<u16>()) as u32,
            )
        })?;
    } else if value == RunValue::Owned {
        let Some(writable) = open_key(hive.0, &run, access)? else {
            return Ok(0);
        };
        if run_value(&writable, &name, command)? == RunValue::Owned {
            let deleted = unsafe { RegDeleteValueW(writable.0, name.as_ptr()) };
            if deleted != ERROR_FILE_NOT_FOUND {
                checked(deleted)?;
            }
        }
    }
    Ok(0)
}

pub(super) fn command(path: &[u16]) -> Vec<u16> {
    let local_prefix = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];
    let path = path.strip_prefix(&local_prefix).unwrap_or(path);
    [b'"' as u16]
        .into_iter()
        .chain(path.iter().copied())
        .chain("\" --installed --autostart".encode_utf16())
        .collect()
}
