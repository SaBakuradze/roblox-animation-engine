use anim_rig_core::{Batch, Binding, Delta, Joint, Rig, Skeleton};
use glam::DVec3;
use serde_json::json;

const I: [f64; 12] = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.];

fn bone(name: &str, parent: Option<usize>, rest: [f64; 12]) -> Joint {
    Joint {
        name: name.into(),
        parent,
        binding: Binding::Bone { rest },
        role: None,
        contact: None,
    }
}
fn rig(joints: Vec<Joint>) -> Rig {
    Rig {
        id: "example".into(),
        units: "studs".into(),
        basis: "right_handed_y_up".into(),
        joints,
    }
}
fn delta(name: &str, transform: [f64; 7]) -> Delta {
    Delta {
        joint: name.into(),
        transform,
    }
}

#[test]
fn branching_chain_inherits_rotation_without_moving_siblings() {
    let mut offset = I;
    offset[0] = 2.;
    let sk = Skeleton::new(rig(vec![
        bone("root", None, I),
        bone("tail", Some(0), offset),
        bone("tip", Some(1), offset),
        bone("ear", Some(0), offset),
    ]))
    .unwrap();
    let world = sk
        .forward(&[delta("tail", [0., 0., 0., 2., 0., 0., 2.])])
        .unwrap();
    assert!(world[2]
        .translation
        .abs_diff_eq(DVec3::new(2., 2., 0.), 1e-12));
    assert_eq!(world[3].translation, 2. * DVec3::X);
    assert_eq!(sk.forward(&[]).unwrap()[2].translation, 4. * DVec3::X);
}

#[test]
fn rotated_bone_rest_precedes_local_translation() {
    let z90 = [1., 2., 3., 0., -1., 0., 1., 0., 0., 0., 0., 1.];
    let sk = Skeleton::new(rig(vec![bone("root", None, z90)])).unwrap();
    let w = sk
        .forward(&[delta("root", [3., 0., 0., 1., 0., 0., 0.])])
        .unwrap();
    assert!(w[0].translation.abs_diff_eq(DVec3::new(1., 5., 3.), 1e-12));
}

#[test]
fn studio_r6_shoulder_preserves_both_bases_and_pivot() {
    let mut arm = bone("Right Arm", Some(0), I);
    arm.binding = Binding::Motor6d {
        c0: [1., 0.5, 0., 0., 0., 1., 0., 1., 0., -1., 0., 0.],
        c1: [-0.5, 0.5, 0., 0., 0., 1., 0., 1., 0., -1., 0., 0.],
    };
    let sk = Skeleton::new(rig(vec![bone("Torso", None, I), arm])).unwrap();
    let neutral = sk.forward(&[]).unwrap();
    assert!(neutral[1].translation.abs_diff_eq(1.5 * DVec3::X, 1e-12));
    // A local +90 around X becomes -90 around world Z.
    let swung = sk
        .forward(&[delta("Right Arm", [0., 0., 0., 1., 1., 0., 0.])])
        .unwrap();
    assert!((swung[1].rotation * DVec3::X).abs_diff_eq(-DVec3::Y, 1e-12));
    assert!(swung[1].translation.abs_diff_eq(0.5 * DVec3::X, 1e-12));
}

#[test]
fn rejects_empty_duplicate_and_blank_names() {
    assert!(Skeleton::new(rig(vec![])).is_err());
    for name in ["root", "  "] {
        assert!(Skeleton::new(rig(vec![bone("root", None, I), bone(name, Some(0), I)])).is_err());
    }
}

#[test]
fn rejects_extra_root_invalid_parents_and_cycles() {
    for parent in [None, Some(1), Some(2), Some(99)] {
        assert!(Skeleton::new(rig(vec![
            bone("root", None, I),
            bone("a", parent, I),
            bone("b", Some(1), I)
        ]))
        .is_err());
    }
    assert!(Skeleton::new(rig(vec![bone("root", Some(0), I)])).is_err());
}

#[test]
fn rejects_scale_shear_reflection_singular_and_nonfinite_bind() {
    for (index, value) in [(3, 2.), (4, 0.1), (3, -1.), (7, 0.), (0, f64::NAN)] {
        let mut bad = I;
        bad[index] = value;
        assert!(Skeleton::new(rig(vec![bone("root", None, bad)])).is_err());
    }
}

#[test]
fn rejects_unknown_duplicate_and_invalid_deltas() {
    let sk = Skeleton::new(rig(vec![bone("root", None, I)])).unwrap();
    let id = [0., 0., 0., 1., 0., 0., 0.];
    for pose in [
        vec![delta("tail", id)],
        vec![delta("root", id), delta("root", id)],
        vec![delta("root", [0.; 7])],
        vec![delta("root", [f64::INFINITY; 7])],
    ] {
        assert!(sk.forward(&pose).is_err());
    }
}

#[test]
fn overflow_is_an_error_instead_of_null_output() {
    let mut huge = I;
    huge[0] = f64::MAX;
    let sk = Skeleton::new(rig(vec![
        bone("root", None, huge),
        bone("child", Some(0), huge),
    ]))
    .unwrap();
    assert!(sk.forward(&[]).is_err());
}

#[test]
fn rest_hash_is_stable_across_asset_ids_but_sensitive_to_binds() {
    let make = |x: f64, name: &str| {
        let mut rest = I;
        rest[2] = x;
        let mut r = rig(vec![bone("root", None, rest)]);
        r.id = name.into();
        Skeleton::new(r).unwrap()
    };
    assert_eq!(
        make(1., "wolf").rest_hash(),
        make(1., "wolf_lod1").rest_hash()
    );
    assert_eq!(
        make(0., "wolf").rest_hash(),
        make(-0., "wolf_lod1").rest_hash()
    );
    assert_ne!(make(1., "wolf").rest_hash(), make(2., "wolf").rest_hash());
}

fn job() -> serde_json::Value {
    json!({"rig":{"id":"tiny","basis":"right_handed_y_up","units":"studs",
    "joints":[{"name":"base","binding":{"kind":"bone","rest":I}}]},"poses":[[],[{"joint":"base","transform":[1,2,3,2,0,0,0]}]]})
}

#[test]
fn cli_does_not_emit_partial_results_when_a_later_job_fails() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut bad = job();
    bad["rig"]["id"] = json!("wrong");
    bad["poses"][1][0]["joint"] = json!("missing");
    let bytes = serde_json::to_vec(&json!({"version":1,"jobs":[job(),bad]})).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_anim-rig-core"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&bytes).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("wrong pose 1: unknown joint"));
}

#[test]
fn manifest_normalizes_quaternions_and_checks_rest_hash() {
    let mut batch = json!({"version":1,"jobs":[job()]});
    let evaluate = |b| serde_json::from_value::<Batch>(b).unwrap().evaluate();
    let out = evaluate(batch.clone()).unwrap();
    assert_eq!(out.results[0].world[1][0], [1., 2., 3., 1., 0., 0., 0.]);
    batch["jobs"][0]["expected_rest_hash"] = json!(out.results[0].rest_hash);
    assert!(evaluate(batch.clone()).is_ok());
    batch["jobs"][0]["expected_rest_hash"] = json!("wrong");
    assert!(evaluate(batch).is_err());
}

#[test]
fn manifest_rejects_wrong_version_units_basis_and_repeated_jobs() {
    let mut wrong_units = job();
    wrong_units["rig"]["units"] = json!("meters");
    let mut wrong_axes = job();
    wrong_axes["rig"]["basis"] = json!("z_up");
    for b in [
        json!({"version":2,"jobs":[job()]}),
        json!({"version":1,"jobs":[]}),
        json!({"version":1,"jobs":[job(),job()]}),
        json!({"version":1,"jobs":[wrong_axes]}),
        json!({"version":1,"jobs":[wrong_units]}),
    ] {
        assert!(serde_json::from_value::<Batch>(b)
            .unwrap()
            .evaluate()
            .is_err());
    }
}

#[test]
fn schema_rejects_unknown_fields_and_truncated_matrices() {
    let mut b = json!({"version":1,"jobs":[job()]});
    b["jobs"][0]["rig"]["joints"][0]["binding"]["scale"] = json!(2);
    assert!(serde_json::from_value::<Batch>(b).is_err());
    let mut b = json!({"version":1,"jobs":[job()]});
    b["jobs"][0]["rig"]["joints"][0]["binding"]["rest"] = json!([1, 2, 3]);
    assert!(serde_json::from_value::<Batch>(b).is_err());
}
