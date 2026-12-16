//! Position Texture: move, rotate, scale and skew a face's picture. The change is an affine map of the picture's
//! own plane (the "picture space": u times the tile width, v times the tile height, in metres), applied to the face's
//! current coordinates and kept as the face's own corner coordinates (`Face::uv`), so it composes with a painted-through
//! placement (`Face::tex`) and with a projection alike. Design notes: docs/dev/position-texture.md.

use crate::geom;
use crate::model::{FaceUv, Id, Model, Texture};
use crate::texmap::Mapping;
use anyhow::{bail, Result};
use glam::DVec3;
use std::collections::HashMap;

/// An affine map of the picture plane: the same code the pins' preview runs.
pub use viewmath::lay::Affine;

fn check(a: &Affine) -> Result<()> {
    if a.0.iter().any(|v| !v.is_finite()) {
        bail!("the transform has a value that isn't a number");
    }
    if a.is_flat() {
        bail!("the transform squashes the picture flat (a scale of 0)");
    }
    Ok(())
}

/// A material's lay of the picture, without the picture itself.
pub type Frames = HashMap<String, Texture>;

/// One face's picture now: per loop the corners' picture-space coordinates, the loops' points, the tile size, the material.
type Corners = (Vec<Vec<[f64; 2]>>, Vec<Vec<DVec3>>, (f64, f64), String);

impl Model {
    /// Every textured material's placement rule, without the image bytes.
    pub fn texture_frames(&self) -> Frames {
        let lite = |t: &Texture| Texture { data: String::new(), width: t.width, height: t.height, project: t.project, origin: t.origin };
        let mut out = Frames::new();
        for d in self.definitions.values() {
            for (n, m) in &d.model.materials {
                if let Some(t) = &m.texture {
                    out.insert(n.clone(), lite(t));
                }
            }
        }
        for (n, m) in &self.materials {
            if let Some(t) = &m.texture {
                out.insert(n.clone(), lite(t));
            }
        }
        out
    }

    pub(crate) fn picture_corners(&self, id: Id, frames: &Frames, fresh: bool) -> Result<Corners> {
        let f = self.faces.get(&id).ok_or_else(|| anyhow::anyhow!("no face {id} here (open the component to edit its faces)"))?;
        let Some(name) = f.material.as_deref() else { bail!("face {id} has no picture: paint it with a textured material first") };
        let Some(t) = frames.get(name) else { bail!("face {id}'s material \"{name}\" has no picture") };
        let loops: Vec<Vec<DVec3>> = f.loops().map(|l| self.pts(l)).collect();
        let (w, h) = (t.width.max(1e-6), t.height.max(1e-6));
        let own = f.uv.as_ref().filter(|u| u.fits(f) && !fresh);
        let uv: Vec<Vec<[f64; 2]>> = match own {
            Some(u) => std::iter::once(&u.outer).chain(u.holes.iter()).map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect(),
            None => {
                let place = f.tex.as_ref().filter(|p| !fresh && f.material.as_deref() == Some(p.material.as_str()));
                let map = Mapping::of_place(t, place, geom::newell(&loops[0]));
                loops.iter().map(|l| l.iter().map(|p| map.uv(*p)).collect()).collect()
            }
        };
        let pic = uv.into_iter().map(|l| l.into_iter().map(|p| [p[0] * w, p[1] * h]).collect()).collect();
        Ok((pic, loops, (w, h), name.to_string()))
    }

    /// What Position needs to draw its pins: per loop the corners' points and picture-space coordinates, the tile size.
    pub fn texture_frame(&self, id: Id, frames: &Frames, fresh: bool) -> Result<serde_json::Value> {
        let (pic, loops, (w, h), material) = self.picture_corners(id, frames, fresh)?;
        let f = &self.faces[&id];
        let n = geom::newell(&loops[0]);
        Ok(serde_json::json!({
            "material": material, "tile": [w, h], "normal": [n.x, n.y, n.z],
            "own": !fresh && f.uv.as_ref().is_some_and(|u| u.fits(f)),
            "points": loops.iter().map(|l| l.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "picture": pic,
        }))
    }

    /// Change the pictures of faces by the map `m` (picture space); `m` gets each face's middle (its default pivot).
    /// Returns how many faces changed. Nothing changes if it is refused.
    pub fn position_texture(&mut self, ids: &[Id], m: &dyn Fn([f64; 2]) -> Affine, frames: &Frames) -> Result<usize> {
        self.check_unlocked(ids)?;
        let mut faces = self.faces_of(ids)?;
        faces.sort_unstable();
        faces.dedup();
        if faces.is_empty() {
            bail!("select a face to position its texture");
        }
        let mut done = Vec::with_capacity(faces.len());
        for id in faces {
            let (pic, _, (w, h), _) = self.picture_corners(id, frames, false)?;
            let n = pic.iter().map(Vec::len).sum::<usize>().max(1) as f64;
            let mid = pic.iter().flatten().fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
            let a = m(mid);
            check(&a)?;
            let back = |r: &Vec<[f64; 2]>| r.iter().map(|p| a.apply(*p)).map(|p| crate::model::uv32([p[0] / w, p[1] / h])).collect::<Result<Vec<_>>>();
            let mut rings = pic.iter().map(back);
            let outer = rings.next().transpose()?.unwrap_or_default();
            done.push((id, FaceUv { outer, holes: rings.collect::<Result<_>>()? }));
        }
        let n = done.len();
        for (id, uv) in done {
            self.faces.get_mut(&id).unwrap().uv = Some(uv);
        }
        Ok(n)
    }

    /// Put faces' pictures back to the material's own placement (drops both the projection and the painted-through place).
    pub fn reset_texture_position(&mut self, ids: &[Id]) -> Result<usize> {
        self.check_unlocked(ids)?;
        let mut n = 0;
        for id in self.faces_of(ids)? {
            let f = self.faces.get_mut(&id).unwrap();
            n += (f.uv.take().is_some() | f.tex.take().is_some()) as usize;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_or_broken_map_is_refused() {
        assert!(check(&Affine::about([0.0; 2], [0.0; 2], 0.0, [0.0, 1.0], [0.0; 2])).is_err());
        assert!(check(&Affine([f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0])).is_err());
        assert!(check(&Affine::IDENTITY).is_ok());
    }
}
