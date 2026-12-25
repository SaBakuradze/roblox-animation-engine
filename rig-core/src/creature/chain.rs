//! Planar two-link inverse kinematics in the bind's world axes.
use glam::DVec3;
use serde::Deserialize;
use std::f64::consts::PI;

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    /// Normal to the plane. The pole points towards the desired elbow side.
    pub axis: [f64; 3],
    pub pole: [f64; 3],
    pub lengths: [f64; 2],
    /// Inclusive limits for the two local rotations relative to bind.
    pub limits_deg: [[f64; 2]; 2],
}

#[derive(Debug)]
pub struct Angles {
    pub axis: DVec3,
    pub upper: f64,
    pub lower: f64,
}

pub(super) struct Prepared {
    axis: DVec3,
    pole: DVec3,
    rest: [DVec3; 2],
    lengths: [f64; 2],
    limits_deg: [[f64; 2]; 2],
}

impl Chain {
    /// Rest vectors and target are in studs. The target is relative to the chain root.
    /// Fail explicitly for unreachable targets, never silently stretch a segment.
    pub fn solve(&self, rest: [DVec3; 2], target: DVec3) -> Result<Angles, String> {
        self.prepare(rest)?.solve(target)
    }
    pub(super) fn prepare(&self, rest: [DVec3; 2]) -> Result<Prepared, String> {
        let axis = DVec3::from_array(self.axis)
            .try_normalize()
            .ok_or("invalid axis")?;
        let pole = DVec3::from_array(self.pole)
            .try_normalize()
            .ok_or("invalid pole")?;
        let plane = |v: DVec3| v - axis * axis.dot(v);
        for (v, len) in rest.into_iter().zip(self.lengths) {
            if !v.is_finite()
                || !len.is_finite()
                || len <= 1e-6
                || (v.length() - len).abs() > 1e-5 * len
                || axis.dot(v).abs() > 1e-5 * len
            {
                return Err("invalid segment length or non-planar bind".into());
            }
        }
        if plane(pole).length() < 1e-8 {
            return Err("pole does not determine a bend side".into());
        }
        Ok(Prepared {
            axis,
            pole,
            rest: rest.map(plane),
            lengths: self.lengths,
            limits_deg: self.limits_deg,
        })
    }
}

impl Prepared {
    pub(super) fn solve(&self, target: DVec3) -> Result<Angles, String> {
        let [a, b] = self.lengths;
        let axis = self.axis;
        if !target.is_finite() || axis.dot(target).abs() > 1e-5 {
            return Err("invalid or out-of-plane target".into());
        }
        let goal = target - axis * axis.dot(target);
        let d = goal.length();
        if !d.is_finite() || d < 1e-9 || d < (a - b).abs() - 1e-9 || d > a + b + 1e-9 {
            return Err("unreachable or indeterminate target".into());
        }
        let direction = goal / d;
        let side = axis.cross(direction);
        let sign = side.dot(self.pole);
        let straight = (d - (a + b)).abs() <= 1e-12 * (a + b);
        if !straight && sign.abs() < 1e-8 {
            return Err("pole does not determine a bend side".into());
        }
        let along = ((d * d + a * a - b * b) / (2. * d)).clamp(-a, a);
        let height = if straight {
            0.
        } else {
            (a * a - along * along).max(0.).sqrt()
        };
        let elbow = direction * along + side * (sign.signum() * height);
        let angle = |from: DVec3, to: DVec3| axis.dot(from.cross(to)).atan2(from.dot(to));
        let upper = angle(self.rest[0], elbow);
        let total = angle(self.rest[1], goal - elbow);
        let lower = (total - upper + PI).rem_euclid(2. * PI) - PI;
        for (x, [min, max]) in [upper, lower].into_iter().zip(self.limits_deg) {
            if !x.is_finite()
                || !min.is_finite()
                || !max.is_finite()
                || min > max
                || x.to_degrees() < min - 1e-8
                || x.to_degrees() > max + 1e-8
            {
                return Err("invalid or exceeded joint limits".into());
            }
        }
        Ok(Angles { axis, upper, lower })
    }
}
