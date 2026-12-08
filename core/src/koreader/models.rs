use super::http::ProgressResponse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumMethod {
    Binary,
    Filename,
}

impl ChecksumMethod {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim().trim_matches('"');
        if trimmed.eq_ignore_ascii_case("BINARY") {
            Some(Self::Binary)
        } else if trimmed.eq_ignore_ascii_case("FILENAME") {
            Some(Self::Filename)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictStrategy {
    Prompt,
    KeepLocal,
    KeepRemote,
    Disabled,
}

impl ConflictStrategy {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim().trim_matches('"');
        if trimmed.eq_ignore_ascii_case("PROMPT") {
            Some(Self::Prompt)
        } else if trimmed.eq_ignore_ascii_case("KEEP_LOCAL") {
            Some(Self::KeepLocal)
        } else if trimmed.eq_ignore_ascii_case("KEEP_REMOTE") {
            Some(Self::KeepRemote)
        } else if trimmed.eq_ignore_ascii_case("DISABLED") {
            Some(Self::Disabled)
        } else {
            None
        }
    }

    #[must_use]
    pub fn uses_remote_progress(self) -> bool {
        matches!(self, Self::Prompt | Self::KeepRemote)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncSettings {
    pub progress_url: String,
    pub username: String,
    pub userkey: String,
    pub device_id: String,
    pub checksum_method: ChecksumMethod,
    pub forward_strategy: ConflictStrategy,
    pub backward_strategy: ConflictStrategy,
    pub percentage_tolerance: f64,
}

impl SyncSettings {
    #[must_use]
    pub fn uses_remote_progress(&self) -> bool {
        self.forward_strategy.uses_remote_progress()
            || self.backward_strategy.uses_remote_progress()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KoSyncStatus {
    pub is_logged_in: bool,
    pub server_address: Option<String>,
    pub username: Option<String>,
}

impl KoSyncStatus {
    #[must_use]
    pub fn logged_in(server_address: &str, username: &str) -> Self {
        Self {
            is_logged_in: true,
            server_address: Some(server_address.to_owned()),
            username: Some(username.to_owned()),
        }
    }

    #[must_use]
    pub fn logged_out() -> Self {
        Self {
            is_logged_in: false,
            server_address: None,
            username: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectResult {
    pub message: Option<String>,
    pub status: KoSyncStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncResult {
    pub page_read: i32,
    pub timestamp: i64,
    pub device: String,
    pub should_update: bool,
    pub is_conflict: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChapterProgress {
    pub page_count: i32,
    pub last_page_read: i32,
    pub last_read_at: i64,
    pub is_read: bool,
}

#[must_use]
pub fn resolve(
    settings: &SyncSettings,
    remote: &ProgressResponse,
    chapter: &ChapterProgress,
) -> Option<SyncResult> {
    let page_read = parse_java_int(remote.progress.as_deref()?)?.wrapping_sub(1);
    let timestamp = remote.timestamp?;
    if remote.device_id.as_deref() == Some(settings.device_id.as_str())
        || page_read == chapter.last_page_read
    {
        return None;
    }
    let local_percentage = if chapter.page_count > 0 {
        int_to_f32(chapter.last_page_read + 1) / int_to_f32(chapter.page_count)
    } else {
        0.0
    };
    let difference = (local_percentage - remote.percentage.unwrap_or(0.0)).abs();
    if f64::from(difference) < settings.percentage_tolerance {
        return None;
    }
    let strategy = if timestamp > chapter.last_read_at {
        settings.forward_strategy
    } else {
        settings.backward_strategy
    };
    if !strategy.uses_remote_progress() {
        return None;
    }
    Some(SyncResult {
        page_read,
        timestamp,
        device: remote.device.clone().unwrap_or_else(|| "KOReader".into()),
        should_update: strategy == ConflictStrategy::KeepRemote,
        is_conflict: strategy == ConflictStrategy::Prompt,
    })
}

#[expect(clippy::cast_precision_loss)]
#[must_use]
pub const fn int_to_f32(value: i32) -> f32 {
    value as f32
}

const DECIMAL_ZEROS: [u32; 76] = [
    0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
    0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
    0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10,
    0x104a0, 0x10d30, 0x10d40, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0,
    0x11650, 0x116c0, 0x116d0, 0x116da, 0x11730, 0x118e0, 0x11950, 0x11bf0, 0x11c50, 0x11d50,
    0x11da0, 0x11f50, 0x16130, 0x16a60, 0x16ac0, 0x16b50, 0x16d70, 0x1ccf0, 0x1d7ce, 0x1d7d8,
    0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e5f1, 0x1e950, 0x1fbf0,
];

fn decimal_digit(c: char) -> Option<u32> {
    let code = u32::from(c);
    if code > 0xffff {
        return None;
    }
    DECIMAL_ZEROS
        .iter()
        .find(|&&zero| code >= zero && code < zero + 10)
        .map(|&zero| code - zero)
}

#[must_use]
pub fn parse_java_int(text: &str) -> Option<i32> {
    let mut chars = text.chars();
    let mut first = chars.next()?;
    let mut negative = false;
    if first == '-' || first == '+' {
        negative = first == '-';
        first = chars.next()?;
    }
    let mut value = 0i64;
    loop {
        value = value
            .checked_mul(10)?
            .checked_add(i64::from(decimal_digit(first)?))?;
        match chars.next() {
            Some(next) => first = next,
            None => break,
        }
    }
    let signed = if negative {
        value.checked_neg()?
    } else {
        value
    };
    i32::try_from(signed).ok()
}
