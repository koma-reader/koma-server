#![cfg(target_pointer_width = "64")]

use suwayomi_core::{
    backup, chapter, config, download, extension, graphql, library, local, manga, opds, storage,
    syncyomi, track, update, user,
};

#[test]
fn compact_model_sizes() {
    const {
        assert!(size_of::<extension::ExtensionInfo>() == 176);
        assert!(size_of::<track::TrackSearch>() == 232);
        assert!(size_of::<download::DownloadChapter>() == 64);
    }
}

const _: () = {
    assert!(size_of::<backup::Error>() == 24);
    assert!(size_of::<chapter::Error>() == 32);
    assert!(size_of::<config::Error>() == 16);
    assert!(size_of::<download::Error>() == 32);
    assert!(size_of::<extension::Error>() == 32);
    assert!(size_of::<graphql::Error>() == 24);
    assert!(size_of::<library::Error>() == 24);
    assert!(size_of::<local::Error>() == 32);
    assert!(size_of::<manga::Error>() == 32);
    assert!(size_of::<opds::error::OpdsError>() == 24);
    assert!(size_of::<storage::Error>() == 24);
    assert!(size_of::<syncyomi::Error>() == 32);
    assert!(size_of::<update::Error>() == 32);
    assert!(size_of::<user::Error>() == 32);
    assert!(size_of::<Result<i32, graphql::Error>>() == 24);
    assert!(size_of::<Result<bool, graphql::Error>>() == 24);
    assert!(size_of::<Result<f32, graphql::Error>>() == 24);
};
