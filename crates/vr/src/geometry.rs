//! Where overlays go, in the HMD's own space.
//!
//! OpenVR's head space has +X to the right, +Y up and −Z forward, in meters. An
//! overlay is a flat quad that faces +Z, so with no rotation it faces a viewer
//! in front of it looking down −Z.

use crate::ffi::Matrix34;

/// A direction from the head, in degrees: yaw to the right and pitch up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Angles {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

impl Angles {
    pub fn new(yaw_deg: f32, pitch_deg: f32) -> Self {
        Self { yaw_deg, pitch_deg }
    }
}

/// The unit vector of `angles` in head space.
pub fn direction(angles: Angles) -> [f32; 3] {
    let (yaw, pitch) = (angles.yaw_deg.to_radians(), angles.pitch_deg.to_radians());

    [
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        -yaw.cos() * pitch.cos(),
    ]
}

/// The point `distance` meters from the head origin along `angles`.
pub fn point(angles: Angles, distance: f32) -> [f32; 3] {
    direction(angles).map(|value| value * distance)
}

/// The overlay transform that puts its middle `distance` meters away along
/// `angles`, facing back at the head and kept level with it.
///
/// The rotation is a pitch about X and then a yaw about Y. The yaw turns the
/// opposite way to its angle, because a right-handed turn about +Y moves −Z
/// toward −X.
pub fn placement(angles: Angles, distance: f32) -> Matrix34 {
    let (yaw, pitch) = (angles.yaw_deg.to_radians(), angles.pitch_deg.to_radians());
    let (sy, cy) = (-yaw).sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let [x, y, z] = point(angles, distance);

    // R = Ry(−yaw) · Rx(pitch), written out.
    Matrix34 {
        m: [
            [cy, sy * sp, sy * cp, x],
            [0.0, cp, -sp, y],
            [-sy, cy * sp, cy * cp, z],
        ],
    }
}

/// [`placement`], with the overlay also turned `roll_deg` counterclockwise (as the
/// head sees it) about its own middle.
pub fn placement_rolled(angles: Angles, distance: f32, roll_deg: f32) -> Matrix34 {
    let mut matrix = placement(angles, distance);
    let (s, c) = roll_deg.to_radians().sin_cos();

    // Rz(roll) on the right turns the overlay's X and Y axes within its plane.
    for row in &mut matrix.m {
        let (x, y) = (row[0], row[1]);

        row[0] = c * x + s * y;
        row[1] = -s * x + c * y;
    }

    matrix
}

/// The width in meters that `distance` meters away spans `angle_deg`.
pub fn width_for(angle_deg: f32, distance: f32) -> f32 {
    2.0 * distance * (angle_deg.to_radians() / 2.0).tan()
}

/// The translation part of a transform: where an eye sits in head space.
pub fn position(matrix: &Matrix34) -> [f32; 3] {
    [matrix.m[0][3], matrix.m[1][3], matrix.m[2][3]]
}

/// The direction from `eye` to `target`, both in head space, as angles.
///
/// An eye a few centimeters off the head origin sees a near target at a
/// slightly different angle than the head does; this is that angle.
pub fn angles_from(eye: [f32; 3], target: [f32; 3]) -> Angles {
    let [dx, dy, dz] = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
    let level = dx.hypot(dz);

    Angles {
        yaw_deg: dx.atan2(-dz).to_degrees(),
        pitch_deg: dy.atan2(level).to_degrees(),
    }
}

/// Where the head sees what `eye` looks at under `angles`, `distance` meters from
/// the eye: the reverse of [`angles_from`] for a point that far away.
pub fn seen_from(eye: [f32; 3], angles: Angles, distance: f32) -> Angles {
    let along = point(angles, distance);

    angles_from([0.0; 3], [0, 1, 2].map(|k| eye[k] + along[k]))
}
