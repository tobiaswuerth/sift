use sift_proto::asks::PackageAt;

#[derive(Default)]
pub(crate) enum OpeningTurn {
    #[default]
    Over,
    Asked(PackageAt),
    UnderWay {
        next: Option<PackageAt>,
    },
}

impl OpeningTurn {
    pub(crate) fn ask(&mut self, package: PackageAt) {
        *self = match self {
            Self::UnderWay { .. } => Self::UnderWay { next: Some(package) },
            Self::Over | Self::Asked(_) => Self::Asked(package),
        };
    }

    pub(crate) fn begin(&mut self) -> Option<PackageAt> {
        let Self::Asked(package) = self else { return None };
        let begun = package.clone();
        *self = Self::UnderWay { next: None };
        Some(begun)
    }

    pub(crate) fn end(&mut self) -> Option<PackageAt> {
        let Self::UnderWay { next } = std::mem::take(self) else { return None };
        next
    }
}
