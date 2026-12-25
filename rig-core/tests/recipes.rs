use anim_rig_core::creature::{batch::Input, MotionRecipe};
use glam::{DQuat, DVec3};
use serde_json::{json, Value};

const DRIFT: &str = include_str!("../examples/drifter.json");
const TRIPOD: &str = include_str!("../examples/tripod.json");

fn example() -> Value {
    serde_json::from_str(DRIFT).unwrap()
}
fn recipe(value: Value) -> MotionRecipe {
    serde_json::from_value(value).unwrap()
}
fn rot(v: &[f64; 7]) -> DQuat {
    DQuat::from_xyzw(v[4], v[5], v[6], v[3])
}
fn pos(v: &[f64; 7]) -> DVec3 {
    DVec3::new(v[0], v[1], v[2])
}

#[test]
fn strict_schema_and_prompt_example() {
    let prompt = include_str!("../../MOTION_RECIPE_PROMPT.md");
    let sample = prompt
        .split("```json")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let from_prompt: MotionRecipe = serde_json::from_str(sample).unwrap();
    assert_eq!(serde_json::from_str::<Value>(sample).unwrap(), example());
    assert_eq!(from_prompt.bake().unwrap().clips["Drift"].len(), 61);
    for (key, bad) in [
        ("solver", json!("guess")),
        ("cycles", json!(1.2)),
        ("axis", json!([1, 2])),
        ("phasee", json!(0.2)),
    ] {
        let mut v = example();
        v["clips"]["Drift"]["blocks"][0][key] = bad;
        assert!(serde_json::from_value::<MotionRecipe>(v).is_err());
    }
    let mut v = example();
    v["extra"] = json!(true);
    assert!(serde_json::from_value::<MotionRecipe>(v).is_err());
    let mut v = example();
    v["clips"]["Drift"]["blocks"][2]["shape"] = json!("bite");
    assert!(serde_json::from_value::<MotionRecipe>(v).is_err());
}

#[test]
fn hovering_core_layers_amplitude_speed_bias_and_phase() {
    let mut v = example();
    v["clips"]["Drift"]["blocks"].as_array_mut().unwrap().push(
        json!({"solver":"core","bone":"Bell","axis":[3,0,0],"amplitude":0.25,"bias":0.1,"phase":0.25}));
    let p = recipe(v).bake().unwrap();
    let f = &p.clips["Drift"];
    assert_eq!(f.first(), f.last());
    for (k, row) in f.iter().enumerate() {
        let t = k as f64 / 60. * std::f64::consts::TAU;
        assert!((row[0][0] - (0.1 - 0.25 * t.cos())).abs() < 1e-10);
        assert!((row[0][1] - 0.18 * (2. * t).sin()).abs() < 1e-10);
    }
}

#[test]
fn wave_delays_each_tentacle_link_and_limits_rotation() {
    let mut v = example();
    v["clips"]["Drift"]["blocks"][1]["limits_deg"] = json!([-12, 12]);
    let p = recipe(v).bake().unwrap();
    for (k, row) in p.clips["Drift"].iter().enumerate() {
        for j in 0..3 {
            let phase = (k as f64 / 60. - j as f64 * 0.125) * std::f64::consts::TAU;
            let expected = (16. * phase.sin()).clamp(-12., 12.);
            let q = rot(&row[j + 1]);
            assert!((q.to_scaled_axis().z.to_degrees() - expected).abs() < 1e-8);
        }
    }
}

#[test]
fn hinge_snap_peaks_once_and_clamps() {
    let p = recipe(example()).bake().unwrap();
    let f = &p.clips["Drift"];
    let angle = |i: usize| rot(&f[i][4]).to_scaled_axis().x.to_degrees();
    assert!((angle(15) - 25.).abs() < 1e-8);
    assert!(angle(5) < 0.2);
    assert!((30..=60).all(|k| angle(k).abs() < 1e-9));
}

#[test]
fn fallback_moves_free_branches_and_can_be_disabled() {
    let mut v = example();
    let a = recipe(v.clone()).bake().unwrap();
    let f = &a.clips["Drift"];
    let angle = rot(&f[15][5]).angle_between(DQuat::IDENTITY).to_degrees();
    assert!((angle - 0.7).abs() < 1e-8);
    v["clips"]["Drift"]["fallback_deg"] = json!(0);
    let b = recipe(v.clone()).bake().unwrap();
    for (k, row) in b.clips["Drift"].iter().enumerate() {
        assert_eq!(rot(&row[5]), DQuat::IDENTITY);
        assert_eq!(row[..5], f[k][..5]);
    }
    v["clips"]["Drift"] = json!({"frames":32,"blocks":[]});
    let p = recipe(v).bake().unwrap();
    for j in 0..p.bones.len() {
        assert!(p.clips["Drift"]
            .iter()
            .any(|r| rot(&r[j]).w.abs() < 0.999999999));
    }
}

#[test]
fn three_legs_compensate_rotating_and_translating_ancestors() {
    let recipe: MotionRecipe = serde_json::from_str(TRIPOD).unwrap();
    let result = recipe.bake().unwrap().replay().unwrap();
    let mut stance = [0; 3];
    for (k, row) in result.clips["March"].iter().enumerate() {
        let mut grounded = 0;
        for (leg, (j, x, z)) in [(4, 0., 0.6), (7, -0.52, -0.3), (10, 0.52, -0.3)]
            .into_iter()
            .enumerate()
        {
            let u = (k as f64 / 60. - leg as f64 / 3.).rem_euclid(1.);
            assert!(rot(&row[j]).w.abs() > 1. - 1e-10);
            if u <= 0.7 {
                let expected = DVec3::new(x, 0., z + 0.9 * (0.35 - u));
                assert!(pos(&row[j]).distance(expected) < 1e-8);
                stance[leg] += 1;
                grounded += 1;
            }
        }
        assert!(grounded >= 2);
    }
    assert!(stance.iter().all(|n| *n >= 42));
}

#[test]
fn preset_expansion_rebakes_identical_channels_for_all_five_templates() {
    for (src, name) in [
        (include_str!("../examples/biped.json"), "Walk"),
        (include_str!("../examples/quadruped.json"), "Walk"),
        (include_str!("../examples/multi_legged.json"), "Walk"),
        (include_str!("../examples/flyer.json"), "Fly"),
        (include_str!("../examples/serpentine.json"), "Slither"),
    ] {
        let encoded = serde_json::from_str::<Input>(src)
            .unwrap()
            .encode()
            .unwrap();
        let r: MotionRecipe = serde_json::from_slice(encoded.recipe.as_ref().unwrap()).unwrap();
        assert_eq!(r.clips.len(), 2);
        let p = r.bake().unwrap();
        let f = &p.clips[name];
        assert_eq!(f.first(), f.last());
        assert_ne!(f[0], f[f.len() / 4]);
        if name == "Fly" {
            let row = &f[6];
            assert!((rot(&row[1]).to_scaled_axis().z.to_degrees() - 42.).abs() < 1e-9);
            assert!((rot(&row[1]) * rot(&row[3])).w.abs() > 1. - 1e-10);
        }
        assert_eq!(serde_json::to_vec(&p).unwrap(), encoded.channels);
        assert_eq!(
            serde_json::to_vec(&p.replay().unwrap()).unwrap(),
            encoded.world
        );
    }
}

#[test]
fn malformed_recipes_do_not_bake() {
    for (path, value) in [
        ("/version", json!(2)),
        ("/fps", json!(0)),
        ("/clips/Drift/frames", json!(3)),
        ("/clips/Drift/blocks/1/chain", json!(["A", "C"])),
        ("/clips/Drift/blocks/0/axis", json!([0, 0, 0])),
        ("/clips/Drift/blocks/1/lag", json!(-0.1)),
        ("/clips/Drift/blocks/2/limits_deg", json!([40, 10])),
        ("/clips/Drift/blocks/2/bone", json!("C")),
        ("/clips/Drift/blocks/0/cycles", json!(16)),
        ("/clips/Drift/blocks/0/bone", json!("unknown")),
    ] {
        let mut v = example();
        *v.pointer_mut(path).unwrap() = value;
        assert!(recipe(v).bake().is_err(), "accepted {path}");
    }
}

fn attack(blocks: Value) -> Value {
    let mut v = example();
    v["clips"] = json!({"Hit": {"frames": 20, "loop": false, "fallback_deg": 0, "blocks": blocks}});
    v
}

#[test]
fn one_shot_keys_hit_their_poses_and_keep_the_last_one() {
    let keys = json!([{"frame":0}, {"frame":10,"rot":[-30,0,0],"ease":"in"},
        {"frame":14,"rot":[60,0,0],"move":[0,0,0.5]}]);
    let block = json!({"solver":"keys","bone":"Beak","keys":keys});
    let p = recipe(attack(json!([block]))).bake().unwrap();
    let f = &p.clips["Hit"];
    let angle = |i: usize| rot(&f[i][4]).to_scaled_axis().x.to_degrees();
    assert_eq!(f.len(), 21);
    for (frame, expected) in [
        (0, 0.),
        (5, -15.),
        (10, -30.),
        (12, -7.5),
        (14, 60.),
        (20, 60.),
    ] {
        assert!((angle(frame) - expected).abs() < 1e-9, "frame {frame}");
    }
    assert!((f[20][4][2] - 0.5).abs() < 1e-12);

    // The same open-ended motion must be refused as a loop.
    let mut v = attack(json!([block]));
    v["clips"]["Hit"]["loop"] = json!(true);
    assert!(recipe(v).bake().err().unwrap().contains("loop"));
}

#[test]
fn keys_add_to_a_hinge_and_bad_keys_are_refused() {
    let hinge = json!({"solver":"hinge","bone":"Beak","axis":[1,0,0],"amplitude_deg":0,
        "bias_deg":20,"limits_deg":[-90,90]});
    let with = |keys: Value| {
        recipe(attack(
            json!([hinge, {"solver":"keys","bone":"Beak","keys":keys}]),
        ))
        .bake()
    };
    let p = with(json!([{"frame":0,"rot":[10,0,0]}])).unwrap();
    let q = rot(&p.clips["Hit"][7][4]);
    assert!((q.to_scaled_axis().x.to_degrees() - 30.).abs() < 1e-9);
    for bad in [
        json!([]),
        json!([{"frame":1}]),
        json!([{"frame":0},{"frame":21}]),
        json!([{"frame":0},{"frame":5},{"frame":5}]),
        json!([{"frame":0},{"frame":5,"rot":[0,200,0]}]),
    ] {
        assert!(with(bad.clone()).is_err(), "accepted {bad}");
    }
}

/// Hip, knee, a rigid extra link, ankle and foot, with every bind rotated.
fn long_leg(blocks: Value) -> Value {
    let bone = |name: &str, parent: usize, p: [f64; 3]| {
        // 90 degrees about Y: x -> -z, z -> x.
        json!([name, parent, [0, 0, 1, p[0], 0, 1, 0, p[1], -1, 0, 0, p[2]]])
    };
    json!({"version":1,"fps":30,"bones":[
        bone("Body",0,[0.,3.,0.]), bone("Hip",1,[0.5,3.,0.]), bone("Hinge",2,[1.1,3.5,0.]),
        bone("Knee",3,[1.7, 4., 0.]), bone("Shin",4,[1.6, 2., 0.]), bone("Foot",5,[1.6, 1., 0.])],
      "clips":{"Hit":{"frames":20,"loop":false,"fallback_deg":0,"blocks":blocks}}})
}

#[test]
fn reach_moves_and_turns_a_foot_through_extra_links_under_a_moving_body() {
    let leg = json!({"upper":"Hip","lower":"Knee","foot":"Foot"});
    let body = json!({"solver":"keys","bone":"Body","keys":[{"frame":0},
        {"frame":10,"rot":[8,12,-5],"move":[0.1,-0.4,0.2]}]});
    let reach = json!({"solver":"reach","leg":leg,"keys":[{"frame":0},
        {"frame":10,"move":[0.2,0.5,0.6],"rot":[30,0,0]},{"frame":20}]});
    let p = recipe(long_leg(json!([body, reach]))).bake().unwrap();
    let w = p.replay().unwrap();
    let f = &w.clips["Hit"];
    let bind = rot(&f[0][5]);
    assert!(pos(&f[10][5]).distance(DVec3::new(1.8, 1.5, 0.6)) < 1e-8);
    let turn = rot(&f[10][5]) * bind.conjugate();
    assert!(
        turn.to_scaled_axis()
            .distance(DVec3::X * 30f64.to_radians())
            < 1e-8
    );
    assert!(pos(&f[20][5]).distance(DVec3::new(1.6, 1., 0.)) < 1e-8);
    assert!(pos(&f[10][0]).distance(DVec3::new(0.1, 2.6, 0.2)) < 1e-12);

    let far = json!({"solver":"reach","leg":leg,"keys":[{"frame":0,"move":[9,0,0]}]});
    let err = recipe(long_leg(json!([far]))).bake().err().unwrap();
    assert!(err.contains("reach is"), "{err}");
    // A rigid middle link belongs to the leg; a reversed leg is not a chain.
    let hinge = json!({"solver":"keys","bone":"Hinge","keys":[{"frame":0}]});
    assert!(recipe(long_leg(json!([reach, hinge]))).bake().is_err());
    let reversed = json!({"upper":"Knee","lower":"Hip","foot":"Foot"});
    let block = json!({"solver":"reach","leg":reversed,"keys":[{"frame":0}]});
    assert!(recipe(long_leg(json!([block]))).bake().is_err());
}

#[test]
fn attack_example_plants_feet_and_returns_to_rest() {
    let w = serde_json::from_str::<MotionRecipe>(include_str!("../examples/slam.json"))
        .unwrap()
        .bake()
        .unwrap()
        .replay()
        .unwrap();
    let at = |n: &str| w.joints.iter().position(|j| j == n).unwrap();
    let (foot, trunk, f) = (at("RearL_tip"), at("Trunk"), &w.clips["Slam"]);
    for row in f {
        assert!(pos(&row[foot]).distance(pos(&f[0][foot])) < 1e-6, "foot slid");
    }
    assert!(f.iter().any(|r| pos(&r[trunk]).distance(pos(&f[0][trunk])) > 0.3));
    assert!(pos(&f[f.len() - 1][trunk]).distance(pos(&f[0][trunk])) < 1e-9);
}

#[test]
fn studio_file_has_every_clip_frame_and_joint_and_marks_one_shots() {
    let mut p = serde_json::from_str::<MotionRecipe>(include_str!("../examples/slam.json"))
        .unwrap()
        .bake()
        .unwrap();
    let xml = p.rbxmx(&["Slam".into()]).unwrap();
    assert_eq!(xml.matches("class=\"Keyframe\"").count(), 37);
    assert_eq!(xml.matches("class=\"Pose\"").count(), 37 * p.bones.len());
    assert!(xml.contains("<bool name=\"Loop\">false</bool><token name=\"Priority\">2</token>"));
    assert!(p.rbxmx(&[]).unwrap().contains("<bool name=\"Loop\">true</bool>"));
    p.clips.get_mut("Slam").unwrap()[3].pop();
    assert!(p.rbxmx(&[]).is_err());
}
