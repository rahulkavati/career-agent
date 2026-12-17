//! Secrets live in the OS keychain (macOS Keychain, Windows Credential Manager, Secret Service on Linux).
use crate::error::Result;

const SERVICE: &str = "com.careeragent.desktop";
pub const AI_KEY: &str = "ai_api_key";

pub fn set(name: &str, value: &str) -> Result<()> {
    keyring::Entry::new(SERVICE, name)?.set_password(value)?;
    Ok(())
}

pub fn get(name: &str) -> Result<Option<String>> {
    match keyring::Entry::new(SERVICE, name)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn delete(name: &str) -> Result<()> {
    match keyring::Entry::new(SERVICE, name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
