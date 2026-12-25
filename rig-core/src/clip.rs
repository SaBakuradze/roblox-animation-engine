//! Direct tracks. Times are integer sample indices, never rounded seconds.
use crate::{Skeleton, Transform};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Debug)]
pub enum Priority {
    Core,
    Idle,
    Movement,
    Action,
    Action2,
    Action3,
    Action4,
}

impl Priority {
    pub(crate) fn token(self) -> u16 {
        match self {
            Self::Core => 1000,
            Self::Idle => 0,
            Self::Movement => 1,
            Self::Action => 2,
            Self::Action2 => 3,
            Self::Action3 => 4,
            Self::Action4 => 5,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub frame: u32,
    pub name: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub joint: String,
    pub keys: Vec<(u32, [f64; 7])>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub version: u32,
    pub rig_hash: String,
    pub name: String,
    pub fps: u32,
    pub intervals: u32,
    pub looped: bool,
    pub root_motion: String,
    pub priority: Priority,
    #[serde(default)]
    pub markers: Vec<Marker>,
    pub tracks: Vec<Track>,
}

pub(crate) fn valid_text(s: &str) -> bool {
    s.chars().all(|ch| matches!(ch,'\t'|'\n'|'\r'|' '..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}'))
}

pub(crate) fn blend(a: Transform, b: Transform, t: f64) -> Transform {
    let q = if a.rotation.dot(b.rotation) < 0. {
        -b.rotation
    } else {
        b.rotation
    };
    Transform {
        translation: a.translation.lerp(b.translation, t),
        rotation: a.rotation.slerp(q, t).normalize(),
    }
}

impl Clip {
    /// Resolve sparse tracks once, in skeleton order. Omitted joints stay neutral.
    pub(crate) fn bake(&self, sk: &Skeleton) -> Result<Vec<Vec<Transform>>, String> {
        if self.version != 1 || self.rig_hash != sk.rest_hash() || self.root_motion != "in_place" {
            return Err("expected v1, matching rig_hash and in_place root motion".into());
        }
        if self.fps == 0
            || self.intervals == 0
            || self.name.trim().is_empty()
            || !valid_text(&self.name)
        {
            return Err("invalid clip name, fps or duration".into());
        }
        if (self.intervals as u64 + 1) * sk.links.len() as u64 > 1_000_000 {
            return Err("batch exceeds one million joint samples per clip".into());
        }
        for m in &self.markers {
            if m.frame > self.intervals
                || m.name.trim().is_empty()
                || !valid_text(&m.name)
                || !valid_text(&m.value)
            {
                return Err("invalid marker or marker outside clip".into());
            }
        }
        let mut keyed = vec![Vec::new(); sk.links.len()];
        for track in &self.tracks {
            let name = &track.joint;
            let &i = sk
                .indices
                .get(name)
                .ok_or_else(|| format!("unknown track {name}"))?;
            let keys: &mut Vec<(u32, Transform)> = &mut keyed[i];
            if !keys.is_empty() || track.keys.first().map(|k| k.0) != Some(0) {
                return Err(format!("{name}: duplicate track or missing frame zero"));
            }
            for &(frame, raw) in &track.keys {
                let mut x = Transform::from_delta(raw)?;
                if !x.translation.as_vec3().is_finite() {
                    return Err(format!("{name}: translation exceeds Studio precision"));
                }
                if frame > self.intervals {
                    return Err(format!("{name}: key outside clip"));
                }
                if let Some(&(prev, p)) = keys.last() {
                    if frame <= prev {
                        return Err(format!("{name}: keys must be strictly increasing"));
                    }
                    if p.rotation.dot(x.rotation) < 0. {
                        x.rotation = -x.rotation
                    }
                }
                keys.push((frame, x));
            }
            if self.looped {
                let (end, b) = keys[keys.len() - 1];
                let a = keys[0].1;
                if end == self.intervals {
                    if a.translation.distance(b.translation) > 1e-6
                        || a.rotation.dot(b.rotation).abs() < 1. - 1e-10
                    {
                        return Err(format!("{name}: conflicting loop endpoint"));
                    }
                    keys.pop();
                }
                keys.push((self.intervals, a));
            }
        }
        let mut frames =
            vec![vec![Transform::IDENTITY; sk.links.len()]; self.intervals as usize + 1];
        for (i, keys) in keyed.iter().enumerate() {
            if keys.is_empty() {
                continue;
            }
            let mut k = 0;
            for (frame, row) in frames.iter_mut().enumerate() {
                let f = frame as u32;
                while k + 1 < keys.len() && keys[k + 1].0 <= f {
                    k += 1
                }
                let (start, a) = keys[k];
                row[i] = match keys.get(k + 1) {
                    Some(&(end, b)) if f > start => {
                        blend(a, b, (f - start) as f64 / (end - start) as f64)
                    }
                    _ => a,
                };
            }
        }
        Ok(frames)
    }
}
