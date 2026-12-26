use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::{PrefValue, UnsupportedWebView, WasmSource};
use crate::{HostHttp, SourceRegistry, load_wasm_extensions, load_wasm_files};

fn engine() -> Vec<u8> {
    let manifest = r#"{"pkg":"demo","name":"Demo","lang":"en","versionCode":1,"contentWarning":0,"sources":[{"id":1,"name":"Demo","lang":"en","supportsLatest":false,"isConfigurable":true,"displayName":"Demo"}]}"#;
    let page = r#"{"mangas":[],"hasNextPage":false}"#;
    let enabled = r#"{"mangas":[],"hasNextPage":true}"#;
    wat::parse_str(format!(r#"
    (component
      (core module $m
        (memory (export "memory") 1)
        (global $enabled (mut i32) (i32.const 0))
        (data (i32.const 100) "{manifest}")
        (data (i32.const 400) "{page}")
        (data (i32.const 500) "{enabled}")
        (data (i32.const 600) "[]")
        (func (export "realloc") (param i32 i32 i32 i32) (result i32) i32.const 1024)
        (func (export "configure") (param i32 i32) (result i32)
          (if (local.get 1) (then (i32.store8 (i32.const {id}) (i32.load8_u (local.get 0)))))
          i32.const 0)
        (func (export "manifest") (result i32)
          (i32.store (i32.const 16) (i32.const 100))
          (i32.store (i32.const 20) (i32.const {length}))
          i32.const 16)
        (func (export "call") (param i64 i32 i32) (result i32)
          (if (i32.eq (i32.load8_u offset=11 (local.get 1)) (i32.const 115))
            (then
              (global.set $enabled (i32.const 1))
              (i32.store (i32.const 4) (i32.const 600))
              (i32.store (i32.const 8) (i32.const 2)))
            (else
              (i32.store (i32.const 4) (select (i32.const 500) (i32.const 400) (global.get $enabled)))
              (i32.store (i32.const 8) (select (i32.const {yes}) (i32.const {no}) (global.get $enabled)))))
          i32.const 0))
      (core instance $i (instantiate $m))
      (alias core export $i "memory" (core memory $mem))
      (alias core export $i "realloc" (core func $alloc))
      (func $configure (param "descriptor" string) (result (result (error string)))
        (canon lift (core func $i "configure") (memory $mem) (realloc $alloc)))
      (func $manifest (result string) (canon lift (core func $i "manifest") (memory $mem)))
      (func $call (param "source-id" s64) (param "call" string) (result (result string (error string)))
        (canon lift (core func $i "call") (memory $mem) (realloc $alloc)))
      (type $fetched (record (field "content-type" string) (field "body" (list u8))))
      (func $fetch (param "source-id" s64) (param "page" string) (result (result $fetched (error string)))
        (canon lift (core func $i "call") (memory $mem) (realloc $alloc)))
      (instance $source
        (export "fetched" (type $fetched))
        (export "configure" (func $configure))
        (export "manifest" (func $manifest))
        (export "call" (func $call))
        (export "fetch-image" (func $fetch))
        (export "fetch-thumbnail" (func $fetch)))
      (export "suwayomi:extension/source@0.1.0" (instance $source)))
    "#,
        id = 100 + manifest.find(r#""id":1"#).unwrap() + 5,
        length = manifest.len(),
        manifest = manifest.escape_default(),
        page = page.escape_default(),
        enabled = enabled.escape_default(),
        yes = enabled.len(),
        no = page.len(),
    )).unwrap()
}

fn registry(root: &Path) -> SourceRegistry<WasmSource> {
    let registry = SourceRegistry::new();
    registry
        .set_wasm_webview(
            Arc::new(HostHttp::new("test").unwrap()),
            Arc::new(UnsupportedWebView {}),
            Some(root.join("cache")),
        )
        .unwrap();
    registry
}

#[tokio::test]
async fn empty_boot_and_idle_sweep_leave_host_uninitialized() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    assert_eq!(
        load_wasm_extensions(&registry, dir.path()).await.unwrap(),
        Vec::new()
    );
    registry.evict_idle(Duration::ZERO, Some(Duration::ZERO));
    assert!(!registry.wasm_host.initialized());
    assert!(!dir.path().join("cache").exists());
}

#[tokio::test]
async fn replaced_engine_is_rejected_after_eviction_and_on_lazy_boot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.wasm");
    let mut bytes = engine();
    fs::write(&path, &bytes).unwrap();
    let installed = registry(dir.path());
    load_wasm_files(&installed, vec![path.clone()])
        .await
        .unwrap();
    installed.evict_idle(Duration::ZERO, Some(Duration::ZERO));
    let boot = registry(dir.path());
    load_wasm_extensions(&boot, dir.path()).await.unwrap();

    bytes.extend_from_slice(&[0, 2, 1, b'x']);
    fs::write(&path, bytes).unwrap();
    for registry in [&installed, &boot] {
        let source = registry.get(1).unwrap();
        assert!(source.extension.runtime().component.is_none());
        let error = source.popular(1).await.unwrap_err();
        assert!(error.to_string().contains("SHA-256 mismatch"), "{error}");
        assert!(source.extension.host.components.lock().unwrap().is_empty());
        assert!(source.extension.runtime().component.is_none());
    }
    let updated = registry(dir.path());
    load_wasm_files(&updated, vec![path]).await.unwrap();
    assert!(updated.get(1).unwrap().popular(1).await.is_ok());
}

#[tokio::test]
async fn eager_install_warms_lazy_boot_and_first_call_hits_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.wasm");
    fs::write(&path, engine()).unwrap();
    let installed = registry(dir.path());
    let loaded = load_wasm_files(&installed, vec![path.clone()])
        .await
        .unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(
        installed
            .get(1)
            .unwrap()
            .extension
            .runtime()
            .component
            .is_some()
    );
    drop(installed);

    let boot = registry(dir.path());
    assert_eq!(
        load_wasm_extensions(&boot, dir.path()).await.unwrap(),
        loaded
    );
    let source = boot.get(1).unwrap();
    let host = &source.extension.host;
    let cache = host.cache.as_ref().unwrap();
    assert_eq!(cache.cache_hits() + cache.cache_misses(), 0);
    assert!(host.components.lock().unwrap().is_empty());
    assert!(source.extension.runtime().component.is_none());
    assert!(source.extension.runtime().pool.is_empty());
    assert!(!source.popular(1).await.unwrap().has_next_page);
    assert_eq!(cache.cache_hits(), 1);
    let update = registry(dir.path());
    assert_eq!(load_wasm_files(&update, vec![path]).await.unwrap(), loaded);
    assert_eq!(update.get(1).unwrap().extension.runtime().pool.len(), 1);
}

fn descriptor(dir: &Path, id: u8) {
    fs::write(
        dir.join(format!("{id}.json")),
        format!(r#"{{"engine":"demo","descriptor":{id}}}"#),
    )
    .unwrap();
}

#[tokio::test]
async fn changed_engine_descriptor_or_schema_forces_manifest_extraction() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("engines")).unwrap();
    let wasm = root.join("engines/demo.wasm");
    let mut bytes = engine();
    fs::write(&wasm, &bytes).unwrap();
    descriptor(root, 1);
    let manifests = root.join("cache/manifests");
    let boot = registry(root);
    load_wasm_extensions(&boot, root).await.unwrap();
    let entry = fs::read_dir(&manifests)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut cached: serde_json::Value = serde_json::from_slice(&fs::read(&entry).unwrap()).unwrap();
    cached["schema_version"] = 0.into();
    fs::write(&entry, cached.to_string()).unwrap();
    let stale = registry(root);
    load_wasm_extensions(&stale, root).await.unwrap();
    assert!(
        stale
            .get(1)
            .unwrap()
            .extension
            .runtime()
            .component
            .is_some()
    );
    fs::remove_file(root.join("1.json")).unwrap();
    descriptor(root, 2);
    let changed = registry(root);
    load_wasm_extensions(&changed, root).await.unwrap();
    assert!(
        changed
            .get(2)
            .unwrap()
            .extension
            .runtime()
            .component
            .is_some()
    );
    bytes.extend_from_slice(&[0, 2, 1, b'x']);
    fs::write(wasm, bytes).unwrap();
    let updated = registry(root);
    load_wasm_extensions(&updated, root).await.unwrap();
    assert!(
        updated
            .get(2)
            .unwrap()
            .extension
            .runtime()
            .component
            .is_some()
    );
    assert_eq!(fs::read_dir(manifests).unwrap().count(), 3);
}

#[tokio::test]
async fn idle_eviction_preserves_active_calls_and_replays_preferences() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("demo.wasm"), engine()).unwrap();
    let registry = registry(dir.path());
    load_wasm_extensions(&registry, dir.path()).await.unwrap();
    let source = registry.get(1).unwrap();
    let extension = &source.extension;
    let host = &extension.host;
    source
        .set_preference(0, PrefValue::Bool(true))
        .await
        .unwrap();
    assert_eq!(extension.runtime().pool.len(), 1);
    registry.evict_idle(Duration::MAX, Some(Duration::MAX));
    assert_eq!(extension.runtime().pool.len(), 1);
    registry.evict_idle(Duration::ZERO, None);
    assert!(extension.runtime().pool.is_empty());
    assert!(extension.runtime().component.is_some());
    assert!(source.popular(1).await.unwrap().has_next_page);
    let call = extension.acquire().await.unwrap();
    registry.evict_idle(Duration::ZERO, Some(Duration::ZERO));
    assert!(extension.runtime().component.is_some());
    drop(call);
    assert!(source.popular(1).await.unwrap().has_next_page);
    registry.evict_idle(Duration::MAX, Some(Duration::ZERO));
    assert!(extension.runtime().pool.is_empty());
    assert!(extension.runtime().component.is_none());
    assert!(host.components.lock().unwrap().is_empty());
    assert!(source.popular(1).await.unwrap().has_next_page);
    assert_eq!(host.cache.as_ref().unwrap().cache_hits(), 1);
}

#[tokio::test]
async fn unregister_releases_only_the_last_shared_component() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("engines")).unwrap();
    fs::write(root.join("engines/demo.wasm"), engine()).unwrap();
    descriptor(root, 1);
    descriptor(root, 2);
    let registry = registry(root);
    load_wasm_extensions(&registry, root).await.unwrap();
    let one = registry.get(1).unwrap();
    let two = registry.get(2).unwrap();
    let host = &one.extension.host;
    assert_eq!(host.components.lock().unwrap().len(), 1);
    registry.unregister(1);
    assert!(registry.get(1).is_none());
    assert!(one.extension.runtime().component.is_none());
    assert!(one.extension.runtime().pool.is_empty());
    assert!(one.popular(1).await.is_err());
    assert!(two.popular(1).await.is_ok());
    assert_eq!(host.components.lock().unwrap().len(), 1);
    registry.unregister(2);
    assert!(two.extension.runtime().component.is_none());
    assert!(two.extension.runtime().pool.is_empty());
    assert!(host.components.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn read_only_artifacts_fall_back_to_uncached_loading() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let artifacts = dir.path().join("cache/artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    fs::set_permissions(&artifacts, fs::Permissions::from_mode(0o555)).unwrap();
    if tempfile::NamedTempFile::new_in(&artifacts).is_ok() {
        return;
    }
    fs::write(dir.path().join("demo.wasm"), engine()).unwrap();
    let registry = registry(dir.path());
    load_wasm_extensions(&registry, dir.path()).await.unwrap();
    let source = registry.get(1).unwrap();
    assert!(source.extension.host.cache.is_none());
    assert!(source.popular(1).await.is_ok());
}

#[tokio::test]
async fn invalid_cache_root_falls_back_to_uncached_loading() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("cache"), b"blocked").unwrap();
    fs::write(dir.path().join("demo.wasm"), engine()).unwrap();
    let registry = registry(dir.path());
    load_wasm_extensions(&registry, dir.path()).await.unwrap();
    let source = registry.get(1).unwrap();
    assert!(source.extension.host.cache.is_none());
    assert!(source.popular(1).await.is_ok());
}

#[tokio::test]
async fn staged_site_reloads_from_published_path_on_live_host() {
    let dir = tempfile::tempdir().unwrap();
    let live = registry(dir.path());
    let staged = live.stage_wasm(dir.path());
    let temp = tempfile::tempdir_in(dir.path()).unwrap();
    fs::create_dir(temp.path().join("engines")).unwrap();
    fs::write(temp.path().join("engines/demo.wasm"), engine()).unwrap();
    descriptor(temp.path(), 1);
    load_wasm_files(&staged, vec![temp.path().join("1.json")])
        .await
        .unwrap();
    fs::rename(temp.path().join("engines"), dir.path().join("engines")).unwrap();
    fs::rename(temp.path().join("1.json"), dir.path().join("1.json")).unwrap();
    live.register_staged(&staged, 1);
    drop(staged);
    drop(temp);
    let source = live.get(1).unwrap();
    assert!(Arc::ptr_eq(
        live.wasm_host.get().unwrap(),
        &source.extension.host
    ));
    assert!(source.extension.host.cache.is_some());
    live.evict_idle(Duration::ZERO, Some(Duration::ZERO));
    assert!(source.popular(1).await.is_ok());
}
