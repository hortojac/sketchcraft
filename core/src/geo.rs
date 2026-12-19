//! Add Location: real ground under the model. For a latitude / longitude it
//! fetches open elevation tiles (AWS Terrain Tiles, "terrarium" PNGs) and,
//! optionally, OpenStreetMap map tiles; builds a terrain of the area (the
//! origin at ground level, +Y north) and lays the map on it from above.
//! Tiles are cached; downloads use the system's curl (an in-process client on Android, which has none).

use crate::model::{Id, Location, Material, Model, Texture};
use anyhow::{bail, Context, Result};
use glam::DVec3;
use image::{GenericImageView, RgbImage};

const EARTH: f64 = 40_075_016.686; // meters around the equator
const TERRAIN: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium";
const MAP: &str = "https://tile.openstreetmap.org";

/// Fetch a URL (cached on disk).
pub fn fetch(url: &str) -> Result<Vec<u8>> {
    let key: String = url.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let dir = crate::safety::cache_dir("tiles");
    std::fs::create_dir_all(&dir).ok();
    crate::plugnet::prune_once(&dir);
    let file = dir.join(key);
    if let Ok(b) = std::fs::read(&file) {
        return Ok(b);
    }
    // the whole body or an error, never a cut copy; a failed status or an empty answer is not cached
    let body = download_tile(url)?;
    std::fs::write(&file, &body).ok();
    crate::plugnet::note_written(&dir, body.len() as u64);
    Ok(body)
}

const TILE_AGENT: &str = "SketchCraft/0.2 (3D modeling app)";

/// Android: the shared in-process download. A tile server that redirects is an error there (tiles come straight from
/// the two hosts above), and the time allowed is the same 20 seconds.
#[cfg(target_os = "android")]
fn download_tile(url: &str) -> Result<Vec<u8>> {
    crate::plugnet::download_in_process(TILE_AGENT, url, TILE_SECS)
}

#[cfg(not(target_os = "android"))]
fn download_tile(url: &str) -> Result<Vec<u8>> {
    let mut c = std::process::Command::new("curl");
    c.args(tile_curl_args(url));
    crate::plugnet::run_capped(c)
}

const TILE_SECS: u64 = 20;

/// What curl is run with for a tile: no ~/.curlrc, https only (also across redirects), addresses never expanded, a
/// time and size cap, and the status code written after the body.
#[cfg(not(target_os = "android"))]
fn tile_curl_args(url: &str) -> Vec<String> {
    let mut a: Vec<String> = ["-q", "-sSfL", "-g", "--proto", "=https", "--proto-redir", "=https", "--max-time"].map(String::from).into();
    a.push(TILE_SECS.to_string());
    a.push("--max-filesize".into());
    a.push(crate::plugnet::MAX_BYTES.to_string());
    a.extend(["-w", "%{http_code}", "-A", TILE_AGENT, "--", url].map(String::from));
    a
}

/// One OpenStreetMap map tile (PNG bytes), for the app's own map pickers (cached like every tile here). The person's
/// command only (`map_tile`): plugins and agents can't reach the web through it.
pub fn map_tile(z: u32, x: u32, y: u32) -> Result<Vec<u8>> {
    if z > 19 || x >= (1 << z) || y >= (1 << z) {
        bail!("no tile {z}/{x}/{y}");
    }
    fetch(&format!("{MAP}/{z}/{x}/{y}.png"))
}

/// Fractional tile coordinates of a point at a zoom.
fn tile_xy(lat: f64, lon: f64, z: u32) -> (f64, f64) {
    let n = 2f64.powi(z as i32);
    let r = lat.to_radians();
    ((lon + 180.0) / 360.0 * n, (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
}

/// The area as one image: tiles stitched, then cut to the box between the
/// tile coordinates (x0, y0)-(x1, y1).
fn stitched(base: &str, z: u32, x0: f64, y0: f64, x1: f64, y1: f64, out: u32, get: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<RgbImage> {
    let (tx0, ty0, tx1, ty1) = (x0.floor() as i64, y0.floor() as i64, x1.floor() as i64, y1.floor() as i64);
    if (tx1 - tx0 + 1) * (ty1 - ty0 + 1) > 36 {
        bail!("that area needs too many tiles");
    }
    let (w, h) = (((tx1 - tx0 + 1) * 256) as u32, ((ty1 - ty0 + 1) * 256) as u32);
    let mut all = RgbImage::new(w, h);
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let bytes = get(&format!("{base}/{z}/{tx}/{ty}.png"))?;
            let img = crate::safety::decode_image(&bytes, None).context("a map tile isn't an image")?.to_rgb8();
            image::imageops::overlay(&mut all, &img, (tx - tx0) * 256, (ty - ty0) * 256);
        }
    }
    // resample the box to out x out
    let mut res = RgbImage::new(out, out);
    let (ox, oy) = ((x0 - tx0 as f64) * 256.0, (y0 - ty0 as f64) * 256.0);
    let (sx, sy) = ((x1 - x0) * 256.0 / out as f64, (y1 - y0) * 256.0 / out as f64);
    for (px, py, p) in res.enumerate_pixels_mut() {
        let (fx, fy) = (ox + (px as f64 + 0.5) * sx, oy + (py as f64 + 0.5) * sy);
        *p = *all.get_pixel((fx as u32).min(w - 1), (fy as u32).min(h - 1));
    }
    Ok(res)
}

fn height(img: &RgbImage, fx: f64, fy: f64) -> f64 {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let at = |x: f64, y: f64| {
        let p = img.get_pixel(x.clamp(0.0, w - 1.0) as u32, y.clamp(0.0, h - 1.0) as u32);
        // below sea level is the sea floor: show the water's surface instead
        (p[0] as f64 * 256.0 + p[1] as f64 + p[2] as f64 / 256.0 - 32768.0).max(0.0)
    };
    // bilinear
    let (x, y) = (fx * (w - 1.0), fy * (h - 1.0));
    let (x0, y0) = (x.floor(), y.floor());
    let (dx, dy) = (x - x0, y - y0);
    at(x0, y0) * (1.0 - dx) * (1.0 - dy) + at(x0 + 1.0, y0) * dx * (1.0 - dy) + at(x0, y0 + 1.0) * (1.0 - dx) * dy + at(x0 + 1.0, y0 + 1.0) * dx * dy
}

pub struct Placed {
    pub group: Id,
    pub elevation: f64,
    pub zoom: u32,
}

/// Build the location: a `size` x `size` meter terrain centered on the
/// origin, `cells` squares a side, with the map on it if `imagery`.
/// Georeference the model without importing terrain: set its latitude and longitude so the sun is real
/// for that place. The sun only needs lat / lon (not elevation or ground), so nothing is fetched and this
/// works offline. The model is not moved; elevation is left at sea level (there is no imported ground to
/// measure it against). `add_location` is the one that builds terrain and sets a real elevation.
pub fn set_location(m: &mut Model, lat: f64, lon: f64, north: f64) -> Result<()> {
    if !(-85.0..=85.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        bail!("latitude is -85..85, longitude -180..180");
    }
    // keep a real elevation if the place is unchanged (terrain was imported here before); otherwise start at sea level
    let elevation = m.location.as_ref().filter(|l| l.lat == lat && l.lon == lon).map_or(0.0, |l| l.elevation);
    m.location = Some(Location { lat, lon, elevation, north: norm_north(north) });
    Ok(())
}

/// True north as a bearing in 0..360 degrees clockwise from +Y.
pub fn norm_north(deg: f64) -> f64 {
    if deg.is_finite() {
        deg.rem_euclid(360.0)
    } else {
        0.0
    }
}

pub fn add_location(m: &mut Model, lat: f64, lon: f64, north: f64, size: f64, cells: usize, imagery: bool, get: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<Placed> {
    if !(-85.0..=85.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        bail!("latitude is -85..85, longitude -180..180");
    }
    if !(20.0..=5000.0).contains(&size) {
        bail!("the area is 20 m to 5 km across");
    }
    let cells = cells.clamp(4, 200);
    let cos = lat.to_radians().cos();
    // a zoom where ~3 tiles span the area
    let z = ((EARTH * cos / (size / 3.0)).log2().round() as u32).clamp(10, 18);
    let half_lat = size / 2.0 / 111_320.0;
    let half_lon = size / 2.0 / (111_320.0 * cos);
    let tz = z.min(15);
    let (tx0, ty0) = tile_xy(lat + half_lat, lon - half_lon, tz);
    let (tx1, ty1) = tile_xy(lat - half_lat, lon + half_lon, tz);
    let dem = stitched(TERRAIN, tz, tx0, ty0, tx1, ty1, 256, get)?;
    let h0 = height(&dem, 0.5, 0.5);
    // the grid: x east, y north, z above the origin's ground
    let n = cells;
    let mut pts = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let (fx, fy) = (i as f64 / n as f64, j as f64 / n as f64);
            let z = height(&dem, fx, 1.0 - fy) - h0;
            pts.push(DVec3::new(-size / 2.0 + fx * size, -size / 2.0 + fy * size, z));
        }
    }
    let idx = |i: usize, j: usize| j * (n + 1) + i;
    let mut tris = Vec::new();
    for j in 0..n {
        for i in 0..n {
            tris.push([idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)]);
            tris.push([idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    let gid = m.terrain_group("Location terrain", &pts, &tris)?;
    if imagery {
        let (mx0, my0) = tile_xy(lat + half_lat, lon - half_lon, z);
        let (mx1, my1) = tile_xy(lat - half_lat, lon + half_lon, z);
        let map = stitched(MAP, z, mx0, my0, mx1, my1, 1024, get)?;
        // projected from above: the image's x runs south->north, y west->east
        // (how a top-down projection lays a texture); turn the map to match
        let w = map.width();
        let turned = RgbImage::from_fn(w, w, |c, r| *map.get_pixel(w - 1 - r, c));
        let mut jpg = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(turned.clone()).write_to(&mut jpg, image::ImageFormat::Jpeg)?;
        use base64::Engine as _;
        let data = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpg.into_inner()));
        let avg = {
            let small = image::DynamicImage::ImageRgb8(turned).thumbnail(1, 1);
            let p = small.get_pixel(0, 0);
            [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
        };
        let name = "Location imagery".to_string();
        m.materials.insert(name.clone(), Material { color: avg, texture: Some(Texture { data, width: size, height: size, project: Some([0.0, 0.0, -1.0]), origin: Some([-size / 2.0, -size / 2.0, 0.0]) }), opacity: 1.0, ..Default::default() });
        let faces: Vec<Id> = m.faces.iter().filter(|(_, f)| f.group == Some(gid)).map(|(k, _)| *k).collect();
        for f in faces {
            m.faces.get_mut(&f).unwrap().material = Some(name.clone());
        }
    }
    m.location = Some(Location { lat, lon, elevation: h0, north: norm_north(north) });
    Ok(Placed { group: gid, elevation: h0, zoom: z })
}

#[cfg(all(test, not(target_family = "wasm"), not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn set_location_georeferences_without_terrain() {
        let mut m = Model::default();
        set_location(&mut m, -23.5614, -46.6559, 15.0).unwrap(); // MASP, São Paulo, north 15° CW of +Y
        let loc = m.location.as_ref().expect("located");
        assert!((loc.lat - -23.5614).abs() < 1e-9 && (loc.lon - -46.6559).abs() < 1e-9);
        assert_eq!(loc.elevation, 0.0, "no terrain imported, so sea level");
        assert_eq!(loc.north, 15.0);
        // no terrain was built
        assert!(m.faces.is_empty() && m.groups.is_empty());
        // out-of-range coordinates are refused
        assert!(set_location(&mut m, 95.0, 0.0, 0.0).is_err());
        assert!(set_location(&mut m, 0.0, 200.0, 0.0).is_err());
        // re-setting to a different place resets elevation; the old location is replaced
        set_location(&mut m, 0.0, 0.0, 0.0).unwrap();
        assert_eq!(m.location.as_ref().unwrap().lat, 0.0);
        // north is normalized into 0..360 and ignores non-finite input
        assert_eq!(norm_north(-90.0), 270.0);
        assert_eq!(norm_north(360.0), 0.0);
        assert_eq!(norm_north(f64::NAN), 0.0);
        set_location(&mut m, 0.0, 0.0, 400.0).unwrap();
        assert_eq!(m.location.as_ref().unwrap().north, 40.0);
    }

    #[test]
    fn tiles_are_downloaded_whole_and_checked_like_plugin_downloads() {
        let a = tile_curl_args("https://tile.example.org/1/2/3.png");
        let after = |flag: &str| a.iter().position(|x| x == flag).and_then(|i| a.get(i + 1)).cloned();
        // a size cap, the status written after the body (read by the same checker as a plugin's download), no config file
        assert_eq!(after("--max-filesize"), Some(crate::plugnet::MAX_BYTES.to_string()));
        assert_eq!(after("-w").as_deref(), Some("%{http_code}"));
        assert_eq!(a[0], "-q");
        assert_eq!(&a[a.len() - 2..], ["--", "https://tile.example.org/1/2/3.png"]);
    }

    #[test]
    fn a_tile_that_failed_or_came_back_empty_is_an_error_not_a_cached_copy() {
        // `fetch` reads curl's output with the plugin downloads' checker and only caches what it returns
        for bad in [&b"not found404"[..], b"500", b"<html>moved</html>302", b"200"] {
            assert!(crate::plugnet::body_of(bad.to_vec()).is_err(), "{:?}", String::from_utf8_lossy(bad));
        }
        assert_eq!(crate::plugnet::body_of(b"tile200".to_vec()).unwrap(), b"tile");
        // a body past the limit is never taken for a whole one
        let mut big = vec![0u8; crate::plugnet::MAX_BYTES + 1];
        big.extend(b"200");
        assert!(crate::plugnet::body_of(big).is_err());
    }
}
