use std::io::{Read, Write};

use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use flate2::read::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;

use crate::{Error, Result};

pub fn encode(xml: &str) -> Result<String> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
    enc.write_all(xml.as_bytes())?;
    let compressed = enc.finish()?;
    Ok(URL_SAFE.encode(compressed))
}

/// The form the trade site takes in the path of a search.
pub fn encode_gzip(text: &str) -> Result<String> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::best());
    enc.write_all(text.as_bytes())?;
    Ok(URL_SAFE.encode(enc.finish()?))
}

pub fn decode(code: &str) -> Result<String> {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err(Error::InvalidData("empty share code".into()));
    }
    let normalized = compact.replace('+', "-").replace('/', "_");
    let raw = URL_SAFE
        .decode(&normalized)
        .or_else(|_| URL_SAFE_NO_PAD.decode(normalized.trim_end_matches('=')))
        .or_else(|_| STANDARD.decode(&compact))?;

    let mut out = Vec::new();
    if raw.starts_with(&[0x1f, 0x8b]) {
        MultiGzDecoder::new(&raw[..]).read_to_end(&mut out)?;
        return Ok(String::from_utf8(out)?);
    }
    if ZlibDecoder::new(&raw[..]).read_to_end(&mut out).is_ok() {
        return Ok(String::from_utf8(out)?);
    }
    // Earlier app builds emitted raw deflate without a zlib header.
    out.clear();
    DeflateDecoder::new(&raw[..]).read_to_end(&mut out)?;
    Ok(String::from_utf8(out)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_poe2_and_poe1_xml() {
        let xml = "<?xml version=\"1.0\"?><PathOfBuilding2><Build level=\"98\"/></PathOfBuilding2>";
        let code = encode(xml).unwrap();
        assert_eq!(decode(&code).unwrap(), xml);
        let spaced = format!("  {}\n  ", code);
        assert_eq!(decode(&spaced).unwrap(), xml);
    }
}
