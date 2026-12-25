//! Independent creature jobs. Keep every single clip sequential and return input order.
use super::{locomotion, Profile};
use serde::Deserialize;
use std::thread;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch<P = Profile> {
    pub version: u32,
    pub workers: Option<usize>,
    pub profiles: Vec<P>,
}

#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "a legacy v1 profile, v2 preset, or v1 motion recipe"
)]
pub enum Input {
    Species(Profile),
    Preset(locomotion::Profile),
    Recipe(super::MotionRecipe),
}

impl From<Profile> for Input {
    fn from(p: Profile) -> Self {
        Self::Species(p)
    }
}

pub struct Encoded {
    pub channels: Vec<u8>,
    pub world: Vec<u8>,
    pub gait: Option<Vec<u8>>,
    pub recipe: Option<Vec<u8>>,
    /// Studio import file: one KeyframeSequence per clip.
    pub studio: Vec<u8>,
}

pub fn encode(profile: Profile) -> Result<Encoded, String> {
    Input::Species(profile).encode()
}

impl Input {
    pub fn encode(self) -> Result<Encoded, String> {
        let mut one_shots = Vec::new();
        let mut note = |r: &super::MotionRecipe| {
            one_shots.extend(r.clips.iter().filter(|(_, c)| !c.looped).map(|(n, _)| n.clone()))
        };
        let (packet, gait, recipe) = match self {
            Self::Species(profile) => (profile.generate()?, None, None),
            Self::Recipe(recipe) => {
                note(&recipe);
                (recipe.bake()?, None, None)
            }
            Self::Preset(profile) => {
                let (recipe, plan) = profile.recipe()?;
                let json = serde_json::to_vec_pretty(&recipe).map_err(|e| e.to_string())?;
                let gait = plan
                    .map(|g| serde_json::to_vec(&g))
                    .transpose()
                    .map_err(|e| e.to_string())?;
                (recipe.bake()?, gait, Some(json))
            }
        };
        let channels = serde_json::to_vec(&packet).map_err(|e| e.to_string())?;
        let studio = packet.rbxmx(&one_shots)?.into_bytes();
        let world = serde_json::to_vec(&packet.replay()?).map_err(|e| e.to_string())?;
        Ok(Encoded {
            channels,
            world,
            gait,
            recipe,
            studio,
        })
    }
}

impl<P: Into<Input> + Send> Batch<P> {
    /// Validate and encode all jobs before the CLI creates any output.
    pub fn encode(self) -> Result<Vec<Encoded>, String> {
        let n = self.profiles.len();
        if self.version != 1 || !(1..=128).contains(&n) {
            return Err("expected v1 and 1..128 profiles per batch".into());
        }
        let requested = self.workers.unwrap_or(4);
        if !(1..=16).contains(&requested) {
            return Err("workers must be in 1..16".into());
        }
        let count = requested
            .min(n)
            .min(thread::available_parallelism().map_or(1, usize::from));
        let mut jobs = self.profiles.into_iter().enumerate();
        let chunk = n.div_ceil(count);
        let run = |group: Vec<(usize, P)>| {
            group
                .into_iter()
                .map(|(i, p)| p.into().encode().map_err(|e| format!("job {i}: {e}")))
                .collect::<Result<Vec<_>, String>>()
        };
        if count == 1 {
            return run(jobs.collect());
        }
        thread::scope(|scope| {
            let mut threads = Vec::new();
            while jobs.len() > 0 {
                let group = jobs.by_ref().take(chunk).collect();
                let handle = thread::Builder::new()
                    .spawn_scoped(scope, move || run(group))
                    .map_err(|e| format!("worker start: {e}"))?;
                threads.push(handle);
            }
            let mut output = Vec::with_capacity(n);
            for t in threads {
                output.extend(t.join().map_err(|_| "worker panicked")??);
            }
            Ok(output)
        })
    }
}
