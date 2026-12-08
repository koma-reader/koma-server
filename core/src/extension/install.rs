use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use super::Error;
use super::fetch::get_bytes;
use super::model::NetworkExtensionStore;
use super::parse::{decode_store, decompress_if_gzipped};

pub const ENGINE: u32 = 2;
pub const SUPPORTED_ENGINES: [u32; 2] = [1, 2];
const PINS: &str = ".pins.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub key: String,
    pub sequence: u64,
}

fn rejected(message: impl Into<String>) -> Error {
    Error::Rejected(message.into())
}

fn load_pins(dir: &Path) -> Result<HashMap<String, Pin>, Error> {
    match std::fs::read(dir.join(PINS)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(error) => Err(error.into()),
    }
}

fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = target.with_extension("part");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, target)?;
    Ok(())
}

fn save_pins(dir: &Path, pins: &HashMap<String, Pin>) -> Result<(), Error> {
    write_atomic(&dir.join(PINS), &serde_json::to_vec_pretty(pins)?)
}

pub fn verify(key: &str, bytes: &[u8], signature: &[u8]) -> Result<(), Error> {
    let key: [u8; 32] = STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|raw| raw.try_into().ok())
        .ok_or_else(|| rejected("store signing key is not a base64 Ed25519 key"))?;
    let signature: [u8; 64] = STANDARD
        .decode(String::from_utf8_lossy(signature).trim())
        .ok()
        .and_then(|raw| raw.try_into().ok())
        .ok_or_else(|| rejected("store signature is malformed"))?;
    VerifyingKey::from_bytes(&key)
        .and_then(|key| key.verify_strict(bytes, &Signature::from_bytes(&signature)))
        .map_err(|_| rejected("store signature does not verify"))
}

async fn signed_index(index_url: &str) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let bytes = decompress_if_gzipped(get_bytes(index_url).await?)?;
    let signature = get_bytes(&format!("{index_url}.sig")).await?;
    Ok((bytes, signature))
}

pub async fn pin_store(dir: &Path, index_url: &str) -> Result<bool, Error> {
    let mut pins = load_pins(dir)?;
    if pins.contains_key(index_url) {
        return Ok(true);
    }
    let Ok((bytes, signature)) = signed_index(index_url).await else {
        return Ok(false);
    };
    let document = decode_store(&bytes)?;
    verify(&document.signing_key, &bytes, &signature)?;
    pins.insert(
        index_url.to_owned(),
        Pin {
            key: document.signing_key,
            sequence: document.sequence.unwrap_or(0),
        },
    );
    save_pins(dir, &pins)?;
    Ok(true)
}

pub fn is_pinned(dir: &Path, index_url: &str) -> Result<bool, Error> {
    Ok(load_pins(dir)?.contains_key(index_url))
}

async fn verified_index(dir: &Path, index_url: &str) -> Result<NetworkExtensionStore, Error> {
    let mut pins = load_pins(dir)?;
    let pin = pins
        .get(index_url)
        .cloned()
        .ok_or_else(|| rejected(format!("store is not pinned: {index_url}")))?;
    let (bytes, signature) = signed_index(index_url).await?;
    verify(&pin.key, &bytes, &signature)?;
    let document = decode_store(&bytes)?;
    let sequence = document.sequence.unwrap_or(0);
    if sequence < pin.sequence {
        return Err(rejected(format!(
            "store index sequence {sequence} is older than {}",
            pin.sequence
        )));
    }
    pins.insert(index_url.to_owned(), Pin { sequence, ..pin });
    save_pins(dir, &pins)?;
    Ok(document)
}

fn package_path(dir: &Path, pkg_name: &str, extension: &str) -> Result<PathBuf, Error> {
    let valid = !pkg_name.is_empty()
        && !pkg_name.starts_with('.')
        && pkg_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if valid {
        Ok(dir.join(format!("{pkg_name}.{extension}")))
    } else {
        Err(rejected(format!("invalid package name: {pkg_name}")))
    }
}

pub fn wasm_path(dir: &Path, pkg_name: &str) -> Result<PathBuf, Error> {
    package_path(dir, pkg_name, "wasm")
}

pub async fn install(dir: &Path, index_url: &str, pkg_name: &str) -> Result<PathBuf, Error> {
    let target = wasm_path(dir, pkg_name)?;
    let document = verified_index(dir, index_url).await?;
    let extension = document
        .extension_list
        .iter()
        .flat_map(|list| &list.extensions)
        .find(|extension| extension.package_name == pkg_name)
        .ok_or_else(|| rejected(format!("{pkg_name} is not in {index_url}")))?;
    if !extension
        .engine
        .is_some_and(|engine| SUPPORTED_ENGINES.contains(&engine))
    {
        return Err(rejected(format!(
            "{pkg_name} needs engine {:?}, this server supports {SUPPORTED_ENGINES:?}",
            extension.engine
        )));
    }
    let (Some(wasm), Some(sha256)) = (&extension.wasm, &extension.sha256) else {
        return Err(rejected(format!("{pkg_name} has no wasm package")));
    };
    let wasm_url = Url::parse(index_url)
        .and_then(|base| base.join(wasm))
        .map_err(|error| rejected(error.to_string()))?;
    let bytes = get_bytes(wasm_url.as_str()).await?;
    let digest = sha256_hex(&bytes);
    if !digest.eq_ignore_ascii_case(sha256) {
        return Err(rejected(format!("{pkg_name} sha256 mismatch")));
    }
    let Some(descriptor) = &extension.descriptor else {
        write_atomic(&target, &bytes)?;
        return Ok(target);
    };
    let engine = dir.join("engines").join(format!("{digest}.wasm"));
    write_atomic(&engine, &bytes)?;
    let site = package_path(dir, pkg_name, "json")?;
    let file = serde_json::json!({ "engine": digest, "descriptor": descriptor });
    write_atomic(&site, &serde_json::to_vec_pretty(&file)?)?;
    remove(&target)?;
    Ok(site)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn remove(path: &Path) -> Result<(), Error> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

pub fn uninstall(dir: &Path, pkg_name: &str) -> Result<(), Error> {
    remove(&wasm_path(dir, pkg_name)?)?;
    remove(&package_path(dir, pkg_name, "json")?)
}

#[cfg(test)]
pub(crate) mod fixture {
    use std::collections::HashMap;
    use std::sync::Arc;

    use axum::Router;
    use axum::extract::State;
    use axum::http::{StatusCode, Uri};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use ed25519_dalek::{Signer, SigningKey};

    type Files = Arc<HashMap<String, Vec<u8>>>;

    async fn file(State(files): State<Files>, uri: Uri) -> (StatusCode, Vec<u8>) {
        files
            .get(uri.path())
            .map_or((StatusCode::NOT_FOUND, Vec::new()), |body| {
                (StatusCode::OK, body.clone())
            })
    }

    pub(crate) async fn serve(files: HashMap<String, Vec<u8>>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().fallback(file).with_state(Arc::new(files));
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{addr}")
    }

    pub(crate) fn index(key: &SigningKey, sequence: u64, pkg: &str, sha256: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "name": "Test", "badgeLabel": "T", "contact": {"website": "https://example.org"},
            "signingKey": STANDARD.encode(key.verifying_key().as_bytes()),
            "sequence": sequence,
            "extensionList": {"extensions": [{
                "name": "Demo", "packageName": pkg, "extensionLib": "1.6",
                "versionCode": 2, "versionName": "1.6.2", "contentWarning": "SAFE",
                "resources": {"apkUrl": "", "iconUrl": "icon.png"},
                "sources": [], "wasm": "wasm/demo.wasm", "sha256": sha256, "engine": 1
            }]}
        }))
        .unwrap()
    }

    pub(crate) fn store(
        signer: &SigningKey,
        body: Vec<u8>,
        wasm: &[u8],
    ) -> HashMap<String, Vec<u8>> {
        let sig = STANDARD.encode(signer.sign(&body).to_bytes()).into_bytes();
        HashMap::from([
            ("/index.json".to_owned(), body),
            ("/index.json.sig".to_owned(), sig),
            ("/wasm/demo.wasm".to_owned(), wasm.to_vec()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::fixture::{serve, store};
    use super::sha256_hex as sha;
    use super::{install, pin_store, uninstall, wasm_path};

    fn index(key: &SigningKey, sequence: u64, sha256: &str) -> Vec<u8> {
        super::fixture::index(key, sequence, "demo", sha256)
    }
    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("wasm-store-{}", uuid::Uuid::new_v4()))
    }

    #[tokio::test]
    async fn installs_verified_wasm_and_rejects_tampering() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let wasm = b"\0asm demo".to_vec();
        let dir = temp_dir();

        let base = serve(store(&key, index(&key, 5, &sha(&wasm)), &wasm)).await;
        let url = format!("{base}/index.json");
        assert!(install(&dir, &url, "demo").await.is_err());
        assert!(pin_store(&dir, &url).await.unwrap());
        let path = install(&dir, &url, "demo").await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), wasm);
        assert!(install(&dir, &url, "other").await.is_err());
        uninstall(&dir, "demo").unwrap();
        assert!(!path.exists());
        uninstall(&dir, "demo").unwrap();

        let older = serve(store(&key, index(&key, 4, &sha(&wasm)), &wasm)).await;
        let pins = std::fs::read_to_string(dir.join(".pins.json")).unwrap();
        std::fs::write(dir.join(".pins.json"), pins.replace(&base, &older)).unwrap();
        let err = install(&dir, &format!("{older}/index.json"), "demo")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("older"), "{err}");

        let other = SigningKey::from_bytes(&[9; 32]);
        let forged = serve(store(&other, index(&key, 6, &sha(&wasm)), &wasm)).await;
        let pins = std::fs::read_to_string(dir.join(".pins.json")).unwrap();
        std::fs::write(dir.join(".pins.json"), pins.replace(&older, &forged)).unwrap();
        let err = install(&dir, &format!("{forged}/index.json"), "demo")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("signature"), "{err}");

        let bad_hash = serve(store(&key, index(&key, 7, &sha(b"x")), &wasm)).await;
        let bad_url = format!("{bad_hash}/index.json");
        assert!(pin_store(&dir, &bad_url).await.unwrap());
        let err = install(&dir, &bad_url, "demo").await.unwrap_err();
        assert!(err.to_string().contains("sha256"), "{err}");
        assert!(!wasm_path(&dir, "demo").unwrap().exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn unsigned_stores_are_not_pinned_and_bad_names_are_refused() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let mut files = store(&key, index(&key, 1, ""), b"");
        files.remove("/index.json.sig");
        let base = serve(files).await;
        let dir = temp_dir();
        assert!(
            !pin_store(&dir, &format!("{base}/index.json"))
                .await
                .unwrap()
        );
        assert!(!dir.join(".pins.json").exists());
        for name in ["", "../x", ".hidden", "a/b", "a\\b"] {
            assert!(wasm_path(&dir, name).is_err(), "{name}");
        }
    }

    #[tokio::test]
    async fn descriptor_sites_share_one_engine_file() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let wasm = b"\0asm engine".to_vec();
        let mut document: serde_json::Value =
            serde_json::from_slice(&index(&key, 1, &sha(&wasm))).unwrap();
        document["extensionList"]["extensions"][0]["descriptor"] = serde_json::json!({"sites": []});
        let base = serve(store(&key, serde_json::to_vec(&document).unwrap(), &wasm)).await;
        let url = format!("{base}/index.json");
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(wasm_path(&dir, "demo").unwrap(), b"old").unwrap();
        assert!(pin_store(&dir, &url).await.unwrap());
        let site = install(&dir, &url, "demo").await.unwrap();
        assert_eq!(site, dir.join("demo.json"));
        let file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&site).unwrap()).unwrap();
        assert_eq!(file["engine"], sha(&wasm));
        assert_eq!(file["descriptor"], serde_json::json!({"sites": []}));
        let engine = dir.join("engines").join(format!("{}.wasm", sha(&wasm)));
        assert_eq!(std::fs::read(engine).unwrap(), wasm);
        assert!(!wasm_path(&dir, "demo").unwrap().exists());
        uninstall(&dir, "demo").unwrap();
        assert!(!site.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn accepts_engine_one_and_two_and_rejects_other_engines() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let wasm = b"\0asm engine".to_vec();
        let dir = temp_dir();

        for engine in [1_u32, 2_u32] {
            let mut document: serde_json::Value =
                serde_json::from_slice(&index(&key, u64::from(engine), &sha(&wasm))).unwrap();
            document["extensionList"]["extensions"][0]["engine"] = serde_json::json!(engine);
            let base = serve(store(&key, serde_json::to_vec(&document).unwrap(), &wasm)).await;
            let url = format!("{base}/index.json");
            assert!(pin_store(&dir, &url).await.unwrap());
            let installed = install(&dir, &url, "demo").await.unwrap();
            assert_eq!(std::fs::read(&installed).unwrap(), wasm);
            uninstall(&dir, "demo").unwrap();
        }

        let mut document: serde_json::Value =
            serde_json::from_slice(&index(&key, 3, &sha(&wasm))).unwrap();
        document["extensionList"]["extensions"][0]["engine"] = serde_json::json!(3);
        let base = serve(store(&key, serde_json::to_vec(&document).unwrap(), &wasm)).await;
        let url = format!("{base}/index.json");
        assert!(pin_store(&dir, &url).await.unwrap());
        let err = install(&dir, &url, "demo").await.unwrap_err();
        assert!(err.to_string().contains("engine"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
