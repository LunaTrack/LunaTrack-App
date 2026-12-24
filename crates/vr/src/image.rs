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

/// The glyphs [`text`] knows: 5 pixels wide, 7 high, one row per byte with the
/// leftmost pixel in bit 4. Letters are capitals only.
const GLYPHS: &[(char, [u8; 7])] = &[
    ('0', [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e]),
    ('1', [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e]),
    ('2', [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f]),
    ('3', [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e]),
    ('4', [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02]),
    ('5', [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e]),
    ('6', [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e]),
    ('7', [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08]),
    ('8', [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e]),
    ('9', [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c]),
    ('.', [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c]),
    ('°', [0x0c, 0x12, 0x12, 0x0c, 0x00, 0x00, 0x00]),
    ('-', [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00]),
    (',', [0x00, 0x00, 0x00, 0x00, 0x0c, 0x04, 0x08]),
    (':', [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00]),
    ('!', [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04]),
    ('A', [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11]),
    ('B', [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e]),
    ('C', [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e]),
    ('D', [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c]),
    ('E', [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f]),
    ('F', [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10]),
    ('G', [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f]),
    ('H', [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11]),
    ('I', [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e]),
    ('J', [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c]),
    ('K', [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11]),
    ('L', [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f]),
    ('M', [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11]),
    ('N', [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11]),
    ('O', [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e]),
    ('P', [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10]),
    ('Q', [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d]),
    ('R', [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11]),
    ('S', [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e]),
    ('T', [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04]),
    ('U', [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e]),
    ('V', [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04]),
    ('W', [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0a]),
    ('X', [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11]),
    ('Y', [0x11, 0x11, 0x11, 0x0a, 0x04, 0x04, 0x04]),
    ('Z', [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f]),
    (' ', [0x00; 7]),
];

/// A glyph's size in font pixels, and the gap after it.
const GLYPH_WIDTH: u32 = 5;
const GLYPH_HEIGHT: u32 = 7;
const GLYPH_GAP: u32 = 1;

/// How many image pixels a font pixel takes, and the empty border in font pixels.
const TEXT_SCALE: u32 = 4;
const TEXT_PAD: u32 = 1;

/// The width of [`text`]'s image for `chars` characters, in font pixels, so a
/// caller can size its overlay by the font pixel.
pub fn text_width_px(chars: usize) -> u32 {
    let chars = chars.max(1) as u32;

    chars * (GLYPH_WIDTH + GLYPH_GAP) - GLYPH_GAP + 2 * TEXT_PAD
}

/// A line of text on transparency, each span in its color. Knows digits, letters
/// (drawn as capitals), `.`, `,`, `:`, `!`, `-`, `°` and spaces; anything else is
/// drawn as a space.
pub fn text(spans: &[(&str, [u8; 3])]) -> Image {
    let chars: Vec<(char, [u8; 3])> = spans
        .iter()
        .flat_map(|&(text, color)| text.chars().map(move |c| (c, color)))
        .collect();
    let width = text_width_px(chars.len()) * TEXT_SCALE;
    let height = (GLYPH_HEIGHT + 2 * TEXT_PAD) * TEXT_SCALE;
    let mut rgba = vec![0; (width * height * 4) as usize];

    for (index, (c, [r, g, b])) in chars.into_iter().enumerate() {
        let c = c.to_ascii_uppercase();
        let Some((_, rows)) = GLYPHS.iter().find(|(glyph, _)| *glyph == c) else {
            continue;
        };
        let left = TEXT_PAD + index as u32 * (GLYPH_WIDTH + GLYPH_GAP);

        for (row, bits) in rows.iter().enumerate() {
            for column in (0..GLYPH_WIDTH).filter(|column| bits & (0x10 >> column) != 0) {
                let x0 = (left + column) * TEXT_SCALE;
                let y0 = (TEXT_PAD + row as u32) * TEXT_SCALE;

                for y in y0..y0 + TEXT_SCALE {
                    for x in x0..x0 + TEXT_SCALE {
                        let at = ((y * width + x) * 4) as usize;
                        rgba[at..at + 4].copy_from_slice(&[r, g, b, 255]);
                    }
                }
            }
        }
    }

    Image {
        width,
        height,
        rgba,
    }
}
