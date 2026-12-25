//! Two rigid links with a free hip, hinged knee and orientation-preserving tip.
//! Work in the rest skeleton's world coordinates, including for splayed legs.
use glam::{DMat3, DQuat, DVec3};

pub(super) struct TwoLink {
    lengths: [f64; 2],
    pole: DVec3,
    inverse_rest: [DQuat; 2],
    limits: [f64; 2],
}

fn frame(link: DVec3, normal: DVec3) -> DQuat {
    let x = link.normalize();
    DQuat::from_mat3(&DMat3::from_cols(x, normal.cross(x), normal)).normalize()
}

impl TwoLink {
    pub fn prepare(
        links: [DVec3; 2],
        pole: Option<[f64; 3]>,
        limits: [f64; 2],
    ) -> Result<Self, String> {
        let lengths = links.map(DVec3::length);
        if lengths.iter().any(|n| !n.is_finite() || *n <= 1e-6)
            || limits.iter().any(|n| !(0.0..=180.).contains(n))
        {
            return Err("invalid link length or joint limit".into());
        }
        let direction = (links[0] + links[1]).try_normalize().ok_or("folded bind")?;
        let bend = links[0] - direction * links[0].dot(direction);
        let straight = bend.length() < 1e-7 * lengths[0];
        let pole = match pole {
            Some(v) => DVec3::from_array(v).try_normalize().ok_or("invalid pole")?,
            None if straight => return Err("straight bind needs a pole".into()),
            None => bend.normalize(),
        };
        let normal = direction.cross(pole);
        if normal.length() < 1e-6 {
            return Err("pole parallel to leg at rest".into());
        }
        // The original hinge plane comes from the bent rest pose. A fully
        // extended bind has no intrinsic plane, so use the declared pole there.
        let normal = if straight {
            normal
        } else {
            direction.cross(bend)
        }
        .normalize();
        Ok(Self {
            lengths,
            pole,
            limits,
            inverse_rest: links.map(|v| frame(v, normal).conjugate()),
        })
    }

    pub fn solve(&self, target: DVec3) -> Result<[DQuat; 3], String> {
        let [a, b] = self.lengths;
        let d = target.length();
        let eps = (a + b) * 1e-10;
        if !d.is_finite() || d <= eps || d < (a - b).abs() - eps || d > a + b + eps {
            return Err(format!(
                "unreachable foot target: {d:.3} studs from the hip, reach is {:.3} to {:.3}",
                (a - b).abs(),
                a + b
            ));
        }
        let dir = target / d;
        let normal = dir.cross(self.pole);
        if normal.length() < 1e-6 {
            return Err("ambiguous knee pole".into());
        }
        let normal = normal.normalize();
        let along = ((a * a - b * b + d * d) / (2. * d)).clamp(-a, a);
        let height = ((a - along) * (a + along)).max(0.).sqrt();
        let knee = dir * along + normal.cross(dir) * height;
        let hip = frame(knee, normal) * self.inverse_rest[0];
        let shin = frame(target - knee, normal) * self.inverse_rest[1];
        // Remove the parent's rotation before writing a local joint change.
        let deltas = [hip, hip.conjugate() * shin, shin.conjugate()].map(|r| r.normalize());
        if deltas.iter().any(|q| !q.is_finite()) {
            return Err("non-finite IK rotation".into());
        }
        for (q, limit) in deltas.iter().zip(self.limits) {
            if 2. * q.w.abs().min(1.).acos().to_degrees() > limit + 1e-6 {
                return Err(format!("joint limit exceeded: past {limit} degrees"));
            }
        }
        Ok(deltas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splayed_chain_reaches_off_plane_without_twisting_the_foot() {
        let links = [DVec3::new(1., 0.3, 0.), DVec3::new(0.7, -1.2, 0.)];
        let ik = TwoLink::prepare(links, None, [120., 130.]).unwrap();
        for z in [-0.6, 0., 0.6] {
            let goal = DVec3::new(1.65, -0.85, z);
            let [a, b, c] = ik.solve(goal).unwrap();
            assert!((a * links[0] + a * b * links[1]).distance(goal) < 1e-10);
            assert!((a * b * c).w.abs() > 1. - 1e-12);
        }
    }

    #[test]
    fn straight_bind_needs_explicit_bend_side() {
        let links = [-DVec3::Y; 2];
        assert!(TwoLink::prepare(links, None, [180.; 2]).is_err());
        for side in [-1., 1.] {
            let ik = TwoLink::prepare(links, Some([0., 0., side]), [180.; 2]).unwrap();
            let [hip, _, _] = ik.solve(-1.7 * DVec3::Y).unwrap();
            assert!((hip * links[0]).z * side > 0.);
            assert!(ik.solve(DVec3::ZERO).is_err());
            assert!(ik.solve(DVec3::Z).is_err());
            assert!(ik.solve(DVec3::Y * 2.01).is_err());
        }
    }
}
