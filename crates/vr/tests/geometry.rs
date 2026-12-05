//! Overlay placement and per-eye angles, without SteamVR.

use vr::geometry::{
    angles_from, direction, placement, placement_rolled, point, seen_from, width_for,
};
use vr::{Angles, Image, image};

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// Rotation columns of a placement, as vectors.
fn column(matrix: &vr::Matrix34, k: usize) -> [f32; 3] {
    [matrix.m[0][k], matrix.m[1][k], matrix.m[2][k]]
}

#[test]
fn straight_ahead_is_minus_z() {
    // Property: no yaw and no pitch is forward, OpenVR's −Z.
    assert!(close(direction(Angles::new(0.0, 0.0)), [0.0, 0.0, -1.0]));
}

#[test]
fn yaw_turns_right_and_pitch_turns_up() {
    // Property: positive yaw moves toward +X and positive pitch toward +Y.
    assert!(close(direction(Angles::new(90.0, 0.0)), [1.0, 0.0, 0.0]));
    assert!(close(direction(Angles::new(0.0, 90.0)), [0.0, 1.0, 0.0]));

    let [x, y, z] = direction(Angles::new(20.0, 10.0));
    assert!(x > 0.0 && y > 0.0 && z < 0.0);
}

#[test]
fn a_placed_overlay_faces_the_head() {
    // Property: the overlay sits on the ray at the given distance, its face
    // (+Z) points back at the head, and its X axis stays level.
    for at in [
        Angles::new(0.0, 0.0),
        Angles::new(25.0, -18.0),
        Angles::new(-30.0, 15.0),
    ] {
        let matrix = placement(at, 2.0);
        let position = [matrix.m[0][3], matrix.m[1][3], matrix.m[2][3]];
        let facing = column(&matrix, 2);
        let toward_head = direction(at).map(|value| -value);

        assert!(close(position, point(at, 2.0)), "{at:?}");
        assert!(close(facing, toward_head), "{at:?}");
        assert!(column(&matrix, 0)[1].abs() < 1e-6, "{at:?}");
    }
}

#[test]
fn a_placement_is_a_rotation() {
    // Property: the rotation part is orthonormal, so the image isn't skewed.
    let matrix = placement(Angles::new(17.0, -23.0), 2.0);

    for i in 0..3 {
        for j in 0..3 {
            let dot: f32 = (0..3)
                .map(|k| column(&matrix, i)[k] * column(&matrix, j)[k])
                .sum();
            let expected = if i == j { 1.0 } else { 0.0 };

            assert!((dot - expected).abs() < 1e-5, "{i} {j} {dot}");
        }
    }
}

#[test]
fn width_spans_the_angle() {
    // Property: a width at a distance spans the angle it was made for.
    let width = width_for(2.0, 2.0);
    let angle = 2.0 * (width / 2.0 / 2.0).atan().to_degrees();

    assert!((angle - 2.0).abs() < 1e-4);
}

#[test]
fn each_eye_sees_a_near_dot_turned_inward() {
    // Property: from eyes 32 mm left and right of the head origin, a dot
    // straight ahead at 2 m is a little right for the left eye and a little
    // left for the right eye, and the head's own angles come back from the origin.
    let target = point(Angles::new(0.0, 0.0), 2.0);
    let left = angles_from([-0.032, 0.0, 0.0], target);
    let right = angles_from([0.032, 0.0, 0.0], target);

    let expected = (0.032_f32 / 2.0).atan().to_degrees();
    assert!((left.yaw_deg - expected).abs() < 1e-4, "{left:?}");
    assert!((right.yaw_deg + expected).abs() < 1e-4, "{right:?}");

    let at = Angles::new(-20.0, 12.0);
    let back = angles_from([0.0; 3], point(at, 2.0));
    assert!(
        (back.yaw_deg - at.yaw_deg).abs() < 1e-3 && (back.pitch_deg - at.pitch_deg).abs() < 1e-3
    );
}

#[test]
fn a_dot_is_round_with_a_clear_outside() {
    // Property: the middle is the color, fully opaque; corners are transparent.
    let dot = image::dot([255, 200, 0]);
    let pixel = |x: u32, y: u32| {
        let at = ((y * dot.width + x) * 4) as usize;
        &dot.rgba[at..at + 4]
    };
    let middle = dot.width / 2;

    assert_eq!(pixel(middle, middle), &[255, 200, 0, 255]);
    assert_eq!(pixel(0, 0)[3], 0);
    assert_eq!(pixel(dot.width - 1, dot.height - 1)[3], 0);
}

#[test]
fn an_image_must_fill_its_size() {
    // Property: an image only exists when its pixels match its size.
    assert!(Image::new(2, 2, vec![0; 16]).is_some());
    assert!(Image::new(2, 2, vec![0; 15]).is_none());
    assert!(Image::new(0, 2, Vec::new()).is_none());
}

#[test]
fn a_ring_is_hollow_with_the_rim_it_was_asked_for() {
    // Property: the middle is clear, the rim is opaque, and the rim width in pixels
    // follows its share of the radius, never below one pixel.
    let rim = image::ring_rim_px(0.25);
    let ring = image::ring(rim, [200, 190, 210]);
    let alpha = |x: u32, y: u32| ring.rgba[((y * ring.width + x) * 4 + 3) as usize];
    let middle = ring.width / 2;

    assert_eq!(rim, 16);
    assert_eq!(alpha(middle, middle), 0);
    assert_eq!(alpha(middle, rim / 2), 255);
    assert_eq!(image::ring_rim_px(0.0), 1);
    assert_eq!(image::ring_rim_px(f32::NAN), 1);
}

#[test]
fn a_fill_is_opaque() {
    // Property: the backdrop image hides the scene completely.
    let fill = image::fill([28, 26, 42]);

    assert!(fill.rgba.chunks(4).all(|pixel| pixel == [28, 26, 42, 255]));
}

#[test]
fn a_roll_turns_the_overlay_in_its_own_plane() {
    // Property: rolling keeps the position and the facing, and a quarter turn
    // counterclockwise puts the overlay's X axis where its Y axis was.
    let at = Angles::new(12.0, -7.0);
    let flat = placement(at, 2.0);
    let rolled = placement_rolled(at, 2.0, 90.0);

    assert!(close(column(&rolled, 3), column(&flat, 3)));
    assert!(close(column(&rolled, 2), column(&flat, 2)));
    assert!(close(column(&rolled, 0), column(&flat, 1)));
    assert!(close(
        column(&rolled, 1),
        column(&flat, 0).map(|value| -value)
    ));
}

#[test]
fn a_trail_narrows_and_fades_toward_its_tail() {
    // Property: the trail is strongest in the middle of its head end, clear at its
    // tail end and outside the wedge.
    let trail = image::trail([162, 158, 179]);
    let alpha = |x: u32, y: u32| trail.rgba[((y * trail.width + x) * 4 + 3) as usize];
    let middle = trail.height / 2;

    assert_eq!(
        (trail.width, trail.height),
        (image::TRAIL_LENGTH_PX, image::TRAIL_HEIGHT_PX)
    );
    assert!(alpha(trail.width - 1, middle) > 240);
    assert!(alpha(0, middle) < 10);
    assert_eq!(alpha(trail.width / 4, 0), 0);
    assert!(alpha(trail.width * 3 / 4, middle) > alpha(trail.width / 4, middle));
}

#[test]
fn an_eye_angle_goes_back_to_the_head_angle() {
    // Property: a dot the head sees under some angles, seen from an eye off the
    // middle, maps back to those angles.
    let eye = [-0.032, 0.0, 0.01];
    let at = Angles::new(-18.0, 11.0);
    let from_eye = angles_from(eye, point(at, 2.0));
    let back = seen_from(
        eye,
        from_eye,
        point(at, 2.0)
            .iter()
            .zip(eye)
            .map(|(p, e)| (p - e).powi(2))
            .sum::<f32>()
            .sqrt(),
    );

    assert!((back.yaw_deg - at.yaw_deg).abs() < 1e-3, "{back:?}");
    assert!((back.pitch_deg - at.pitch_deg).abs() < 1e-3, "{back:?}");
}

#[test]
fn text_draws_known_glyphs_in_their_colors() {
    // Property: each span keeps its color, a space stays clear, and the image is
    // as wide as the characters.
    let red = [255, 0, 0];
    let blue = [0, 0, 255];
    let text = image::text(&[("L", red), (" ", red), ("1", blue)]);
    let pixel = |x: u32, y: u32| &text.rgba[((y * text.width + x) * 4) as usize..][..4];

    assert_eq!(text.width, image::text_width_px(3) * 4);
    // The L's left column, the gap, and the 1's stem.
    assert_eq!(pixel(4 + 1, 4 * 4 + 1), [255, 0, 0, 255]);
    assert_eq!(pixel(4 * 9, 4 * 4), [0, 0, 0, 0]);
    assert_eq!(pixel(4 * 15 + 1, 4 * 4 + 1), [0, 0, 255, 255]);
}

#[test]
fn text_draws_letters_as_capitals() {
    // Property: a small letter draws as its capital, and a character the font
    // lacks is left clear.
    let white = [255, 255, 255];

    assert_eq!(
        image::text(&[("dot", white)]),
        image::text(&[("DOT", white)])
    );
    assert_eq!(image::text(&[("#", white)]), image::text(&[(" ", white)]));
    assert_ne!(image::text(&[("A", white)]), image::text(&[(" ", white)]));
}
