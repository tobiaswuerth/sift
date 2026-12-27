const MOST_SPREAD: usize = 1000;
const MOST_JOINTS: usize = 256;
const NAMING: char = '$';

struct Spreading<'text> {
    text: &'text str,
    joints: Vec<usize>,
}

impl Spreading<'_> {
    fn part(&self, since: usize, until: usize) -> Spreading<'_> {
        let within = self.joints.iter().filter(|at| (since..until).contains(*at));
        let joints = within.map(|at| at.saturating_sub(since)).collect();
        Spreading { text: self.text.get(since..until).unwrap_or_default(), joints }
    }

    fn letter(&self, at: usize) -> Option<char> {
        self.text.get(at..)?.chars().next()
    }

    fn cuts(&self, first: usize) -> Option<Vec<usize>> {
        let mut found = Vec::new();
        let mut depth = 0_usize;
        for at in self.joints.iter().copied().filter(|at| *at >= first) {
            let letter = self.letter(at);
            depth = depth.saturating_add(usize::from(letter == Some('{')));
            found.extend((depth == 1).then_some(at));
            depth = depth.saturating_sub(usize::from(letter == Some('}')));
            if depth == 0 {
                break;
            }
        }
        (depth == 0 && found.len() > 2).then_some(found)
    }

    fn list(&self) -> Option<Vec<usize>> {
        let opens =
            |at: usize| self.letter(at) == Some('{') && !self.text.get(..at).unwrap_or_default().ends_with(NAMING);
        self.joints.iter().copied().filter(|at| opens(*at)).find_map(|at| self.cuts(at))
    }

    fn spread(&self) -> Option<Vec<String>> {
        let Some(cuts) = self.list() else { return Some(vec![self.text.to_owned()]) };
        let (open, shut) = (cuts.first().copied()?, cuts.last().copied()?);
        let lead = self.text.get(..open)?;
        let ends = self.part(shut.saturating_add(1), self.text.len()).spread()?;
        let mut found = Vec::new();
        for (since, until) in cuts.iter().zip(cuts.iter().skip(1)) {
            for word in self.part(since.saturating_add(1), *until).spread()? {
                found.extend(ends.iter().map(|end| [lead, &word, end].concat()));
            }
            if found.len() > MOST_SPREAD {
                return None;
            }
        }
        Some(found)
    }
}

#[must_use]
pub fn spread(text: &str, joints: Vec<usize>) -> Option<Vec<String>> {
    if joints.len() > MOST_JOINTS {
        return None;
    }
    let mut words = Spreading { text, joints }.spread()?;
    if words.len() > 1 {
        words.retain(|word| !word.is_empty());
    }
    Some(words)
}
