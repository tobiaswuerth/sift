use std::path::Path;

use sift_model::package::Device as PackageDevice;
use sift_testkit::tiny::{TinyModel, write};

use crate::Tested;
use crate::half::{Graph, first_input};
use crate::rig::{packed, packed_open};
use crate::weights::{read, save};

const HEADS: usize = 4;
const SHARED: usize = 2;
const OWN_HEAD: usize = 6;

struct Normed {
    kind: TinyModel,
    norms: usize,
    epsilon: f32,
}

fn epsilons(path: &Path) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let graph = Graph::read(path)?;
    let mut added = Vec::new();
    for root in graph.nodes.iter().filter(|node| node.operator == "Sqrt") {
        let shifted = graph.made(first_input(root)?)?;
        let [_, epsilon] = shifted.inputs.as_slice() else { return Err("a sum of two".into()) };
        assert_eq!(shifted.operator, "Add");
        added.push(*graph.scalars.get(epsilon).ok_or("an epsilon that is no number")?);
    }
    Ok(added)
}

#[test]
fn every_norm_adds_the_epsilon_the_published_model_states() -> Tested {
    for Normed { kind, norms, epsilon } in [
        Normed { kind: TinyModel::Qwen3, norms: 9, epsilon: 1e-6 },
        Normed { kind: TinyModel::ModernBert, norms: 7, epsilon: 1e-5 },
        Normed { kind: TinyModel::Ranker, norms: 8, epsilon: 1e-5 },
    ] {
        let cache = packed(kind)?;
        let devices = if kind == TinyModel::Qwen3 {
            [PackageDevice::Cpu].as_slice()
        } else {
            &[PackageDevice::Cpu, PackageDevice::Gpu]
        };
        for device in devices {
            let added = epsilons(&cache.package.files(*device).graph)?;
            assert_eq!(added, vec![epsilon; norms], "{kind:?}");
        }
    }
    Ok(())
}

fn widen_heads(folder: &Path) -> Tested {
    let config = folder.join("config.json");
    let text = std::fs::read_to_string(&config)?;
    assert!(text.contains("\"head_dim\": 4"), "{text}");
    std::fs::write(&config, text.replace("\"head_dim\": 4", &format!("\"head_dim\": {OWN_HEAD}")))?;
    let path = folder.join("model.safetensors");
    let mut held = read(&path)?;
    for (name, tensor) in &mut held {
        let (place, side) = match name.rsplit('.').nth(1) {
            Some("q_proj") => (0, HEADS * OWN_HEAD),
            Some("k_proj" | "v_proj") => (0, SHARED * OWN_HEAD),
            Some("o_proj") => (1, HEADS * OWN_HEAD),
            Some("q_norm" | "k_norm") => (0, OWN_HEAD),
            _ => continue,
        };
        *tensor.sides.get_mut(place).ok_or("a side")? = u64::try_from(side)?;
        let count = usize::try_from(tensor.sides.iter().product::<u64>())?;
        tensor.values = tensor.values.iter().copied().cycle().take(count).collect();
    }
    save(&path, &held, None)
}

#[test]
fn a_model_whose_heads_are_wider_than_their_share_of_the_hidden_size_is_packed() -> Tested {
    let (folder, to) = (tempfile::tempdir()?, tempfile::tempdir()?);
    write(folder.path(), TinyModel::Qwen3)?;
    widen_heads(folder.path())?;
    let packed = sift_infer::pack::pack(folder.path(), to.path(), 16, sift_testkit::runtime::shared()?)?;
    let weights = read(&packed_open(&packed.path)?.files(PackageDevice::Cpu).weights)?;
    let query = weights.iter().find(|(name, _)| name.ends_with("layers.0.self_attn.q_proj.weight"));
    assert_eq!(query.map(|(_, tensor)| tensor.values.len()), Some(HEADS * OWN_HEAD * 16));
    Ok(())
}
