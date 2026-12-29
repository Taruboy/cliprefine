//! Clipboard images as encrypted files, named by the hash of their pixels.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Cursor, ErrorKind, Write};
use std::path::{Path, PathBuf};

use image::codecs::bmp::{BmpDecoder, BmpEncoder};
use image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use image::imageops::thumbnail;
use image::{DynamicImage, ImageDecoder, Rgb, RgbImage, RgbaImage};
use sha2::{Digest, Sha256};

use crate::core::crypto;
use crate::core::storage::StorageError;

/// Decoding takes four bytes per pixel, so a tiny file could otherwise claim all memory.
const MAX_PIXELS: u64 = 64_000_000;
const THUMB_WIDTH: u32 = 240;

type Result<T> = std::result::Result<T, StorageError>;

/// Decodes `CF_DIB` data, which is a BMP file without its file header.
pub fn decode_dib(data: &[u8]) -> Option<RgbaImage> {
    decode(BmpDecoder::new_without_file_header(Cursor::new(data)).ok()?)
}

/// Encodes `CF_DIB` data. It has no transparency, so transparent parts become white.
pub fn to_dib(image: &RgbaImage) -> Result<Vec<u8>> {
    const FILE_HEADER: usize = 14;
    let (width, height) = image.dimensions();
    let opaque = RgbImage::from_fn(width, height, |x, y| {
        let [r, g, b, alpha] = image.get_pixel(x, y).0.map(u32::from);
        Rgb([r, g, b].map(|c| ((c * alpha + 255 * (255 - alpha)) / 255) as u8))
    });
    let mut bmp = Vec::new();
    opaque.write_with_encoder(BmpEncoder::new(&mut bmp))?;
    Ok(bmp.split_off(FILE_HEADER))
}

pub fn decode_png(data: &[u8]) -> Option<RgbaImage> {
    decode(PngDecoder::new(Cursor::new(data)).ok()?)
}

fn decode(decoder: impl ImageDecoder) -> Option<RgbaImage> {
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS {
        return None;
    }
    Some(DynamicImage::from_decoder(decoder).ok()?.into_rgba8())
}

/// The scheme under which the popup reads images. Windows turns it into an address like the one
/// in `address`.
pub const SCHEME: &str = "clip-image";

/// Where the popup finds an item's image. `size` is `thumb` or `full`.
pub fn address(size: &str, id: i64) -> String {
    format!("http://{SCHEME}.localhost/{size}/{id}")
}

pub struct EncodedImage {
    pub hash: String,
    pub width: u32,
    pub height: u32,
    pub byte_size: i64,
    png: Vec<u8>,
    thumb: Vec<u8>,
}

impl EncodedImage {
    pub fn image_file(&self) -> String {
        format!("{}.bin", self.hash)
    }

    pub fn thumb_file(&self) -> String {
        format!("thumb_{}.bin", self.hash)
    }
}

/// Returns `None` when the PNG would be larger than `max_bytes`.
pub fn encode(image: &RgbaImage, max_bytes: usize) -> Result<Option<EncodedImage>> {
    let (width, height) = image.dimensions();
    let mut png = to_png(image, CompressionType::Fast)?;
    // Slower, so only when it can make the difference between keeping and losing the image.
    if png.len() > max_bytes && png.len() / 2 <= max_bytes {
        png = to_png(image, CompressionType::Default)?;
    }
    if png.len() > max_bytes {
        return Ok(None);
    }
    let thumb = if width > THUMB_WIDTH {
        let thumb_height = u64::from(height) * u64::from(THUMB_WIDTH) / u64::from(width);
        to_png(
            &thumbnail(image, THUMB_WIDTH, (thumb_height as u32).max(1)),
            CompressionType::Fast,
        )?
    } else {
        png.clone()
    };
    let mut hasher = Sha256::new();
    hasher.update(width.to_le_bytes());
    hasher.update(height.to_le_bytes());
    hasher.update(image.as_raw());
    Ok(Some(EncodedImage {
        hash: hex(&hasher.finalize()),
        width,
        height,
        byte_size: png.len() as i64,
        png,
        thumb,
    }))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn to_png(image: &RgbaImage, compression: CompressionType) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut png, compression, FilterType::Adaptive);
    image.write_with_encoder(encoder)?;
    Ok(png)
}

pub struct ImageStore {
    dir: PathBuf,
}

impl ImageStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("images"),
        }
    }

    pub fn write(&self, image: &EncodedImage) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        self.write_file(&image.image_file(), &image.png)?;
        self.write_file(&image.thumb_file(), &image.thumb)
    }

    fn write_file(&self, name: &str, png: &[u8]) -> Result<()> {
        let temp = self.dir.join(format!("{name}.tmp"));
        let mut file = File::create(&temp)?;
        file.write_all(&crypto::protect(png)?)?;
        file.sync_all()?;
        drop(file);
        Ok(fs::rename(temp, self.dir.join(name))?)
    }

    /// Returns the decrypted PNG.
    pub fn load(&self, file: &str) -> Result<Vec<u8>> {
        Ok(crypto::unprotect(&fs::read(self.dir.join(file))?)?)
    }

    /// Tries every file, even after one fails. Files that are already gone are fine.
    pub fn remove(&self, files: &[String]) -> Result<()> {
        let mut result = Ok(());
        for file in files {
            match fs::remove_file(self.dir.join(file)) {
                Err(e) if e.kind() != ErrorKind::NotFound => result = Err(e.into()),
                _ => {}
            }
        }
        result
    }

    /// Removes images that no item refers to, such as those left by a crash.
    pub fn sweep(&self, keep: &HashSet<String>) -> Result<()> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        let mut unused = Vec::new();
        for entry in entries {
            if let Ok(name) = entry?.file_name().into_string()
                && (name.ends_with(".bin") || name.ends_with(".bin.tmp"))
                && !keep.contains(&name)
            {
                unused.push(name);
            }
        }
        self.remove(&unused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, image::Rgba([255, 0, 0, 255]))
    }

    /// A red bitmap as programs put it on the clipboard. Screenshots leave the fourth byte at zero.
    fn dib(width: i32, height: i32, bits: u16) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend(40_u32.to_le_bytes());
        data.extend(width.to_le_bytes());
        data.extend(height.to_le_bytes());
        data.extend(1_u16.to_le_bytes());
        data.extend(bits.to_le_bytes());
        data.extend([0; 24]);
        for _ in 0..height {
            let start = data.len();
            for _ in 0..width {
                data.extend(&[0, 0, 255, 0][..usize::from(bits / 8)]);
            }
            while (data.len() - start) % 4 != 0 {
                data.push(0);
            }
        }
        data
    }

    #[test]
    fn reads_screenshot_bitmaps_as_opaque() {
        for bits in [24, 32] {
            let image = decode_dib(&dib(4, 3, bits)).unwrap();
            assert_eq!((image.width(), image.height()), (4, 3));
            assert!(image.pixels().all(|p| p.0 == [255, 0, 0, 255]), "{bits}");
        }
    }

    #[test]
    fn rejects_broken_or_enormous_images() {
        assert!(decode_dib(&[]).is_none());
        assert!(decode_dib(&dib(4, 3, 32)[..45]).is_none());
        let mut enormous = dib(1, 1, 32);
        enormous[4..8].copy_from_slice(&40_000_i32.to_le_bytes());
        enormous[8..12].copy_from_slice(&40_000_i32.to_le_bytes());
        assert!(decode_dib(&enormous).is_none());
        assert!(decode_png(b"not a png").is_none());
    }

    #[test]
    fn same_pixels_share_a_hash_and_large_files_are_refused() {
        let a = encode(&red(300, 100), usize::MAX).unwrap().unwrap();
        assert_eq!(
            a.hash,
            encode(&red(300, 100), usize::MAX).unwrap().unwrap().hash
        );
        assert_ne!(
            a.hash,
            encode(&red(100, 300), usize::MAX).unwrap().unwrap().hash
        );
        assert!(encode(&red(300, 100), 10).unwrap().is_none());
    }

    #[test]
    fn files_are_encrypted_and_thumbnails_are_small() {
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore::new(dir.path());
        for (width, thumb_width) in [(480, 240), (100, 100)] {
            let e = encode(&red(width, 50), usize::MAX).unwrap().unwrap();
            store.write(&e).unwrap();
            let raw = std::fs::read(dir.path().join("images").join(e.image_file())).unwrap();
            assert!(!raw.windows(4).any(|w| w == b"\x89PNG"));
            assert_eq!(
                decode_png(&store.load(&e.image_file()).unwrap()).unwrap(),
                red(width, 50)
            );
            assert_eq!(
                decode_png(&store.load(&e.thumb_file()).unwrap())
                    .unwrap()
                    .width(),
                thumb_width
            );
        }
    }

    #[test]
    fn removes_listed_files_and_sweeps_unknown_ones() {
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore::new(dir.path());
        let (a, b) = (
            encode(&red(1, 1), 999).unwrap().unwrap(),
            encode(&red(2, 1), 999).unwrap().unwrap(),
        );
        store.write(&a).unwrap();
        store.write(&b).unwrap();
        store
            .remove(&[a.image_file(), a.thumb_file(), "missing.bin".into()])
            .unwrap();
        assert!(store.load(&a.image_file()).is_err());
        store.sweep(&[b.image_file()].into()).unwrap();
        assert!(store.load(&b.image_file()).is_ok());
        assert!(store.load(&b.thumb_file()).is_err());
    }

    #[test]
    fn compresses_harder_before_refusing_an_image() {
        let mut seed = 1_u32;
        let image = RgbaImage::from_fn(300, 300, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba([(seed >> 28) as u8, (seed >> 24) as u8 & 15, 0, 255])
        });
        let quick = encode(&image, usize::MAX).unwrap().unwrap();
        let limit = quick.byte_size as usize - 1;
        let kept = encode(&image, limit).unwrap().expect("refused");
        assert!(kept.byte_size as usize <= limit);
        assert_eq!(decode_png(&kept.png).unwrap(), image);
        assert_eq!(kept.hash, quick.hash);
    }
}
