use std::path::PathBuf;

use suwayomi_source_host::{SourceRegistry, WasmSource, load_wasm_extensions};

#[tokio::test]
#[ignore = "requires WASM_EXTENSION_DIR and live network access"]
async fn wasm_popular() {
    let dir = PathBuf::from(std::env::var("WASM_EXTENSION_DIR").unwrap());
    let registry = SourceRegistry::<WasmSource>::new();
    let loaded = load_wasm_extensions(&registry, &dir).await.unwrap();
    assert_ne!(loaded.len(), 0);
    for (_, manifest) in loaded {
        for info in manifest.sources {
            let source = registry.get(info.id).unwrap();
            let page = source.popular(1).await.unwrap();
            assert_ne!(page.mangas.len(), 0);
            eprintln!("{}: {} popular entries", info.name, page.mangas.len());
        }
    }
}
