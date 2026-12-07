//! Lossless codecs for packed originals, all pure Rust.

use std::io::{Read, Write};

use crate::{Error, Result};

/// Tag of an original kept as-is because the codec did not make it smaller.
pub(crate) const STORED: u8 = 0;
const XZ: u8 = 1;
const BROTLI: u8 = 2;

/// Codec and level used to pack originals after ingestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// xz (LZMA2) preset 0–9.
    Xz { preset: u8 },
    /// Brotli quality 0–11 with a 16 MiB window.
    Brotli { quality: u8 },
}

impl Codec {
    pub fn parse(name: &str, level: Option<u8>) -> Result<Self> {
        match name {
            "xz" => {
                let preset = level.unwrap_or(9);
                if preset > 9 {
                    return Err(Error::Invalid("xz level must be 0-9"));
                }
                Ok(Self::Xz { preset })
            }
            "brotli" => {
                let quality = level.unwrap_or(11);
                if quality > 11 {
                    return Err(Error::Invalid("brotli level must be 0-11"));
                }
                Ok(Self::Brotli { quality })
            }
            _ => Err(Error::Invalid("unknown originals codec")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Xz { .. } => "xz",
            Self::Brotli { .. } => "brotli",
        }
    }

    pub fn level(self) -> u8 {
        match self {
            Self::Xz { preset } => preset,
            Self::Brotli { quality } => quality,
        }
    }

    pub(crate) fn tag(self) -> u8 {
        match self {
            Self::Xz { .. } => XZ,
            Self::Brotli { .. } => BROTLI,
        }
    }

    pub(crate) fn param(self) -> u8 {
        self.level()
    }
}

pub(crate) fn compress(codec: Codec, raw: &[u8]) -> Result<Vec<u8>> {
    match codec {
        Codec::Xz { preset } => {
            let mut writer = lzma_rust2::XzWriter::new(
                Vec::new(),
                lzma_rust2::XzOptions::with_preset(u32::from(preset)),
            )?;
            writer.write_all(raw)?;
            Ok(writer.finish()?)
        }
        Codec::Brotli { quality } => {
            let mut out = Vec::new();
            {
                let mut writer =
                    brotli::CompressorWriter::new(&mut out, 1 << 16, u32::from(quality), 24);
                writer.write_all(raw)?;
                writer.flush()?;
            }
            Ok(out)
        }
    }
}

/// Decode `payload` written with `tag`; `len` bounds the output so a damaged value cannot
/// allocate without limit.
pub(crate) fn decompress(tag: u8, payload: &[u8], len: u64) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0).min(1 << 30));
    match tag {
        STORED => out.extend_from_slice(payload),
        XZ => {
            lzma_rust2::XzReader::new(payload, false)
                .take(len + 1)
                .read_to_end(&mut out)?;
        }
        BROTLI => {
            brotli::Decompressor::new(payload, 1 << 16)
                .take(len + 1)
                .read_to_end(&mut out)?;
        }
        _ => return Err(Error::Corrupt("packed original has an unknown codec")),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_codec_round_trips_text_and_noise() -> Result<()> {
        let text = "Oggetto: preventivo\r\n\r\nGentile cliente, in allegato il preventivo.\r\n"
            .repeat(200)
            .into_bytes();
        let mut seed = 0x1234_5678u32;
        let noise: Vec<u8> = (0..20_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        for codec in [Codec::Xz { preset: 9 }, Codec::Brotli { quality: 11 }] {
            for raw in [&text[..], &noise[..], &[][..]] {
                let packed = compress(codec, raw)?;
                assert_eq!(decompress(codec.tag(), &packed, raw.len() as u64)?, raw);
            }
            assert!(compress(codec, &text)?.len() < text.len() / 10);
        }
        Ok(())
    }

    #[test]
    fn levels_are_checked() {
        assert!(Codec::parse("xz", Some(10)).is_err());
        assert!(Codec::parse("brotli", Some(12)).is_err());
        assert!(Codec::parse("zstd", None).is_err());
        assert_eq!(Codec::parse("xz", None).unwrap(), Codec::Xz { preset: 9 });
    }
}
