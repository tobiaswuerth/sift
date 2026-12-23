use sift_model::formula::Purpose;
use sift_model::published::Published;
use sift_model::reference::{Case, Reference};
use sift_model::tokens::Tokens;

use crate::pack::PackFault;
use crate::session::{Session, answers};

const REFERENCE_SENTENCES: [&str; 24] = [
    "A short note.",
    "The river runs to the sea.",
    "Birds build nests in spring, and the trees fill with song.",
    "Die Sonne scheint heute über dem Tal.",
    "Der Zug fährt um acht Uhr ab.",
    "Le train arrive à midi avec dix minutes de retard.",
    "Un petit livre sur la table.",
    "El libro está sobre la mesa de madera.",
    "La lluvia cae en silencio durante toda la noche.",
    "Il gatto dorme sul divano vicino alla finestra.",
    "O vento sopra as folhas no outono.",
    "De kat zit op de mat bij de deur.",
    "Knowledge grows when it is shared with others.",
    "The archive keeps letters, maps and ledgers from many centuries.",
    "Wasser ist lebenswichtig für Pflanzen und Tiere.",
    "Les enfants jouent dans le jardin derrière la maison.",
    "Los pájaros cantan al amanecer en el bosque.",
    "A library offers quiet rooms for reading and study.",
    "The old bridge crosses the narrow stream near the village.",
    "Die Bibliothek öffnet jeden Morgen um neun Uhr.",
    "La mer est calme ce matin sur la côte.",
    "El tren sale de la estación a las seis.",
    "Small steps every day lead to steady progress over time.",
    "Der Fluss fließt durch das grüne Tal bis zur Küste.",
];

const LONG_TOKENS: usize = 512;
const LONG_REPEATS: usize = 4;

fn rows(tokens: &Tokens, purpose: Purpose) -> Result<Vec<Vec<u32>>, PackFault> {
    let ranks = purpose == Purpose::Ranking;
    let long = REFERENCE_SENTENCES.join(" ").repeat(LONG_REPEATS);
    let mut rows = Vec::new();
    let followed = REFERENCE_SENTENCES.iter().cycle().skip(1);
    for (sentence, next) in REFERENCE_SENTENCES.iter().zip(followed) {
        rows.push(if ranks { tokens.pair(sentence, next)? } else { tokens.ids(sentence)? });
    }
    let first = REFERENCE_SENTENCES.first().copied().unwrap_or_default();
    let mut longest = if ranks { tokens.pair(first, &long)? } else { tokens.ids(&long)? };
    longest.truncate(LONG_TOKENS);
    rows.extend(rows.first().and_then(|row| row.first()).map(|id| vec![*id]));
    rows.push(longest);
    Ok(rows)
}

pub(crate) fn reference_for(session: &mut Session, published: &Published, width: u32) -> Result<Reference, PackFault> {
    let tokens = Tokens::load(&published.tokenizer, published.recipe.most_tokens)?;
    let purpose = if published.recipe.ranks { Purpose::Ranking } else { Purpose::Embedding };
    let rows = rows(&tokens, purpose)?;
    let outputs = answers(session, purpose, &rows)?;
    let cases = rows.into_iter().zip(outputs).map(|(ids, output)| Case { ids, output }).collect();
    Ok(Reference::new(width, cases)?)
}
