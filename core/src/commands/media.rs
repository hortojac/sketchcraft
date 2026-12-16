//! Sheets, animation and video.
//! Arms of `Engine::run`; each works on the model being edited (inside `edit`, the open component's definition).

use super::*;

impl Engine {
    pub(super) fn run_media(&mut self, cmd: Command) -> Result<Value> {
        let m: &mut Model = active_model!(self);
        Ok(match cmd {
            Command::Animate { path, fps, transition, delay, views, turntable, timeline, opts } => {
                let fps = fps.clamp(1.0, 60.0);
                // laid out, the video shows what the view shows
                let shown = self.shown_model();
                if timeline {
                    let model: &Model = &shown;
                    let fs = crate::timeline::frames(model, &model.timeline, fps, &|d, t| timeline_sun(model, d, t))?;
                    if fs.is_empty() {
                        bail!("the timeline is empty: add a clip first");
                    }
                    return Ok(json!({"path": path, "frames": crate::animate::animate_cams(model, &path, &crate::timeline::cameras(&fs), fps, &opts)?}));
                }
                let a = crate::animate::Anim { fps, transition, delay, views, turntable };
                json!({"path": path, "frames": crate::animate::animate(&shown, &path, &a, &opts)?})
            }
            Command::Blueprint { path, sheet, project, notes } => {
                let project = project.unwrap_or_else(|| std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Project".into()));
                let building = crate::environment::without(&self.model);
                json!({"path": path, "pages": crate::layout::blueprint(&building, &path, &sheet, &project, &notes)?, "levels": crate::layout::floor_levels(&building)})
            }
            Command::Levels => json!({"levels": crate::layout::floor_levels(&crate::environment::without(&self.model))}),
            Command::Timeline { clips } => {
                m.timeline = crate::timeline::Timeline { clips };
                // check it now, so a bad clip is caught when it's made
                let model = &*m;
                let n = crate::timeline::frames(model, &model.timeline, 10.0, &|d, t| timeline_sun(model, d, t))?.len();
                json!({"clips": m.timeline.clips.len(), "seconds": m.timeline.clips.iter().map(|c| c.seconds).sum::<f64>(), "frames_at_10fps": n})
            }
            Command::TimelineFrames { fps } => {
                let fps = fps.clamp(1.0, 60.0);
                let model = &self.model;
                let fs = crate::timeline::frames(model, &model.timeline, fps, &|d, t| timeline_sun(model, d, t))?;
                json!({"fps": fps, "frames": fs})
            }
            Command::AnimKey { mut ids, camera, view, mut eye, mut target, mut fov, time, frame, channels, position, rotation, scale, visible, values, interp, ease } => {
                use crate::anim::{Channel, Ease, Interp, Key, CAMERA, CAMERA_CHANNELS};
                let fps = self.model.anim.fps;
                // no time given: where the timeline is showing the model (Set Key from a plugin or an agent), else the start
                let t = anim_time(time, frame, fps)?.or(self.anim_at).unwrap_or(0.0);
                if camera && !ids.contains(&CAMERA) {
                    ids.push(CAMERA);
                }
                if ids.is_empty() {
                    bail!("anim_key needs ids: the groups or components to key (or camera: true)");
                }
                let of_camera = ids.contains(&CAMERA);
                if let Some(name) = &view {
                    let Some(v) = self.model.views.iter().find(|v| v.name == *name) else { bail!("there is no saved view called {name:?}") };
                    (eye, target, fov) = (eye.or(Some(v.eye)), target.or(Some(v.target)), fov.or(Some(v.fov)));
                }
                if of_camera && ids.len() > 1 {
                    bail!("key the camera on its own, not together with objects");
                }
                if !of_camera && (eye.is_some() || target.is_some() || fov.is_some()) {
                    bail!("eye, target and fov are the camera's: say camera: true");
                }
                for id in &ids {
                    if *id != CAMERA && !self.model.groups.contains_key(id) && !self.model.instances.contains_key(id) {
                        bail!("{id} isn't a group or a component");
                    }
                }
                // the values to set, by channel
                let mut set: std::collections::BTreeMap<Channel, f64> = Default::default();
                for (name, v) in values.iter().flatten() {
                    for c in Channel::parse(name)? {
                        set.insert(c, *v);
                    }
                }
                for (cs, v) in [([Channel::Px, Channel::Py, Channel::Pz], position), ([Channel::Rx, Channel::Ry, Channel::Rz], rotation), ([Channel::Ex, Channel::Ey, Channel::Ez], eye), ([Channel::Tx, Channel::Ty, Channel::Tz], target)] {
                    for (c, x) in cs.iter().zip(v.into_iter().flatten()) {
                        set.insert(*c, x);
                    }
                }
                match scale {
                    None | Some(Value::Null) => {}
                    Some(Value::Number(n)) => set.extend([Channel::Sx, Channel::Sy, Channel::Sz].map(|c| (c, n.as_f64().unwrap_or(1.0)))),
                    Some(Value::Array(a)) if a.len() == 3 => {
                        for (c, x) in [Channel::Sx, Channel::Sy, Channel::Sz].iter().zip(&a) {
                            set.insert(*c, x.as_f64().ok_or_else(|| anyhow::anyhow!("scale is a number or three numbers"))?);
                        }
                    }
                    Some(_) => bail!("scale is a number or three numbers"),
                }
                if let Some(v) = fov {
                    set.insert(Channel::Fov, v);
                }
                if let Some(v) = visible {
                    set.insert(Channel::Vis, if v { 1.0 } else { 0.0 });
                }
                let chans: Vec<Channel> = match channels {
                    Some(names) => {
                        let mut out = vec![];
                        for n in &names {
                            out.extend(Channel::parse(n)?);
                        }
                        out
                    }
                    // a first camera key says where it all is, so nothing is left to the view that frames the model
                    None if of_camera && (eye.is_some() || target.is_some() || set.is_empty() || (values.is_none() && !self.model.anim.camera.has_keys())) => CAMERA_CHANNELS.to_vec(),
                    // values given: those channels; nothing given: all (Set Key keys the object as it is)
                    None if !set.is_empty() => set.keys().copied().collect(),
                    None => crate::anim::CHANNELS.to_vec(),
                };
                let cam = of_camera.then(|| crate::anim::camera_at(&self.model, t).unwrap_or_else(|| crate::render::camera_for(&self.model, &Default::default())));
                let mut n = 0;
                for id in &ids {
                    // what the animation already holds at that time, for channels without a given value
                    let held = crate::anim::eval(&self.model, t, Some(&[*id])).into_iter().next();
                    for &c in &chans {
                        let v = match set.get(&c) {
                            Some(v) => *v,
                            None if c.is_camera() => cam.as_ref().map_or(c.rest(), |k| match c {
                                Channel::Ex => k.eye[0],
                                Channel::Ey => k.eye[1],
                                Channel::Ez => k.eye[2],
                                Channel::Tx => k.target[0],
                                Channel::Ty => k.target[1],
                                Channel::Tz => k.target[2],
                                _ => k.fov,
                            }),
                            None => held.as_ref().map_or(c.rest(), |p| match c {
                                Channel::Px => p.position[0],
                                Channel::Py => p.position[1],
                                Channel::Pz => p.position[2],
                                Channel::Rx => p.rotation[0],
                                Channel::Ry => p.rotation[1],
                                Channel::Rz => p.rotation[2],
                                Channel::Sx => p.scale[0],
                                Channel::Sy => p.scale[1],
                                Channel::Sz => p.scale[2],
                                Channel::Vis => if p.visible { 1.0 } else { 0.0 },
                                _ => c.rest(),
                            }),
                        };
                        // a key already there keeps its curve unless this call says otherwise
                        let old = self.model.anim.track(*id).and_then(|tr| tr.channels.get(&c)).and_then(|ks| ks.iter().find(|k| (k.t - t).abs() < 1e-6)).copied();
                        let key = Key {
                            t,
                            v,
                            interp: interp.or(old.map(|k| k.interp)).unwrap_or(Interp::Auto),
                            ease: ease.or(old.map(|k| k.ease)).unwrap_or(Ease::None),
                        };
                        self.model.anim.set_key(*id, c, key)?;
                        n += 1;
                    }
                }
                json!({"time": t, "frame": (t * fps).round(), "keys": n, "ids": ids})
            }
            Command::AnimClear { mut ids, all, camera, channels, time, frame } => {
                if camera {
                    ids.get_or_insert_default().push(crate::anim::CAMERA);
                }
                if ids.is_none() && !all {
                    bail!("anim_clear needs ids, camera: true, or all: true to clear every key");
                }
                let t = anim_time(time, frame, self.model.anim.fps)?;
                let chans = match channels {
                    Some(names) => {
                        let mut out = vec![];
                        for n in &names {
                            out.extend(crate::anim::Channel::parse(n)?);
                        }
                        Some(out)
                    }
                    None => None,
                };
                let removed = self.model.anim.clear(ids.as_deref(), chans.as_deref(), t);
                json!({"removed": removed, "objects": self.model.anim.tracks.len()})
            }
            Command::AnimRange { fps, start, end } => {
                let a = &mut self.model.anim;
                if let Some(f) = fps {
                    if !(1.0..=120.0).contains(&f) {
                        bail!("fps is 1 to 120");
                    }
                    a.fps = f;
                }
                for (slot, v) in [(&mut a.start, start), (&mut a.end, end)] {
                    if let Some(v) = v {
                        if v.is_some_and(|x| !x.is_finite() || !(0.0..=crate::anim::MAX_SECONDS).contains(&x)) {
                            bail!("the range is 0 to {} seconds", crate::anim::MAX_SECONDS);
                        }
                        *slot = v;
                    }
                }
                let (s, e) = a.range();
                json!({"fps": a.fps, "start": s, "end": e})
            }
            Command::AnimShow { time, frame } => {
                let t = anim_time(time, frame, self.model.anim.fps)?;
                self.anim_at = t;
                // where the keyed camera is then, for a view that looks through it
                json!({"anim_at": t, "camera": t.and_then(|t| crate::anim::camera_at(&self.model, t))})
            }
            Command::AnimCurve { id, channels, from, to, samples } => {
                let a = &self.model.anim;
                let Some(tr) = a.track(id) else { bail!("{id} has no keys") };
                let (rs, re) = a.range();
                let (from, to) = (from.unwrap_or(rs), to.unwrap_or(re));
                if !from.is_finite() || !to.is_finite() || to < from {
                    bail!("from and to are times in seconds, from first");
                }
                let chans: Vec<crate::anim::Channel> = match channels {
                    Some(names) => {
                        let mut out = vec![];
                        for n in &names {
                            out.extend(crate::anim::Channel::parse(n)?);
                        }
                        out
                    }
                    None => tr.channels.keys().copied().collect(),
                };
                let mut curves = serde_json::Map::new();
                for c in chans {
                    if let Some(keys) = tr.channels.get(&c) {
                        curves.insert(c.name().into(), json!(crate::anim::sample(keys, from, to, samples)));
                    }
                }
                json!({"id": id, "from": from, "to": to, "samples": samples.clamp(2, 2000), "curves": curves})
            }
            Command::AnimExport { path, fps, fixed_camera, opts } => {
                json!({"path": path, "frames": crate::anim::export(&self.model, &path, fps, &opts, fixed_camera)?})
            }
            Command::AnimInfo { ids } => {
                let model = &self.model;
                let a = &model.anim;
                let (s, e) = a.range();
                let tracks: Vec<Value> = a
                    .tracks
                    .iter()
                    .filter(|(id, _)| ids.as_ref().is_none_or(|w| w.contains(id)))
                    .map(|(id, tr)| {
                        let (kind, name) = match (model.groups.get(id), model.instances.get(id)) {
                            (Some(g), _) => ("group", Some(g.name.clone())),
                            (None, Some(i)) => ("instance", Some(i.name.clone())),
                            _ => ("missing", None),
                        };
                        json!({"id": id, "kind": kind, "name": name, "channels": tr.channels.iter().map(|(c, k)| (c.name(), k)).collect::<std::collections::BTreeMap<_, _>>()})
                    })
                    .collect();
                json!({"fps": a.fps, "start": s, "end": e, "has_keys": a.has_keys(), "tracks": tracks, "camera": a.camera.channels.iter().map(|(c, k)| (c.name(), k)).collect::<std::collections::BTreeMap<_, _>>()})
            }
            Command::AnimEval { time, frame, ids } => {
                let t = anim_time(time, frame, self.model.anim.fps)?.or(self.anim_at).unwrap_or(0.0);
                json!({"time": t, "poses": crate::anim::eval(&self.model, t, ids.as_deref()), "camera": crate::anim::camera_at(&self.model, t)})
            }
            Command::VideoFrame { session, index, data } => {
                use base64::Engine as _;
                if index >= crate::timeline::MAX_FRAMES || data.len() > 40 << 20 {
                    bail!("that frame is out of range");
                }
                let dir = video_dir(&session)?;
                std::fs::create_dir_all(&dir)?;
                let (head, b64) = data.split_once(',').unwrap_or(("", &data));
                let ext = if head.contains("jpeg") { "jpg" } else { "png" };
                let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim())?;
                crate::safety::write_output(dir.join(format!("frame_{index:05}.{ext}")), bytes)?;
                json!({"index": index})
            }
            Command::VideoFinish { session, path, fps } => {
                let dir = video_dir(&session)?;
                let ext = if dir.join("frame_00000.jpg").exists() { "jpg" } else { "png" };
                let mut c = std::process::Command::new("ffmpeg");
                c.args(["-y", "-loglevel", "error", "-framerate"])
                    .arg(format!("{}", fps.clamp(1.0, 60.0)))
                    .arg("-i")
                    .arg(dir.join(format!("frame_%05d.{ext}")))
                    .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2"])
                    .arg(crate::safety::path_arg(&path));
                let out = crate::helper::run(c, crate::helper::VIDEO);
                let frames = std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
                std::fs::remove_dir_all(&dir).ok();
                match out {
                    Ok(o) if o.status.success() => json!({"path": path, "frames": frames}),
                    Ok(o) => bail!("ffmpeg couldn't make the video: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")),
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => bail!("ffmpeg {}", e),
                    Err(_) => bail!("making a video needs ffmpeg installed (brew install ffmpeg)"),
                }
            }
            Command::GifFrames { data } => {
                use base64::Engine as _;
                let b64 = data.split_once(',').map_or(data.as_str(), |(_, b)| b);
                let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|_| anyhow::anyhow!("data is the GIF file's bytes, base64"))?;
                let (width, height, frames) = crate::flipbook::gif_frames(&bytes)?;
                let frames: Vec<Value> = frames.iter().map(|f| json!({"data": format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&f.png)), "delay_ms": f.delay_ms})).collect();
                json!({"width": width, "height": height, "frames": frames})
            }
            Command::TracePlan { data, scale, deskew } => crate::plantrace::run(&data, scale, deskew)?,
            Command::ImageHeights { data, size } => crate::plantrace::heights(&data, size)?,
            Command::FlipbookExport { path, frames, hide, fps, opts } => {
                let shown = self.shown_model();
                json!({"path": path, "frames": crate::flipbook::export(&shown, &path, &frames, &hide, fps, &opts)?})
            }
            other => unreachable!("command routed to the wrong group: {other:?}"),
        })
    }
}

/// A time in seconds from `time` or `frame` (at `fps`).
fn anim_time(time: Option<f64>, frame: Option<f64>, fps: f64) -> Result<Option<f64>> {
    let t = match (time, frame) {
        (Some(_), Some(_)) => bail!("give time or frame, not both"),
        (Some(t), None) => Some(t),
        (None, Some(f)) => Some(f / fps.max(1.0)),
        (None, None) => None,
    };
    if t.is_some_and(|t| !t.is_finite()) {
        bail!("the time isn't a number");
    }
    Ok(t)
}
