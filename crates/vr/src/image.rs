//! RGBA images for overlays.

/// An RGBA image, 8 bits per channel, rows top to bottom, alpha not premultiplied.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// Checks that the pixels fill the size exactly and that it isn't empty.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;

        (width > 0 && height > 0 && rgba.len() == expected).then_some(Self {
            width,
            height,
            rgba,
        })
    }
}

/// Pixels per side of a dot image. Enough to stay round at the sizes a dot is shown.
const DOT_PIXELS: u32 = 64;

/// Share of the radius the dark rim takes. It keeps the dot visible on bright scenes.
const RIM_SHARE: f32 = 0.18;

/// A round dot of `color` with a dark rim and soft edges, on transparency.
pub fn dot(color: [u8; 3]) -> Image {
    let size = DOT_PIXELS;
    let radius = size as f32 / 2.0;
    let rim_start = radius * (1.0 - RIM_SHARE);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);

    for row in 0..size {
        for column in 0..size {
            // Distance from the middle to this pixel's center.
            let dx = column as f32 + 0.5 - radius;
            let dy = row as f32 + 0.5 - radius;
            let distance = dx.hypot(dy);

            // One pixel of fade at the outer edge and between fill and rim.
            let alpha = (radius - distance).clamp(0.0, 1.0);
            let fill = (rim_start - distance + 0.5).clamp(0.0, 1.0);
            let [r, g, b] = color.map(|channel| (f32::from(channel) * fill).round() as u8);

            rgba.extend_from_slice(&[r, g, b, (alpha * 255.0).round() as u8]);
        }
    }

    Image {
        width: size,
        height: size,
        rgba,
    }
}

/// Pixels per side of a ring image. Rings are shown larger than dots.
const RING_PIXELS: u32 = 128;

/// The rim width in whole pixels of a ring image whose rim is `share` of its radius.
/// At least 1, so a thin rim still shows.
pub fn ring_rim_px(share: f32) -> u32 {
    let radius = RING_PIXELS as f32 / 2.0;
    let share = if share.is_finite() {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    };

    ((share * radius).round() as u32).clamp(1, RING_PIXELS / 2)
}

/// A ring of `color`, `rim_px` wide, with soft edges, on transparency.
pub fn ring(rim_px: u32, color: [u8; 3]) -> Image {
    let size = RING_PIXELS;
    let radius = size as f32 / 2.0;
    let inner = radius - rim_px as f32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);

    for row in 0..size {
        for column in 0..size {
            let dx = column as f32 + 0.5 - radius;
            let dy = row as f32 + 0.5 - radius;
            let distance = dx.hypot(dy);

            // One pixel of fade on both edges.
            let outside = (radius - distance).clamp(0.0, 1.0);
            let inside = (distance - inner + 0.5).clamp(0.0, 1.0);
            let alpha = outside.min(inside);
            let [r, g, b] = color;

            rgba.extend_from_slice(&[r, g, b, (alpha * 255.0).round() as u8]);
        }
    }

    Image {
        width: size,
        height: size,
        rgba,
    }
}

/// The size of the trail image. The overlay stretches it to any length with its
/// texel aspect, so one upload serves every trail.
pub const TRAIL_LENGTH_PX: u32 = 256;
pub const TRAIL_HEIGHT_PX: u32 = 24;

/// A trail pointing right: a wedge of `color` that is full height and opaque at the
/// right edge and narrows and fades to nothing at the left one, with soft edges.
/// The overlay's alpha sets how strong it is.
pub fn trail(color: [u8; 3]) -> Image {
    let (width, height) = (TRAIL_LENGTH_PX, TRAIL_HEIGHT_PX);
    let middle = height as f32 / 2.0;
    let [r, g, b] = color;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);

    for row in 0..height {
        for column in 0..width {
            // 0 at the tail, 1 at the head.
            let along = (column as f32 + 0.5) / width as f32;
            let half_height = middle * along;
            let off = (row as f32 + 0.5 - middle).abs();
            let edge = (half_height - off + 0.5).clamp(0.0, 1.0);

            rgba.extend_from_slice(&[r, g, b, (along * edge * 255.0).round() as u8]);
        }
    }

    Image {
        width,
        height,
        rgba,
    }
}

/// A small opaque square of `color`; an overlay stretches it to any size.
pub fn fill(color: [u8; 3]) -> Image {
    const SIZE: u32 = 4;
    let [r, g, b] = color;

    Image {
        width: SIZE,
        height: SIZE,
        rgba: [r, g, b, 255].repeat((SIZE * SIZE) as usize),
    }
}

/// An image of `color` whose opacity is `mask`, one byte per pixel, rows top to bottom:
/// text the frontend drew. `None` when the mask doesn't fill the size exactly.
pub fn mask(width: u32, height: u32, mask: &[u8], color: [u8; 3]) -> Option<Image> {
    let [r, g, b] = color;
    let rgba = mask.iter().flat_map(|&alpha| [r, g, b, alpha]).collect();

    Image::new(width, height, rgba)
}
