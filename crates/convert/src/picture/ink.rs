pub(crate) const COLOURS: usize = 3;
pub(crate) const WHITE: u8 = u8::MAX;
const OPAQUE: u16 = 255;
const ROUNDING: u16 = 127;
const MIDDLE: i32 = 128;
const RED_OF_RED: i32 = 91_881;
const GREEN_OF_BLUE: i32 = 22_554;
const GREEN_OF_RED: i32 = 46_802;
const BLUE_OF_BLUE: i32 = 116_130;
const FIXED_BITS: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ink {
    Gray,
    GrayAlpha,
    GrayBeside,
    Colour,
    ColourAlpha,
    Print,
    Video,
}

impl Ink {
    pub(crate) const fn samples(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::GrayAlpha | Self::GrayBeside => 2,
            Self::Colour | Self::Video => COLOURS,
            Self::ColourAlpha | Self::Print => 4,
        }
    }

    pub(crate) fn mix(self, row: &[u8], colours: &mut Vec<u8>) {
        match self {
            Self::Gray => mix_each(row, colours, |[shade]| [*shade; 3]),
            Self::GrayAlpha => mix_each(row, colours, |[shade, alpha]| [on_white(*shade, *alpha); 3]),
            Self::GrayBeside => mix_each(row, colours, |[shade, _]| [*shade; 3]),
            Self::Colour => mix_each(row, colours, |pixel| *pixel),
            Self::ColourAlpha => mix_each(row, colours, |[red, green, blue, alpha]| {
                [red, green, blue].map(|shade| on_white(*shade, *alpha))
            }),
            Self::Print => mix_each(row, colours, |[cyan, magenta, yellow, black]| {
                [cyan, magenta, yellow].map(|ink| part(!*ink, !*black))
            }),
            Self::Video => mix_each(row, colours, |pixel| shown(*pixel)),
        }
    }
}

fn mix_each<const SAMPLES: usize>(row: &[u8], colours: &mut Vec<u8>, colour: impl Fn(&[u8; SAMPLES]) -> [u8; COLOURS]) {
    let pixels = row.as_chunks::<SAMPLES>().0;
    colours.resize(pixels.len().saturating_mul(COLOURS), 0);
    for (place, pixel) in colours.as_chunks_mut::<COLOURS>().0.iter_mut().zip(pixels) {
        *place = colour(pixel);
    }
}

fn part(shade: u8, alpha: u8) -> u8 {
    let whole = u16::from(shade).saturating_mul(u16::from(alpha)).saturating_add(ROUNDING);
    u8::try_from(whole / OPAQUE).unwrap_or(u8::MAX)
}

fn on_white(shade: u8, alpha: u8) -> u8 {
    !part(!shade, alpha)
}

fn shown(pixel: [u8; COLOURS]) -> [u8; COLOURS] {
    let [light, blue, red] = pixel.map(i32::from);
    let (blue, red) = (blue.saturating_sub(MIDDLE), red.saturating_sub(MIDDLE));
    let toned = |toned: i32| {
        let rounded = toned.saturating_add(1 << (FIXED_BITS - 1)) >> FIXED_BITS;
        u8::try_from(light.saturating_add(rounded).clamp(0, i32::from(u8::MAX))).unwrap_or(u8::MAX)
    };
    let green = blue.saturating_mul(GREEN_OF_BLUE).saturating_add(red.saturating_mul(GREEN_OF_RED));
    [toned(red.saturating_mul(RED_OF_RED)), toned(green.saturating_neg()), toned(blue.saturating_mul(BLUE_OF_BLUE))]
}
