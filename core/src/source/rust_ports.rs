use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ext_common::Net;

use suwayomi_source_api::SourceError;

use super::SourceRegistry;

const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Mobile Safari/537.36";

fn enabled(unit: &str) -> bool {
    std::env::var(format!("RUST_ANYTHING_UNIT_{unit}")).map_or(true, |value| value != "original")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

fn add(registry: &SourceRegistry, source: impl super::Source + 'static) {
    registry.register(source.info().id, Arc::new(source));
}

pub fn register(registry: &SourceRegistry) -> Result<(), SourceError> {
    if enabled("HENTAIFOX") {
        for lang in ["en", "ja", "zh", "ko", "all"] {
            add(
                registry,
                hentaifox::HentaiFox::new(lang, Net::live(USER_AGENT)?, Arc::new(now_ms)),
            );
        }
    }
    if enabled("COMIX") {
        add(
            registry,
            comix::Comix::new(Net::live(USER_AGENT)?, Arc::new(now_ms)),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SourceRegistry, register};

    #[test]
    fn registers_ported_sources_by_original_id() {
        let registry = SourceRegistry::new();
        register(&registry).expect("register");
        assert!(registry.get(7_945_033_982_379_409_892).is_some());
        assert_eq!(registry.len(), 6);
    }
}
