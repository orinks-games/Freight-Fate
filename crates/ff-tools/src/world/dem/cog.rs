//! Read one band of a cloud-optimised GeoTIFF over HTTPS, a tile at a time.
//!
//! The elevation models are tens of gigabytes; a leg touches a few hundred
//! of their 512-pixel tiles. This reads the full-resolution image's tag
//! directory with a range request, then fetches and decodes only the tiles
//! a sample falls in. What it supports is what the two models use: classic
//! or BigTIFF, little-endian, tiled, one 32-bit float band, LZW, with no
//! predictor or the floating-point predictor (3). Every fetched byte range
//! is kept under the cache folder, so a second run reads no network.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::util::Result;

/// Tiles held decoded in memory before the hold is emptied; a 512 by 512
/// tile of floats is one megabyte.
const TILES_HELD: usize = 1200;

/// One decoded tile: row-major heights, `NaN` where the model has none.
type Tile = Arc<Vec<f32>>;

pub struct Cog {
    url: String,
    cache: PathBuf,
    agent: ureq::Agent,
    pub width: u64,
    pub height: u64,
    tile_w: u64,
    tile_h: u64,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    predictor: u16,
    nodata: Option<f32>,
    /// Model coordinates of the top-left corner of pixel (0, 0).
    pub origin: (f64, f64),
    /// Pixel size in model units, x then y (y counts down).
    pub pixel: (f64, f64),
    tiles: Mutex<HashMap<u64, Tile>>,
}

#[derive(Debug, Clone)]
struct Entry {
    tag: u16,
    kind: u16,
    count: u64,
    /// The value bytes when they fit inline, else empty.
    inline: Vec<u8>,
    offset: u64,
}

fn type_size(kind: u16) -> u64 {
    match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 | 16 | 17 | 18 => 8,
        _ => 1,
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[i..i + 8]);
    u64::from_le_bytes(a)
}

/// Decode `count` values of `kind` from little-endian bytes as `f64`.
fn numbers(kind: u16, bytes: &[u8], count: u64) -> Vec<f64> {
    let n = count as usize;
    match kind {
        1 => bytes.iter().take(n).map(|b| f64::from(*b)).collect(),
        3 => (0..n).map(|i| f64::from(u16_at(bytes, i * 2))).collect(),
        4 => (0..n).map(|i| f64::from(u32_at(bytes, i * 4))).collect(),
        16 => (0..n).map(|i| u64_at(bytes, i * 8) as f64).collect(),
        12 => (0..n)
            .map(|i| f64::from_bits(u64_at(bytes, i * 8)))
            .collect(),
        _ => Vec::new(),
    }
}

fn integers(kind: u16, bytes: &[u8], count: u64) -> Vec<u64> {
    let n = count as usize;
    match kind {
        3 => (0..n).map(|i| u64::from(u16_at(bytes, i * 2))).collect(),
        4 => (0..n).map(|i| u64::from(u32_at(bytes, i * 4))).collect(),
        16 => (0..n).map(|i| u64_at(bytes, i * 8)).collect(),
        _ => Vec::new(),
    }
}

impl Cog {
    /// Open the image at `url`, keeping fetched ranges under `cache`.
    /// `Ok(None)` when the server says the file does not exist (a 3DEP
    /// tile over open water).
    pub fn open(url: &str, cache_root: &std::path::Path) -> Result<Option<Self>> {
        let key = hex::encode(&Sha256::digest(url.as_bytes())[..8]);
        let cache = cache_root.join(key);
        let agent = crate::http::agent(Some(Duration::from_secs(180)));
        let mut cog = Self {
            url: url.to_string(),
            cache,
            agent,
            width: 0,
            height: 0,
            tile_w: 0,
            tile_h: 0,
            offsets: Vec::new(),
            counts: Vec::new(),
            predictor: 1,
            nodata: None,
            origin: (0.0, 0.0),
            pixel: (0.0, 0.0),
            tiles: Mutex::new(HashMap::new()),
        };
        let Some(head) = cog.fetch(0, 65_536)? else {
            return Ok(None);
        };
        if head.len() < 16 || &head[0..2] != b"II" {
            return Err(format!("{url}: not a little-endian TIFF"));
        }
        let big = u16_at(&head, 2) == 43;
        let ifd = if big {
            u64_at(&head, 8)
        } else {
            u64::from(u32_at(&head, 4))
        };
        let entries = cog.entries(&head, ifd, big)?;
        let mut compression = 1;
        let mut bits = 0;
        let mut format = 1;
        let mut scale = Vec::new();
        let mut tie = Vec::new();
        for e in &entries {
            let bytes = cog.value_bytes(e)?;
            let ints = || integers(e.kind, &bytes, e.count);
            match e.tag {
                256 => cog.width = ints().first().copied().unwrap_or(0),
                257 => cog.height = ints().first().copied().unwrap_or(0),
                258 => bits = ints().first().copied().unwrap_or(0),
                259 => compression = ints().first().copied().unwrap_or(1),
                317 => cog.predictor = ints().first().copied().unwrap_or(1) as u16,
                322 => cog.tile_w = ints().first().copied().unwrap_or(0),
                323 => cog.tile_h = ints().first().copied().unwrap_or(0),
                324 => cog.offsets = ints(),
                325 => cog.counts = ints(),
                339 => format = ints().first().copied().unwrap_or(1),
                33550 => scale = numbers(e.kind, &bytes, e.count),
                33922 => tie = numbers(e.kind, &bytes, e.count),
                42113 => {
                    let text = String::from_utf8_lossy(&bytes);
                    cog.nodata = text.trim_matches(char::from(0)).trim().parse::<f32>().ok();
                }
                _ => {}
            }
        }
        if compression != 5 || bits != 32 || format != 3 {
            return Err(format!(
                "{url}: compression {compression}, {bits}-bit, sample format {format}; only \
                 LZW 32-bit float is read"
            ));
        }
        if cog.tile_w == 0 || cog.offsets.is_empty() || cog.offsets.len() != cog.counts.len() {
            return Err(format!("{url}: not a tiled image"));
        }
        if scale.len() < 2 || tie.len() < 6 {
            return Err(format!("{url}: no georeference"));
        }
        cog.pixel = (scale[0], scale[1]);
        cog.origin = (tie[3] - tie[0] * scale[0], tie[4] + tie[1] * scale[1]);
        Ok(Some(cog))
    }

    fn entries(&self, head: &[u8], ifd: u64, big: bool) -> Result<Vec<Entry>> {
        let (count_len, entry_len) = if big { (8u64, 20u64) } else { (2, 12) };
        let need = |len: u64| -> Result<Vec<u8>> {
            let end = ifd + len;
            if end as usize <= head.len() {
                Ok(head[ifd as usize..end as usize].to_vec())
            } else {
                self.fetch(ifd, len)?
                    .ok_or_else(|| format!("{}: tag directory is missing", self.url))
            }
        };
        let c = need(count_len)?;
        let n = if big {
            u64_at(&c, 0)
        } else {
            u64::from(u16_at(&c, 0))
        };
        let body = need(count_len + n * entry_len)?;
        let mut out = Vec::new();
        for i in 0..n {
            let at = (count_len + i * entry_len) as usize;
            let tag = u16_at(&body, at);
            let kind = u16_at(&body, at + 2);
            let (count, value_at, slot) = if big {
                (u64_at(&body, at + 4), at + 12, 8u64)
            } else {
                (u64::from(u32_at(&body, at + 4)), at + 8, 4u64)
            };
            let len = count * type_size(kind);
            let (inline, offset) = if len <= slot {
                (body[value_at..value_at + len as usize].to_vec(), 0)
            } else if big {
                (Vec::new(), u64_at(&body, value_at))
            } else {
                (Vec::new(), u64::from(u32_at(&body, value_at)))
            };
            out.push(Entry {
                tag,
                kind,
                count,
                inline,
                offset,
            });
        }
        Ok(out)
    }

    fn value_bytes(&self, e: &Entry) -> Result<Vec<u8>> {
        if !e.inline.is_empty() || e.count == 0 {
            return Ok(e.inline.clone());
        }
        self.fetch(e.offset, e.count * type_size(e.kind))?
            .ok_or_else(|| format!("{}: tag {} is missing", self.url, e.tag))
    }

    /// Bytes `[offset, offset + len)`, from the cache or the server. `None`
    /// when the server has no such file.
    fn fetch(&self, offset: u64, len: u64) -> Result<Option<Vec<u8>>> {
        let path = self.cache.join(format!("{offset}-{len}"));
        if let Ok(bytes) = std::fs::read(&path) {
            return Ok(Some(bytes));
        }
        let missing = self.cache.join("missing");
        if missing.exists() {
            return Ok(None);
        }
        let range = format!("bytes={}-{}", offset, offset + len - 1);
        let mut last = String::new();
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(2u64.pow(attempt)));
            }
            match crate::http::request(&self.agent, "GET", &self.url, &[("Range", &range)], None) {
                Ok(r) if r.status == 206 || r.status == 200 => {
                    let mut body = r.body;
                    if r.status == 200 {
                        // A server that ignores Range sends the whole file.
                        let end = (offset + len).min(body.len() as u64) as usize;
                        body = body[(offset as usize).min(end)..end].to_vec();
                    }
                    std::fs::create_dir_all(&self.cache).map_err(|e| e.to_string())?;
                    let tmp = path.with_extension(
                        format!("part{:?}", std::thread::current().id()).replace(['(', ')'], ""),
                    );
                    std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
                    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
                    return Ok(Some(body));
                }
                Ok(r) if r.status == 404 || r.status == 403 => {
                    std::fs::create_dir_all(&self.cache).map_err(|e| e.to_string())?;
                    std::fs::write(&missing, self.url.as_bytes()).map_err(|e| e.to_string())?;
                    return Ok(None);
                }
                Ok(r) if r.status == 416 => return Ok(Some(Vec::new())),
                Ok(r) => last = format!("HTTP {}", r.status),
                Err(e) => last = e,
            }
        }
        Err(format!("{} {range}: {last}", self.url))
    }

    fn tile(&self, index: u64) -> Result<Tile> {
        if let Some(t) = self.tiles.lock().map_err(|e| e.to_string())?.get(&index) {
            return Ok(t.clone());
        }
        let pixels = (self.tile_w * self.tile_h) as usize;
        let (offset, count) = (self.offsets[index as usize], self.counts[index as usize]);
        let values = if count == 0 {
            vec![f32::NAN; pixels]
        } else {
            let raw = self
                .fetch(offset, count)?
                .ok_or_else(|| format!("{}: tile {index} is missing", self.url))?;
            self.decode(&raw, pixels)
                .map_err(|e| format!("{}: tile {index}: {e}", self.url))?
        };
        let tile = Arc::new(values);
        let mut held = self.tiles.lock().map_err(|e| e.to_string())?;
        if held.len() >= TILES_HELD {
            held.clear();
        }
        held.insert(index, tile.clone());
        Ok(tile)
    }

    fn decode(&self, raw: &[u8], pixels: usize) -> std::result::Result<Vec<f32>, String> {
        let mut bytes = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .decode(raw)
            .map_err(|e| e.to_string())?;
        bytes.resize(pixels * 4, 0);
        let nodata = self.nodata;
        let clean = |v: f32| {
            if nodata.is_some_and(|n| v == n) || !v.is_finite() || v < -1000.0 {
                f32::NAN
            } else {
                v
            }
        };
        let w = self.tile_w as usize;
        let mut out = Vec::with_capacity(pixels);
        match self.predictor {
            1 => {
                for c in bytes.chunks_exact(4) {
                    out.push(clean(f32::from_le_bytes([c[0], c[1], c[2], c[3]])));
                }
            }
            3 => {
                // Floating-point predictor (Adobe TIFF Technical Note 3):
                // each row is byte-differenced, then its bytes are stored
                // most significant plane first.
                for row in bytes.chunks_exact_mut(w * 4) {
                    for i in 1..row.len() {
                        row[i] = row[i].wrapping_add(row[i - 1]);
                    }
                    for x in 0..w {
                        out.push(clean(f32::from_be_bytes([
                            row[x],
                            row[w + x],
                            row[2 * w + x],
                            row[3 * w + x],
                        ])));
                    }
                }
            }
            p => return Err(format!("predictor {p} is not read")),
        }
        Ok(out)
    }

    /// The height at pixel `(col, row)`, `None` off the image or in a hole.
    fn pixel_value(&self, col: i64, row: i64) -> Result<Option<f32>> {
        if col < 0 || row < 0 || col as u64 >= self.width || row as u64 >= self.height {
            return Ok(None);
        }
        let (col, row) = (col as u64, row as u64);
        let across = self.width.div_ceil(self.tile_w);
        let index = (row / self.tile_h) * across + col / self.tile_w;
        let tile = self.tile(index)?;
        let v = tile[((row % self.tile_h) * self.tile_w + col % self.tile_w) as usize];
        Ok((!v.is_nan()).then_some(v))
    }

    /// The height in metres at model coordinates `(x, y)`, bilinear over
    /// the four nearest pixel centres; where one of them is a hole, the
    /// nearest that is not.
    pub fn sample(&self, x: f64, y: f64) -> Result<Option<f64>> {
        let fx = (x - self.origin.0) / self.pixel.0 - 0.5;
        let fy = (self.origin.1 - y) / self.pixel.1 - 0.5;
        let (c0, r0) = (fx.floor() as i64, fy.floor() as i64);
        let (tx, ty) = (fx - c0 as f64, fy - r0 as f64);
        let mut corners = [(0.0f64, None); 4];
        for (k, (dc, dr)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
            let w = (if dc == 0 { 1.0 - tx } else { tx }) * (if dr == 0 { 1.0 - ty } else { ty });
            corners[k] = (w, self.pixel_value(c0 + dc, r0 + dr)?);
        }
        if corners.iter().all(|c| c.1.is_some()) {
            return Ok(Some(
                corners
                    .iter()
                    .map(|(w, v)| w * f64::from(v.unwrap_or(0.0)))
                    .sum(),
            ));
        }
        Ok(corners
            .iter()
            .filter_map(|(w, v)| v.map(|v| (*w, f64::from(v))))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, v)| v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_little_endian_doubles_and_shorts() {
        let mut b = Vec::new();
        b.extend_from_slice(&30.0f64.to_le_bytes());
        b.extend_from_slice(&(-2.5f64).to_le_bytes());
        assert_eq!(numbers(12, &b, 2), vec![30.0, -2.5]);
        assert_eq!(integers(3, &[0x00, 0x02, 0x05, 0x00], 2), vec![512, 5]);
    }
}
