use glam::{DMat3, DQuat, DVec3};

/// A rigid transform in studs. Rotation acts first.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub translation: DVec3,
    pub rotation: DQuat,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: DVec3::ZERO,
        rotation: DQuat::IDENTITY,
    };

    // CFrame:GetComponents order, NOT a flattened 3x4 affine matrix.
    pub(crate) fn from_bind(m: &[f64; 12]) -> Result<Self, String> {
        let [x, y, z, xx, xy, xz, yx, yy, yz, zx, zy, zz] = *m;
        let r = DMat3::from_cols(
            DVec3::new(xx, yx, zx),
            DVec3::new(xy, yy, zy),
            DVec3::new(xz, yz, zz),
        );
        // Allow rounded exporter values, never silently strip scale, shear or reflection.
        if !m.iter().all(|n| n.is_finite())
            || !(r.transpose() * r).abs_diff_eq(DMat3::IDENTITY, 1e-5)
            || (r.determinant() - 1.).abs() > 1e-5
        {
            return Err("expected a finite, right-handed rigid bind".into());
        }
        Ok(Self {
            translation: DVec3::new(x, y, z),
            rotation: DQuat::from_mat3(&r).normalize(),
        })
    }

    pub(crate) fn from_delta(values: [f64; 7]) -> Result<Self, String> {
        let [x, y, z, w, i, j, k] = values;
        let q = DQuat::from_xyzw(i, j, k, w);
        let len = q.length();
        if !values.iter().all(|v| v.is_finite()) || !len.is_finite() || len < 1e-12 {
            return Err("invalid translation or quaternion".into());
        }
        Ok(Self {
            translation: DVec3::new(x, y, z),
            rotation: q / len,
        })
    }

    pub(crate) fn inverse(self) -> Self {
        let rotation = self.rotation.conjugate();
        Self {
            rotation,
            translation: rotation * -self.translation,
        }
    }

    pub(crate) fn compose(self, other: Self) -> Self {
        Self {
            rotation: (self.rotation * other.rotation).normalize(),
            translation: self.translation + self.rotation * other.translation,
        }
    }

    pub(crate) fn as_array(self) -> [f64; 7] {
        let [x, y, z] = self.translation.to_array();
        let [i, j, k, w] = self.rotation.to_array();
        [x, y, z, w, i, j, k]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_cancels_rotation_and_translation_in_either_order() {
        let t = Transform::from_delta([1., -2., 3., 0.5, -0.5, 0.5, 0.5]).unwrap();
        for result in [t.compose(t.inverse()), t.inverse().compose(t)] {
            assert!(result.translation.length() < 1e-12);
            assert!(result.rotation.abs_diff_eq(DQuat::IDENTITY, 1e-12));
        }
    }

    #[test]
    fn quaternion_sign_does_not_change_a_rotated_offset() {
        let a = Transform::from_delta([0., 0., 0., 1., 2., 3., 4.]).unwrap();
        let b = Transform::from_delta([0., 0., 0., -1., -2., -3., -4.]).unwrap();
        assert_eq!(a.rotation * DVec3::X, b.rotation * DVec3::X);
    }
}
