//! Photos of a thing into a scan, and a scan into a model (#591).

use super::*;

impl Engine {
    pub(super) fn run_scanning(&mut self, cmd: Command) -> Result<Value> {
        match cmd {
            Command::PhotoScanInfo { folder } => {
                let missing = crate::photoscan::missing();
                let mut r = json!({"can": missing.is_none(), "missing": missing});
                if let Some(f) = folder {
                    r["photos"] = json!(crate::photoscan::photos_in(std::path::Path::new(&f))?.len());
                }
                Ok(r)
            }
            Command::PhotoScan { folder, detail } => {
                // a new scan replaces the last (stopping it if it's still going)
                self.scan_job = None;
                let job = crate::photoscan::start(std::path::Path::new(&folder), detail.as_deref().unwrap_or("reduced"))?;
                let photos = job.photos;
                self.scan_job = Some(job);
                Ok(json!({"started": true, "photos": photos}))
            }
            Command::PhotoScanStatus => {
                let Some(job) = self.scan_job.as_mut() else { return Ok(json!({"running": false})) };
                let ended = job.poll();
                let p = job.progress.lock().map(|p| p.clone()).unwrap_or_default();
                let mut r = json!({"running": ended.is_none(), "progress": p.done, "skipped": p.skipped, "photos": job.photos, "seconds": job.started.elapsed().as_secs_f64()});
                match ended {
                    Some(Ok(_)) => r["scan"] = json!(true),
                    Some(Err(e)) => r["error"] = json!(e),
                    None => {}
                }
                Ok(r)
            }
            Command::PhotoScanStop => {
                if let Some(job) = self.scan_job.as_mut() {
                    job.stop();
                }
                Ok(json!({}))
            }
            Command::ImportScan { path, up, turn, size, clean, points, detail, name } => {
                if !clean && !points {
                    bail!("nothing to make: ask for the clean faces, the points, or both");
                }
                let file = match &path {
                    Some(p) => std::path::PathBuf::from(p),
                    None => match self.scan_job.as_mut().and_then(|j| j.poll()) {
                        Some(Ok(p)) => p,
                        Some(Err(e)) => bail!("{e}"),
                        None => bail!("there is no finished scan to bring in"),
                    },
                };
                let mut scan = crate::photoscan::read(&file)?;
                scan.without_crumbs();
                let up = match up.trim().to_lowercase().as_str() {
                    "x" => DVec3::X,
                    "-x" => DVec3::NEG_X,
                    "y" => DVec3::Y,
                    "-y" => DVec3::NEG_Y,
                    "z" => DVec3::Z,
                    "-z" => DVec3::NEG_Z,
                    u => bail!("up must be x, -x, y, -y, z or -z (not {u})"),
                };
                let turned = glam::DMat3::from_rotation_z((turn % 4) as f64 * std::f64::consts::FRAC_PI_2) * crate::scanfit::square_up(&scan, up);
                scan.placed(turned, 1.0);
                let was = scan.bounds().1 - scan.bounds().0;
                if was.min_element() <= 0.0 {
                    bail!("this scan is flat: there is no solid in it");
                }
                if let Some(s) = size {
                    let have = was[s.along as usize];
                    if !(s.length.is_finite() && s.length > 1e-3 && s.length < 1e4) {
                        bail!("a size must be between 1 mm and 10 km");
                    }
                    scan.placed(glam::DMat3::IDENTITY, s.length / have);
                }
                let (lo, hi) = scan.bounds();
                // beside what is there already, not in it
                let at = self.model.world_bounds().map_or(DVec3::ZERO, |(_, far)| DVec3::X * (far.x - lo.x + (hi.x - lo.x) * 0.25));
                let label: String = name.filter(|n| !n.trim().is_empty()).map_or_else(|| "Scan".into(), |n| n.trim().chars().take(80).collect());
                let mut r = json!({"size": (hi - lo).to_array()});
                let m = &mut self.model;
                let (pts, cols) = scan.sprinkle(SCAN_POINTS);
                if clean {
                    // painted the color most of it has
                    let mid = |k: usize| {
                        let mut v: Vec<u8> = cols.iter().skip(k).step_by(3).copied().collect();
                        v.sort_unstable();
                        v.get(v.len() / 2).copied().unwrap_or(180) as f32 / 255.0
                    };
                    let color = [mid(0), mid(1), mid(2)];
                    let mut key = label.clone();
                    let mut k = 2;
                    while m.materials.contains_key(&key) {
                        key = format!("{label} {k}");
                        k += 1;
                    }
                    let mut fit = crate::scanfit::fit(&scan, detail, Some(key.clone()))?;
                    fit.faces.iter_mut().for_each(|f| f.shift(at));
                    m.materials.insert(key, crate::model::Material { color, opacity: 1.0, ..Default::default() });
                    let g = crate::csg::to_group(m, &fit.faces, &label)?;
                    r["group"] = json!(g);
                    r["covers"] = json!(fit.covers);
                    r["faces"] = json!(m.faces.values().filter(|f| f.group == Some(g)).count());
                }
                if points {
                    let moved: Vec<f32> = pts.chunks_exact(3).flat_map(|p| [p[0] + at.x as f32, p[1], p[2]]).collect();
                    let id = m.new_id();
                    r["points"] = json!(moved.len() / 3);
                    r["cloud"] = json!(id);
                    m.clouds.insert(id, crate::cloud::Cloud { name: label, points: moved.into(), colors: cols.into(), hidden: false, version: 0 });
                }
                Ok(r)
            }
            _ => unreachable!("run_scanning got a command that is not its own"),
        }
    }
}

/// How many points a scan is shown with: close enough together to look like a surface, a few MB in the file.
const SCAN_POINTS: usize = 250_000;
