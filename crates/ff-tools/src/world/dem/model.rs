//! The elevation models, and which one answers for a point.
//!
//! - Canada: Natural Resources Canada's Medium Resolution Digital Elevation
//!   Model, 30 m terrain layer (MRDEM-30 DTM), one cloud-optimised GeoTIFF
//!   in EPSG:3979, heights in metres above CGVD2013. Open Government
//!   Licence - Canada.
//! - United States: USGS 3D Elevation Program seamless 1/3 arc-second
//!   (about 10 m) or 1 arc-second (about 30 m) tiles, one degree square,
//!   heights in metres above NAVD 88. Public domain.
//!
//! A point inside MRDEM's coverage reads MRDEM; one it leaves empty (south
//! of the border, Alaska) reads 3DEP. The two vertical datums differ by
//! well under a metre along the border, which no grade bin can see.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::cog::Cog;
use super::lcc;
use crate::util::Result;

pub const FT_PER_M: f64 = 3.280_839_895;

pub const MRDEM_URL: &str =
    "https://canelevation-dem.s3.ca-central-1.amazonaws.com/mrdem-30/mrdem-30-dtm.tif";
const TNM_ROOT: &str = "https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation";

/// The 3DEP layer to read south of the border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Usgs {
    /// 1/3 arc-second, about 10 m.
    Third,
    /// 1 arc-second, about 30 m: the same cell as MRDEM, for calibrating
    /// a rule that will be applied in Canada.
    One,
}

impl Usgs {
    fn folder(self) -> &'static str {
        match self {
            Usgs::Third => "13",
            Usgs::One => "1",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Usgs::Third => "USGS 3DEP 1/3 arc-second",
            Usgs::One => "USGS 3DEP 1 arc-second",
        }
    }
}

/// Which model a reading came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Mrdem,
    Usgs,
}

/// Each 3DEP tile once opened, or None where the tile does not exist.
type TileCache = Mutex<HashMap<(i32, i32), Option<Arc<Cog>>>>;

pub struct Models {
    cache: PathBuf,
    mrdem: Option<Cog>,
    usgs: Usgs,
    tiles: TileCache,
}

impl Models {
    /// `canada` false skips MRDEM (a US-only calibration run).
    pub fn open(cache: &Path, canada: bool, usgs: Usgs) -> Result<Self> {
        let mrdem = if canada {
            Some(
                Cog::open(MRDEM_URL, &cache.join("mrdem-30"))?
                    .ok_or("MRDEM-30 is not at its published address")?,
            )
        } else {
            None
        };
        Ok(Self {
            cache: cache.to_path_buf(),
            mrdem,
            usgs,
            tiles: Mutex::new(HashMap::new()),
        })
    }

    fn usgs_tile(&self, lat: f64, lon: f64) -> Result<Option<Arc<Cog>>> {
        // Tiles are named for their north-west corner.
        let key = (lat.floor() as i32 + 1, (-lon).ceil() as i32);
        if let Some(t) = self.tiles.lock().map_err(|e| e.to_string())?.get(&key) {
            return Ok(t.clone());
        }
        let name = format!(
            "USGS_{f}_n{:02}w{:03}",
            key.0,
            key.1,
            f = self.usgs.folder()
        );
        let url = format!(
            "{TNM_ROOT}/{f}/TIFF/current/n{:02}w{:03}/{name}.tif",
            key.0,
            key.1,
            f = self.usgs.folder()
        );
        let cog = Cog::open(
            &url,
            &self.cache.join(format!("3dep-{}", self.usgs.folder())),
        )?
        .map(Arc::new);
        self.tiles
            .lock()
            .map_err(|e| e.to_string())?
            .insert(key, cog.clone());
        Ok(cog)
    }

    /// Ground height in feet at a WGS 84 point, and the model that gave it.
    pub fn height_ft(&self, lat: f64, lon: f64) -> Result<Option<(f64, Source)>> {
        if let Some(m) = &self.mrdem {
            let (x, y) = lcc::forward(lat, lon);
            if let Some(h) = m.sample(x, y)? {
                return Ok(Some((h * FT_PER_M, Source::Mrdem)));
            }
        }
        let Some(tile) = self.usgs_tile(lat, lon)? else {
            return Ok(None);
        };
        Ok(tile.sample(lon, lat)?.map(|h| (h * FT_PER_M, Source::Usgs)))
    }
}
