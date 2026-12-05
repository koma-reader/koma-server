use super::Error;
use super::numeric;

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            output.push(high * 16 + low);
            index += 3;
            continue;
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn canonical_ipv6(host: &str) -> Option<String> {
    let inner = if host.starts_with('[') && host.ends_with(']') && host.len() >= 2 {
        &host[1..host.len() - 1]
    } else {
        host
    };
    inner
        .parse::<std::net::Ipv6Addr>()
        .ok()
        .map(|address| address.to_string())
}

fn has_invalid_ascii_codes(host: &str) -> bool {
    host.chars().any(|character| {
        u32::from(character) <= 31
            || u32::from(character) >= 127
            || matches!(
                character,
                ' ' | '#' | '%' | '/' | ':' | '?' | '@' | '[' | '\\' | ']'
            )
    })
}

fn has_invalid_label_lengths(host: &str) -> bool {
    let length = host.len();
    if length == 0 || length >= 254 {
        return true;
    }
    let mut position = 0;
    loop {
        let dot = host[position..].find('.').map(|offset| position + offset);
        let end = dot.unwrap_or(length);
        let label_length = end - position;
        if label_length == 0 || label_length >= 64 {
            return true;
        }
        match dot {
            Some(index) if index != length - 1 => position = index + 1,
            _ => return false,
        }
    }
}

fn canonical_host(host: &str) -> Result<String, Error> {
    let host = percent_decode(host);
    if host.contains(':') {
        return canonical_ipv6(&host).ok_or(Error::InvalidSocksHost);
    }
    let ascii = if host.is_ascii() {
        host.to_ascii_lowercase()
    } else {
        idna::domain_to_ascii(&host).map_err(|_| Error::InvalidSocksHost)?
    };
    if ascii.is_empty() || has_invalid_ascii_codes(&ascii) || has_invalid_label_lengths(&ascii) {
        return Err(Error::InvalidSocksHost);
    }
    Ok(ascii)
}

pub fn build_socks_proxy_url(
    enabled: bool,
    version: i32,
    host: &str,
    port: &str,
) -> Result<Option<String>, Error> {
    if !enabled {
        return Ok(None);
    }
    let scheme = match version {
        4 => "socks4",
        5 => "socks5",
        other => return Err(Error::UnsupportedSocksVersion(other)),
    };
    let port_number = numeric::parse_int(port.trim()).map_err(|_| Error::InvalidSocksPort)?;
    if !(1..=65535).contains(&port_number) {
        return Err(Error::InvalidSocksPort);
    }
    let canonical = canonical_host(host.trim())?;
    let formatted = if canonical.contains(':') {
        format!("[{canonical}]")
    } else {
        canonical
    };
    Ok(Some(format!("{scheme}://{formatted}:{port_number}")))
}
