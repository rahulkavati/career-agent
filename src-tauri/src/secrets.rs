//! Secrets live in the OS keychain (macOS Keychain, Windows Credential Manager, Secret Service on Linux).
//!
//! Development builds only: every rebuild is a new program to macOS, which then asks again for permission to read
//! the keychain, stalling anything that needs the key. So a development build keeps its own copy of each secret it
//! has read, in the app's data folder, readable only by your account. Release builds use the keychain alone.
use crate::error::Result;

fn dev_copy(name: &str) -> Option<std::path::PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let home = std::path::PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?);
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or(home)
    } else {
        std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".local/share"))
    };
    Some(base.join(SERVICE).join("dev-secrets").join(name))
}

fn dev_write(name: &str, value: &str) {
    let Some(path) = dev_copy(name) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&path, value).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

const SERVICE: &str = "com.careeragent.desktop";
pub const AI_KEY: &str = "ai_api_key";

pub fn set(name: &str, value: &str) -> Result<()> {
    keyring::Entry::new(SERVICE, name)?.set_password(value)?;
    dev_write(name, value);
    Ok(())
}

pub fn get(name: &str) -> Result<Option<String>> {
    if let Some(v) = dev_copy(name).and_then(|p| std::fs::read_to_string(p).ok()).filter(|v| !v.is_empty()) {
        return Ok(Some(v));
    }
    match keyring::Entry::new(SERVICE, name)?.get_password() {
        Ok(v) => {
            dev_write(name, &v);
            Ok(Some(v))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn delete(name: &str) -> Result<()> {
    if let Some(p) = dev_copy(name) {
        let _ = std::fs::remove_file(p);
    }
    match keyring::Entry::new(SERVICE, name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
