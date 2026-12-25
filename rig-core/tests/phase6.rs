use anim_rig_core::creature::{
    batch::{Batch, Input},
    locomotion::{Archetype, Leg, Profile},
};
use serde_json::{json, Value};
use std::{fs, process::Command};

mod support;
use support::{check, parse};

const BIPED: &str = include_str!("../examples/biped.json");
const QUAD: &str = include_str!("../examples/quadruped.json");
const MULTI: &str = include_str!("../examples/multi_legged.json");
const DRIFT: &str = include_str!("../examples/drifter.json");

#[test]
fn biped_plants_feet_under_rotated_pelvis_and_swings_opposite_arms() {
    check(parse(BIPED), &[0., 0.5]);
    let (p, _) = parse(BIPED).generate().unwrap();
    let w = p.replay().unwrap();
    let j = |s: &str| w.joints.iter().position(|x| x == s).unwrap();
    let f = &w.clips["Walk"][0];
    assert!(f[j("L_tip")][2] > 0. && f[j("Arm.LHand")][2] < 0.);
    assert!(f[j("R_tip")][2] < 0. && f[j("Arm.RHand")][2] > 0.);
    let mut no_arms = parse(BIPED);
    no_arms.arms = None;
    check(no_arms, &[0., 0.5]);
}

#[test]
fn quadruped_four_beat_and_scaled_stride() {
    check(parse(QUAD), &[0.25, 0.75, 0., 0.5]);
    let mut q = parse(QUAD);
    for (_, _, m) in &mut q.bones {
        for i in [3, 7, 11] {
            m[i] *= 2.5;
        }
    }
    q.walk_frames = Some(48);
    q.stride = Some(2.3);
    q.lift = Some(0.43);
    q.duty = Some(0.7);
    check(q, &[0.25, 0.75, 0., 0.5]);
}

#[test]
fn splayed_hexapod_and_octopod_plant_alternating_groups() {
    check(parse(MULTI), &[0., 0.5, 0.5, 0., 0., 0.5]);
    let mut p = parse(MULTI);
    for i in 0..2 {
        let mut names = Vec::new();
        for j in 0..3 {
            let (name, parent, mut m) = p.bones[2 + i * 3 + j].clone();
            m[11] *= -2.;
            let name = name.replace("P0", "P3");
            names.push(name.clone());
            p.bones
                .push((name, if j == 0 { parent } else { p.bones.len() }, m));
        }
        p.legs.push(Leg {
            upper: names[0].clone(),
            lower: names[1].clone(),
            foot: names[2].clone(),
            hock: None,
            pole: Some([0., 1., 0.]),
            max_degrees: None,
        });
    }
    check(p, &[0., 0.5, 0.5, 0., 0., 0.5, 0.5, 0.]);
}

#[test]
fn odd_leg_count_uses_a_wave() {
    let mut p = parse(MULTI);
    p.legs.pop();
    p.bones.truncate(p.bones.len() - 3);
    check(p, &[0., 0.2, 0.4, 0.6, 0.8]);
}

#[test]
fn refuses_ambiguous_or_disconnected_bindings() {
    let mutations: Vec<fn(&mut Profile)> = vec![
        |p| p.version = 1,
        |p| p.expected_rest_hash = Some("stale".into()),
        |p| p.template = Archetype::Quadruped,
        |p| p.body = "missing".into(),
        |p| p.legs[0].lower = "R_lower".into(),
        |p| p.legs[0].foot = "R_tip".into(),
        |p| p.legs[0].pole = Some([0.; 3]),
        |p| p.arms = Some(["L_upper".into(), "Arm.R".into()]),
        |p| p.arms = Some(["Arm.L".into(), "Arm.LHand".into()]),
        |p| p.legs[0].max_degrees = Some([0., 0.]),
        |p| p.walk_frames = Some(0),
        |p| p.lift = Some(f64::NAN),
        |p| p.duty = Some(1.),
        |p| p.stride = Some(-0.1),
        |p| p.body = "Chest".into(),
        |p| p.legs[0].hock = Some("L_tip".into()),
    ];
    for (i, mutate) in mutations.into_iter().enumerate() {
        let mut p = parse(BIPED);
        mutate(&mut p);
        assert!(p.generate().is_err(), "accepted mutation {i}");
    }
    let mut p = parse(QUAD);
    p.stride = Some(120.);
    assert!(p.generate().err().unwrap().contains("unreachable"));
}

fn jobs(workers: usize) -> Value {
    let profiles: Vec<Value> = [MULTI, DRIFT, QUAD, BIPED]
        .into_iter()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    json!({"version":1,"workers":workers,"profiles":profiles})
}

#[test]
fn mixed_parallel_jobs_match_single_jobs_and_keep_order() {
    let run = |n| {
        serde_json::from_value::<Batch<Input>>(jobs(n))
            .unwrap()
            .encode()
            .unwrap()
    };
    let a = run(1);
    let b = run(4);
    assert_eq!(a.len(), 4);
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert_eq!(x.gait.is_some(), i != 1);
        assert_eq!(x.gait, y.gait);
        assert_eq!(x.channels, y.channels);
        assert_eq!(x.world, y.world);
    }
    let old = serde_json::from_str::<Input>(DRIFT).unwrap().encode().unwrap();
    assert_eq!(a[1].channels, old.channels);
    assert_eq!(a[1].world, old.world);
}

#[test]
fn invalid_last_template_fails_before_any_batch_output() {
    let path = std::env::temp_dir().join(format!(
        "phase6-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut bad = jobs(3);
    bad["profiles"][3]["stride"] = json!(100.);
    let file = path.with_extension("json");
    fs::write(&file, bad.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_anim-rig-core"))
        .args(["batch", "--rig", "h5"])
        .arg(&file)
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_file(file).unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("job 3"));
    assert!(!path.exists());
}
