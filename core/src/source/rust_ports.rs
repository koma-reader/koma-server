use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ext_common::Net;

use suwayomi_source_api::{SourceError, SourceInfo};

use super::{HostHttp, SourceRegistry};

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

pub struct Port {
    pkg: &'static str,
    name: &'static str,
    lang: &'static str,
    version_code: i64,
    content_warning: i64,
}

const HENTAIFOX: Port = Port {
    pkg: "eu.kanade.tachiyomi.extension.all.hentaifox",
    name: "HentaiFox",
    lang: "all",
    version_code: 10,
    content_warning: 2,
};

const COMIX: Port = Port {
    pkg: "eu.kanade.tachiyomi.extension.en.comix",
    name: "Comix",
    lang: "en",
    version_code: 68,
    content_warning: 1,
};

pub type Registered = Vec<(&'static Port, SourceInfo)>;

fn add(
    registry: &SourceRegistry,
    registered: &mut Registered,
    port: &'static Port,
    source: impl super::Source + 'static,
) {
    let info = source.info().clone();
    registry.register(info.id, Arc::new(source));
    registered.push((port, info));
}

pub fn register(registry: &SourceRegistry) -> Result<Registered, SourceError> {
    let mut registered = Vec::new();
    let net = Net::Host(Arc::new(HostHttp::new(USER_AGENT)?));
    if enabled("HENTAIFOX") {
        for lang in ["en", "ja", "zh", "ko", "all"] {
            add(
                registry,
                &mut registered,
                &HENTAIFOX,
                hentaifox::HentaiFox::new(lang, net.clone(), Arc::new(now_ms)),
            );
        }
    }
    if enabled("COMIX") {
        add(
            registry,
            &mut registered,
            &COMIX,
            comix::Comix::new(net, Arc::new(now_ms)),
        );
    }
    Ok(registered)
}

pub async fn persist(conn: &turso::Connection, registered: &Registered) -> turso::Result<()> {
    for (port, info) in registered {
        conn.execute(
            "INSERT INTO extension (apk_name, name, pkg_name, version_name, version_code, lang, is_installed, extension_lib, content_warning) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, '1.6', ?7) \
             ON CONFLICT(pkg_name) DO UPDATE SET name = excluded.name, version_name = excluded.version_name, version_code = excluded.version_code, is_installed = 1, content_warning = excluded.content_warning",
            (
                format!("{}.rs", port.pkg),
                port.name,
                port.pkg,
                format!("1.6.{}", port.version_code),
                port.version_code,
                port.lang,
                port.content_warning,
            ),
        )
        .await?;
        conn.execute(
            "INSERT INTO source (id, name, lang, extension, content_warning) \
             SELECT ?1, ?2, ?3, id, ?4 FROM extension WHERE pkg_name = ?5 \
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, lang = excluded.lang, extension = excluded.extension, content_warning = excluded.content_warning",
            (
                info.id,
                info.name.as_str(),
                info.lang.as_str(),
                port.content_warning,
                port.pkg,
            ),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SourceRegistry, register};

    #[test]
    fn registers_ported_sources_by_original_id() {
        let registry = SourceRegistry::new();
        let registered = register(&registry).expect("register");
        assert!(registry.get(7_945_033_982_379_409_892).is_some());
        assert_eq!(registry.len(), 6);
        assert_eq!(registered.len(), 6);
    }
}
