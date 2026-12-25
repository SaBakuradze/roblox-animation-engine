//! Gait checks shared by the test files.
use anim_rig_core::creature::locomotion::Profile;
use glam::{DQuat, DVec3};

pub fn parse(s: &str) -> Profile {
    serde_json::from_str(s).unwrap()
}
pub fn position(v: &[f64; 7]) -> DVec3 {
    DVec3::new(v[0], v[1], v[2])
}
pub fn rotation(v: &[f64; 7]) -> DQuat {
    DQuat::from_xyzw(v[4], v[5], v[6], v[3])
}

// Independent FK through the H5 consumer. During stance, the foot's position
// plus character travel must remain constant. Check every key, including wrap.
pub fn check(profile: Profile, phases: &[f64]) {
    let names: Vec<_> = profile.legs.iter().map(|leg| leg.foot.clone()).collect();
    let body = profile.body.clone();
    let (packet, gait) = profile.generate().unwrap();
    let gait = gait.unwrap();
    assert_eq!(gait.contacts.len(), phases.len());
    let bones = packet.bones.clone();
    assert_eq!(packet.fps, Some(30));
    assert!((gait.speed * gait.walk_frames as f64 / 30. - gait.stride).abs() < 1e-10);
    for (name, frames) in &packet.clips {
        assert_eq!(
            frames.len(),
            if name == "Walk" {
                gait.walk_frames + 1
            } else {
                91
            }
        );
        assert_eq!(frames.first(), frames.last());
        for pair in frames.windows(2) {
            assert_eq!(pair[0].len(), bones.len());
            for (a, b) in pair[0].iter().zip(&pair[1]) {
                assert!(a.iter().all(|x| x.is_finite()));
                assert!((rotation(a).length() - 1.).abs() < 1e-10);
                assert!(
                    rotation(a).dot(rotation(b)) > 0.,
                    "quaternion flip in {name}"
                );
            }
        }
    }
    let result = packet.replay().unwrap();
    let index = |s: &str| result.joints.iter().position(|x| x == s).unwrap();
    for (clip, frames) in &result.clips {
        let walk = clip == "Walk";
        assert!(frames.iter().any(|f| position(&f[index(&body)])
            .distance(position(&frames[0][index(&body)]))
            > 0.001));
        let mut supports = vec![0; frames.len()];
        for (foot, &phase) in names.iter().zip(phases) {
            assert_eq!(gait.contacts[foot], phase);
            let j = index(foot);
            let m = bones[j].2;
            let bind = DVec3::new(m[3], m[7], m[11]);
            let mut high: f64 = 0.;
            for (k, row) in frames.iter().enumerate() {
                let delta = position(&row[j]) - bind;
                let u = (k as f64 / (frames.len() - 1) as f64 - phase).rem_euclid(1.);
                let q = rotation(&row[j]);
                for (axis, col) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().zip(0..3) {
                    let v = DVec3::new(m[col], m[col + 4], m[col + 8]);
                    assert!((q * axis).distance(v) < 1e-5, "tilted {foot}");
                }
                assert!(delta.y >= -1e-5, "{foot} penetrates floor");
                if !walk || u <= gait.duty + 1e-10 {
                    let travel = if walk {
                        gait.stride * (u - gait.duty / 2.)
                    } else {
                        0.
                    };
                    assert!(
                        (delta + DVec3::Z * travel).length() < 1e-5,
                        "{foot} slips at {k} in {clip}"
                    );
                    supports[k] += 1;
                }
                high = high.max(delta.y);
            }
            if walk {
                assert!(high > 0.9 * gait.lift && high <= gait.lift + 1e-5);
            }
        }
        assert!(supports.iter().all(|n| *n >= names.len() / 2));
    }
}
