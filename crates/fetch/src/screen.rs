#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Lines,
    Drawn,
    Coloured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Strong,
    Faint,
    Lively,
    Good,
    Bad,
}

impl Paint {
    const fn code(self) -> &'static str {
        match self {
            Self::Strong => "1",
            Self::Faint => "2",
            Self::Lively => "36",
            Self::Good => "32",
            Self::Bad => "31",
        }
    }
}

impl Screen {
    #[must_use]
    pub fn drawn(self) -> bool {
        self != Self::Lines
    }

    #[must_use]
    pub fn painted(self, paint: Paint, text: &str) -> String {
        if self == Self::Coloured { format!("\u{1b}[{}m{text}\u{1b}[0m", paint.code()) } else { text.to_owned() }
    }
}
