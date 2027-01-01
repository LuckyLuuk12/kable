//! Encrypts tokens before they are saved.
//!
//! The key is kept in the keyring of the operating system. Only without a working keyring it is saved as a file
//! in Kable's folder, because a key next to the data it protects is of little use.

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use base64::{engine::general_purpose::STANDARD, Engine};
use keyring::Entry;
use rand::rngs::OsRng;
use rand::RngCore;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use tokio::sync::OnceCell;

const KEY_FILENAME: &str = "token.key";
const NONCE_SIZE: usize = 12;
const KEY_SIZE: usize = 32;

type KeyBytes = [u8; KEY_SIZE];

/// The key does not change while Kable runs.
static KEY: OnceCell<KeyBytes> = OnceCell::const_new();

async fn key() -> Result<&'static KeyBytes, String> {
    KEY.get_or_try_init(|| async {
        tokio::task::spawn_blocking(get_or_create_key)
            .await
            .map_err(|error| format!("Reading the token key was interrupted: {error}"))?
    })
    .await
}

fn get_or_create_key() -> Result<KeyBytes, String> {
    let path: PathBuf = crate::system::fs::launcher_dir()?.join(KEY_FILENAME);
    let file_key = read_key_file(&path)?;

    let entry = match Entry::new("kable", KEY_FILENAME) {
        Ok(entry) => entry,
        Err(_) => return file_key.map_or_else(|| create_key_file(&path), Ok),
    };

    if let Some(key) = entry.get_password().ok().and_then(|stored| decode_key(&stored)) {
        // Older versions always saved a copy next to the encrypted tokens.
        if file_key == Some(key) {
            remove_key_file(&path);
        }

        return Ok(key);
    }

    let key = file_key.unwrap_or_else(random_key);
    let is_stored =
        entry.set_password(&STANDARD.encode(key)).is_ok() && entry.get_password().ok().and_then(|stored| decode_key(&stored)) == Some(key);

    if is_stored {
        if file_key.is_some() {
            remove_key_file(&path);
        }
    } else if file_key.is_none() {
        write_key_file(&path, &key)?;
    }

    Ok(key)
}

fn random_key() -> KeyBytes {
    let mut key = [0u8; KEY_SIZE];
    OsRng.fill_bytes(&mut key);
    key
}

fn decode_key(stored: &str) -> Option<KeyBytes> {
    STANDARD.decode(stored).ok()?.try_into().ok()
}

fn read_key_file(path: &Path) -> Result<Option<KeyBytes>, String> {
    match std::fs::read(path) {
        Ok(bytes) => bytes.try_into().map(Some).map_err(|_| format!("The token key {} is damaged", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Failed to read the token key {}: {error}", path.display())),
    }
}

fn create_key_file(path: &Path) -> Result<KeyBytes, String> {
    let key = random_key();
    write_key_file(path, &key)?;
    Ok(key)
}

fn write_key_file(path: &Path, key: &KeyBytes) -> Result<(), String> {
    let describe = |error: std::io::Error| format!("Failed to save the token key {}: {error}", path.display());

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(describe)?;
    }

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);

    // Set at creation, so that others can't read it for even a moment.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    options.open(path).and_then(|mut file| file.write_all(key)).map_err(describe)
}

fn remove_key_file(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        crate::Logger::warn(&format!("Failed to remove the copy of the token key {}: {error}", path.display()), None);
    }
}

/// Encrypt a token string
pub async fn encrypt_token(token: &str) -> Result<String, String> {
    let key_bytes = key().await?;
    let key = Key::<Aes256Gcm>::from_slice(key_bytes);
    let cipher = Aes256Gcm::new(key);
    let mut nonce_bytes = [0u8; NONCE_SIZE];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher.encrypt(nonce, token.as_bytes()).map_err(|e| format!("Encrypt error: {}", e))?;
    // Store nonce + ciphertext as base64
    let mut combined = Vec::with_capacity(NONCE_SIZE + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(STANDARD.encode(&combined))
}

/// Decrypt a token string
pub async fn decrypt_token(data: &str) -> Result<String, String> {
    let key_bytes = key().await?;
    let key = Key::<Aes256Gcm>::from_slice(key_bytes);
    let cipher = Aes256Gcm::new(key);
    let combined = STANDARD.decode(data).map_err(|e| format!("Base64 decode error: {}", e))?;
    if combined.len() < NONCE_SIZE {
        return Err("Invalid encrypted token format".to_string());
    }
    let nonce = Nonce::from_slice(&combined[..NONCE_SIZE]);
    let ciphertext = &combined[NONCE_SIZE..];
    let plaintext = cipher.decrypt(nonce, ciphertext).map_err(|e| format!("Decrypt error: {:?}", e))?;
    String::from_utf8(plaintext).map_err(|e| format!("UTF8 error: {}", e))
}
