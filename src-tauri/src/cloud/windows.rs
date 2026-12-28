//! Read the setup helper's current-user DPAPI blob. The installer never passes
//! keys to the app on the command line, in its environment, or through the UI.
use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
};
use zeroize::Zeroize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pairing {
    protocol: String,
    url: String,
    token: String,
}

fn unprotect(mut bytes: Vec<u8>) -> Result<Pairing> {
    ensure!(!bytes.is_empty() && bytes.len() <= 8192, "Invalid pairing");
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI borrows the input only for this call. A successful call
    // returns a buffer owned by the caller, to be released with LocalFree.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    ensure!(ok != 0 && !output.pbData.is_null(), "Cannot read pairing");
    // SAFETY: the buffer is non-null and exclusively owned here. Parse into
    // owned strings, wipe the plaintext and release even on invalid JSON.
    let result = unsafe {
        let plain = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let data = serde_json::from_slice(plain);
        plain.zeroize();
        LocalFree(output.pbData.cast());
        data
    };
    Ok(result?)
}

pub(super) fn load(store: &Store) -> Result<Option<(Config, PathBuf)>> {
    // Setup pairs only the default workspace. Never inherit credentials when
    // running with a directory override or with a manually configured origin.
    if env::var_os("TAURIS_DATA_DIR").is_some() || store.dir != crate::data_dir() {
        return Ok(None);
    }
    let dir = store
        .dir
        .parent()
        .context("No user profile")?
        .join("TaurisCloud");
    let path = dir.join("desktop.bin");
    if !path.try_exists()? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(8193).read_to_end(&mut bytes)?;
    let pairing = unprotect(bytes)?;
    // Keep the setup compatibility marker contiguous in optimized builds.
    let legacy = std::hint::black_box("tauris-cloud-desktop-dpapi-v1");
    let independent = std::hint::black_box("tauris-cloud-independent-v2");
    let tools = std::hint::black_box("tauris-cloud-tools-v3");
    let bulk = std::hint::black_box("tauris-cloud-bulk-v4");
    let current = std::hint::black_box("tauris-cloud-workspace-v5");
    ensure!(
        pairing.protocol == legacy
            || pairing.protocol == independent
            || pairing.protocol == tools
            || pairing.protocol == bulk
            || pairing.protocol == current,
        "Wrong setup version"
    );
    let mut config = Config::new(&pairing.url, pairing.token).context("Invalid pairing")?;
    // Installing a newer app alone must not expand an old pairing's access.
    config.workspace = pairing.protocol == current;
    config.tools = pairing.protocol == tools || pairing.protocol == bulk || config.workspace;
    Ok(Some((config, dir.join("desktop-status.json"))))
}
