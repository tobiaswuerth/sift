use sift_model::published::Published;
use sift_model::reference::{Case, Reference};
use sift_model::tokens::Tokens;

use crate::pack::PackFault;
use crate::session::Session;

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

#[derive(Clone, Copy)]
enum Answering {
    Vectors,
    Scores,
}

pub(crate) fn reference_for(session: &mut Session, published: &Published, width: u32) -> Result<Reference, PackFault> {
    let tokens = Tokens::load(&published.tokenizer, published.recipe.most_tokens)?;
    let answering = if published.recipe.ranks { Answering::Scores } else { Answering::Vectors };
    let mut cases = Vec::new();
    for sentence in REFERENCE_SENTENCES {
        let ids = tokens.ids(sentence)?;
        let output = answered(session, &ids, answering)?;
        cases.push(Case { ids, output });
    }
    Ok(Reference::new(width, cases)?)
}

fn answered(session: &mut Session, ids: &[u32], answering: Answering) -> Result<Vec<f32>, PackFault> {
    let rows = vec![ids.to_vec()];
    match answering {
        Answering::Scores => {
            let score = session.score(&rows)?.first().copied().unwrap_or_default();
            Ok(vec![score])
        }
        Answering::Vectors => {
            let vector = session.embed(&rows)?.into_iter().next().unwrap_or_default();
            Ok(vector)
        }
    }
}
