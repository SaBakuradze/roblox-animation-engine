use anim_rig_core::{clip::Clip, h5::Packet, r6};
use serde_json::{json, Value};
use std::process::Command;
const STRIDE: &str = include_str!("../examples/stride.json");
const STRIKE: &str = include_str!("../examples/strike.json");

fn clip(source: &str) -> Clip {
    serde_json::from_str(source).unwrap()
}

#[test]
fn r6_matches_measured_motor_bases_and_leg_dimensions() {
    let capture: Value = serde_json::from_str(include_str!("fixtures/r6_studio.json")).unwrap();
    let rig: Value = serde_json::from_str(include_str!("../rig/r6.json")).unwrap();
    let parts = rig["joints"].as_array().unwrap();
    assert_eq!(parts.len(), 7);
    assert_eq!(parts[0]["name"], "HumanoidRootPart");
    for motor in capture["joints"].as_object().unwrap().values() {
        let child = parts.iter().find(|p| p["name"] == motor["child"]).unwrap();
        assert_eq!(
            parts[child["parent"].as_u64().unwrap() as usize]["name"],
            motor["parent"]
        );
        for k in ["c0", "c1"] {
            assert_eq!(child["binding"][k], motor[k])
        }
    }
    for leg in ["Left Leg", "Right Leg"] {
        assert_eq!(capture["parts"][leg], json!([1, 2, 1]));
    }
}

#[test]
fn looping_stride_hits_the_ground_and_closes() {
    let (xml, p) = r6::export(&clip(STRIDE)).unwrap();
    assert_eq!(p.samples.len(), 49);
    assert_eq!(p.samples[0].world, p.samples[48].world);
    assert_eq!(xml.matches("class=\"Keyframe\"").count(), 25);
    assert_eq!(xml.matches("class=\"Pose\"").count(), 175);
    assert_eq!(xml.matches("class=\"KeyframeMarker\"").count(), 2);
    for s in p.samples.iter().step_by(2) {
        let [l, r] = s.leg_floor_y;
        assert!((l.min(r) + 3.).abs() < 1e-7);
    }
}

#[test]
fn one_shot_preserves_last_key_and_asymmetry() {
    let (xml, p) = r6::export(&clip(STRIKE)).unwrap();
    assert_eq!(p.samples.len(), 33);
    assert_ne!(p.samples[0].world, p.samples[32].world);
    assert_ne!(p.samples[14].world[3][3..], p.samples[14].world[4][3..]);
    assert!(xml.contains("<bool name=\"Loop\">false</bool>"));
    assert!(xml.contains("<token name=\"Priority\">2</token>"));
}

#[test]
fn neutral_is_identity_for_omitted_tracks() {
    let mut c = clip(STRIKE);
    c.tracks.clear();
    let (_, p) = r6::export(&c).unwrap();
    for s in p.samples {
        assert_eq!(s.leg_floor_y, [-3., -3.]);
        assert_eq!(s.world[0], [0., 0., 0., 1., 0., 0., 0.]);
    }
}

#[test]
fn studio_float_overflow_fails_before_export() {
    let mut c = clip(STRIKE);
    c.tracks[0].keys[0].1[0] = 1e100;
    assert!(r6::export(&c).is_err());
}

#[test]
fn sparse_quaternion_keys_take_short_arc_and_hold_last() {
    let mut c = clip(STRIKE);
    c.tracks.truncate(1);
    c.tracks[0].keys = vec![
        (0, [0., 0., 0., 1., 0., 0., 0.]),
        (2, [2., 0., 0., -1., 0., -1., 0.]),
    ];
    let (_, p) = r6::export(&c).unwrap();
    let mid = p.samples[2].world[1];
    assert!((mid[0].abs() - 1.).abs() < 1e-12);
    assert!((mid[3].abs() - (std::f64::consts::PI / 8.).cos()).abs() < 1e-12);
    assert_eq!(p.samples[4].world, p.samples[32].world);
}

#[test]
fn rejects_mismatches_and_bad_key_times() {
    let bad: Vec<fn(&mut Clip)> = vec![
        |c| c.rig_hash.clear(),
        |c| c.version = 2,
        |c| c.fps = 0,
        |c| c.intervals = 0,
        |c| c.root_motion = "travel".into(),
        |c| c.tracks[0].joint = "HumanoidRootPart".into(),
        |c| c.tracks[0].joint = "RightHand".into(),
        |c| c.tracks[0].joint = "Head".into(),
        |c| c.tracks[0].keys.clear(),
        |c| c.tracks[0].keys[0].0 = 1,
        |c| c.tracks[0].keys[1].0 = 0,
        |c| c.tracks[0].keys[1].0 = 500,
        |c| c.tracks[0].keys[0].1 = [0.; 7],
        |c| c.markers[0].frame = 99,
        |c| c.looped = true,
        |c| c.name = "bad\0text".into(),
    ];
    for (i, mutate) in bad.into_iter().enumerate() {
        let mut c = clip(STRIKE);
        mutate(&mut c);
        assert!(r6::export(&c).is_err(), "accepted bad case {i}");
    }
}

#[test]
fn preserves_multiple_markers_and_xml_text() {
    let mut c = clip(STRIKE);
    c.name = "A & B".into();
    c.markers
        .push(serde_json::from_value(json!({"frame":7,"name":"<FX>","value":"1 & 2"})).unwrap());
    let (xml, _) = r6::export(&c).unwrap();
    for s in ["A &amp; B", "&lt;FX&gt;", "1 &amp; 2"] {
        assert!(xml.contains(s))
    }
    assert_eq!(xml.matches("class=\"KeyframeMarker\"").count(), 2);
}

fn packet() -> Packet {
    serde_json::from_value(json!({
        "bones":[["root",0,[0,-1,0,3,1,0,0,4,0,0,1,5]]],
        "clips":{"once":[[[0,0,0,1,0,0,0]],[[2,0,0,1,0,0,0]]]}
    }))
    .unwrap()
}

#[test]
fn h5_handles_interleaved_bind_translation_and_one_shots() {
    let replay = packet().replay().unwrap();
    let frames = &replay.clips["once"];
    assert_eq!(frames[0][0][..3], [3., 4., 5.]);
    assert_eq!(frames[1][0][..3], [3., 6., 5.]);
}

#[test]
fn h5_rejects_invalid_packet_and_skeleton() {
    let bad: Vec<fn(&mut Packet)> = vec![
        |p| p.fps = Some(0),
        |p| p.version = Some(2),
        |p| p.bones[0].1 = 1,
        |p| p.expected_rest_hash = Some("stale".into()),
        |p| p.clips.clear(),
        |p| p.clips.get_mut("once").unwrap()[0].clear(),
        |p| p.clips.get_mut("once").unwrap()[0][0] = [0.; 7],
    ];
    for mutate in bad {
        let mut p = packet();
        mutate(&mut p);
        assert!(p.replay().is_err());
    }
}

#[test]
fn cli_refuses_existing_destinations_and_cross_rig_modes() {
    for mode in ["r6", "h5"] {
        let out = Command::new(env!("CARGO_BIN_EXE_anim-rig-core"))
            .args(["bake", "--rig", mode, "examples/stride.json", "."])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
}
