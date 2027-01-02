use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sift_model::package::Device as PackageDevice;
use sift_testkit::tiny::{TinyModel, write};

use crate::Tested;
use crate::reader::{Content, inner, messages, numbered, text, unsigned};
use crate::rig::packed;
use crate::weights::{self, f16_bytes, read_half};

const QWEN: TinyModel = TinyModel::Qwen3;
const FLOAT: u64 = 1;
const HALF: u64 = 10;
const EXTERNAL: u64 = 1;
const CAST_WIDE: u64 = 1;
const CAST_HALF: u64 = 10;
const EPS: f32 = 1e-6;
const STREAM_SCALE: f32 = 64.0 * 64.0;

pub(crate) struct Node {
    pub(crate) operator: String,
    pub(crate) inputs: Vec<String>,
    outputs: Vec<String>,
    attributes: Vec<Vec<u8>>,
}

pub(crate) struct Graph {
    pub(crate) nodes: Vec<Node>,
    by_output: BTreeMap<String, usize>,
    pub(crate) scalars: BTreeMap<String, f32>,
    halves: BTreeMap<String, [u8; 2]>,
}

fn held_in<const BYTES: usize>(graph: &[u8]) -> Result<BTreeMap<String, [u8; BYTES]>, Box<dyn std::error::Error>> {
    let mut found = BTreeMap::new();
    for tensor in messages(graph, 5)? {
        let raw = messages(&tensor, 9)?;
        let Some(Ok(bytes)) = raw.first().map(|bytes| <[u8; BYTES]>::try_from(bytes.as_slice())) else { continue };
        found.insert(text(&tensor, 8)?, bytes);
    }
    Ok(found)
}

impl Graph {
    pub(crate) fn read(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let bytes = std::fs::read(path)?;
        let graph = inner(&bytes, 7)?;
        let mut nodes = Vec::new();
        for held in messages(&graph, 1)? {
            let inputs = strings(&held, 1)?;
            let outputs = strings(&held, 2)?;
            let operator = text(&held, 4)?;
            let attributes = messages(&held, 5)?;
            nodes.push(Node { operator, inputs, outputs, attributes });
        }
        let by_output = nodes
            .iter()
            .enumerate()
            .flat_map(|(place, node)| node.outputs.iter().map(move |output| (output.clone(), place)))
            .collect();
        let scalars = held_in(&graph)?.into_iter().map(|(name, four)| (name, f32::from_le_bytes(four))).collect();
        Ok(Self { nodes, by_output, scalars, halves: held_in(&graph)? })
    }

    pub(crate) fn made(&self, output: &str) -> Result<&Node, Box<dyn std::error::Error>> {
        let at = *self.by_output.get(output).ok_or_else(|| format!("no node makes `{output}`"))?;
        self.nodes.get(at).ok_or_else(|| format!("node {at} is missing").into())
    }

    fn used(&self, value: &str) -> Result<&Node, Box<dyn std::error::Error>> {
        let mut found = self.nodes.iter().filter(|node| node.inputs.iter().any(|input| input == value));
        let only = found.next().ok_or_else(|| format!("no node reads `{value}`"))?;
        if found.next().is_some() {
            return Err(format!("more than one node reads `{value}`").into());
        }
        Ok(only)
    }

    fn output_of(node: &Node) -> Result<&str, Box<dyn std::error::Error>> {
        node.outputs.first().map(String::as_str).ok_or_else(|| "a node without an output".into())
    }
}

fn strings(bytes: &[u8], number: u64) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    messages(bytes, number)?.into_iter().map(|raw| Ok(String::from_utf8(raw)?)).collect()
}

fn attribute<'a>(node: &'a Node, named: &str) -> Result<Option<&'a [u8]>, Box<dyn std::error::Error>> {
    for held in &node.attributes {
        if text(held, 1)? == named {
            return Ok(Some(held.as_slice()));
        }
    }
    Ok(None)
}

fn cast_target(node: &Node) -> Result<u64, Box<dyn std::error::Error>> {
    let held = attribute(node, "to")?.ok_or("a cast without a target")?;
    unsigned(held, 3)
}

pub(crate) fn first_input(node: &Node) -> Result<&str, Box<dyn std::error::Error>> {
    match node.inputs.as_slice() {
        [one, ..] => Ok(one.as_str()),
        _ => Err("a node lacks its inputs".into()),
    }
}

fn check_norm(graph: &Graph, reduction: &Node, norms: &BTreeSet<String>, found: &mut BTreeSet<String>) -> Tested {
    let squared = graph.made(first_input(reduction)?)?;
    assert_eq!(squared.operator, "Mul");
    let wide_node = graph.made(first_input(squared)?)?;
    assert_eq!((wide_node.operator.as_str(), cast_target(wide_node)?), ("Cast", CAST_WIDE));
    let original = first_input(wide_node)?;
    let mut held = Graph::output_of(reduction)?.to_owned();
    let shifted = graph.used(&held)?;
    let eps_name = shifted.inputs.iter().find(|input| **input != held).ok_or("a norm without its epsilon")?;
    let eps = *graph.scalars.get(eps_name).ok_or("an epsilon that is no scalar")?;
    for operator in ["Add", "Sqrt", "Reciprocal", "Cast"] {
        let next = graph.used(&held)?;
        assert_eq!(next.operator, operator);
        if operator == "Cast" {
            assert_eq!(cast_target(next)?, CAST_HALF);
        }
        held = Graph::output_of(next)?.to_owned();
    }
    let divided = graph.used(&held)?;
    assert_eq!(divided.operator, "Mul");
    let inputs: BTreeSet<&str> = divided.inputs.iter().map(String::as_str).collect();
    assert_eq!(inputs, BTreeSet::from([held.as_str(), original]));
    let divided = Graph::output_of(divided)?;
    let scaled =
        graph.nodes.iter().filter(|node| node.operator == "Mul" && node.inputs.iter().any(|one| one == divided));
    let weight = scaled.flat_map(|node| &node.inputs).find(|input| norms.contains(*input));
    let weight = weight.ok_or("a norm without its weight")?;
    let of_stream = !weight.contains("q_norm") && !weight.contains("k_norm");
    let wanted = if of_stream { EPS / STREAM_SCALE } else { EPS };
    assert_eq!(eps.to_bits(), wanted.to_bits(), "{weight}");
    assert!(found.insert(weight.clone()), "the norm weight {weight} appears twice");
    Ok(())
}

fn norm_names(weights: &BTreeMap<String, weights::Tensor>) -> BTreeSet<String> {
    weights.keys().filter(|name| name.contains("norm") && name.ends_with(".weight")).cloned().collect()
}

fn divisor(name: &str) -> f32 {
    let base = name.strip_prefix("model.").unwrap_or(name);
    if base == "embed_tokens.weight" || base.ends_with(".self_attn.o_proj.weight") {
        return 64.0;
    }
    if base.ends_with(".mlp.up_proj.weight") || base.ends_with(".mlp.down_proj.weight") { 8.0 } else { 1.0 }
}

fn check_weights(singles: &BTreeMap<String, weights::Tensor>, halves: &BTreeMap<String, weights::Halved>) -> Tested {
    assert_eq!(singles.len(), halves.len());
    let mut scaled = 0_usize;
    for (name, single) in singles {
        let half = halves.get(name).ok_or_else(|| format!("the half weights lack {name}"))?;
        assert_eq!(single.sides, half.sides, "{name}");
        let factor = divisor(name);
        if factor > 1.0 {
            scaled = scaled.saturating_add(1);
        }
        let expected: Vec<u16> = single
            .values
            .iter()
            .map(|value| sift_infer::pack::halved(*value / factor).ok_or_else(|| format!("overflow in {name}")))
            .collect::<Result<_, _>>()?;
        assert_eq!(half.values, expected, "{name}");
    }
    assert_eq!(scaled, 7);
    Ok(())
}

fn check_graph_weights(path: &Path, wanted: usize, element: u64) -> Tested {
    let bytes = std::fs::read(path)?;
    let graph = inner(&bytes, 7)?;
    let mut external = 0_usize;
    for tensor in messages(&graph, 5)? {
        let located = numbered(&tensor, 14)?;
        let external_here =
            located.first().is_some_and(|content| matches!(content, Content::Varint(value) if *value == EXTERNAL));
        if external_here {
            external = external.saturating_add(1);
            assert_eq!(unsigned(&tensor, 2)?, element);
        }
    }
    assert_eq!(external, wanted);
    Ok(())
}

fn check_reductions(graph: &Graph, norms: &BTreeSet<String>) -> Tested {
    let reductions: Vec<&Node> = graph.nodes.iter().filter(|node| node.operator == "ReduceMean").collect();
    assert_eq!(reductions.len(), norms.len());
    let mut found = BTreeSet::new();
    for reduction in reductions {
        check_norm(graph, reduction, norms, &mut found)?;
    }
    assert_eq!(found, *norms);
    let casts: Vec<u64> =
        graph.nodes.iter().filter(|node| node.operator == "Cast").map(cast_target).collect::<Result<_, _>>()?;
    let wide = casts.iter().filter(|to| **to == CAST_WIDE).count();
    let narrow = casts.iter().filter(|to| **to == CAST_HALF).count();
    assert_eq!((wide, narrow), (norms.len().saturating_add(3), norms.len().saturating_add(1)));
    Ok(())
}

fn check_length(graph: &Graph) -> Tested {
    let divided = graph.made(first_input(graph.made("vectors")?)?)?;
    assert_eq!(divided.operator, "Div");
    let [wide, size] = divided.inputs.as_slice() else { return Err("a division of two".into()) };
    let widened = graph.made(wide)?;
    assert_eq!((widened.operator.as_str(), cast_target(widened)?), ("Cast", CAST_WIDE));
    let measured = graph.made(size)?;
    assert_eq!((measured.operator.as_str(), first_input(measured)?), ("ReduceL2", wide.as_str()));
    Ok(())
}

fn assert_packed(kind: TinyModel) -> Tested {
    let cache = packed(kind)?;
    let singles = weights::read(&cache.package.files(PackageDevice::Cpu).weights)?;
    let halves = read_half(&cache.package.files(PackageDevice::Gpu).weights)?;
    check_weights(&singles, &halves)?;
    let norms = norm_names(&singles);
    assert_eq!(norms.len(), 9);
    let graph = Graph::read(&cache.package.files(PackageDevice::Gpu).graph)?;
    check_graph_weights(&cache.package.files(PackageDevice::Gpu).graph, halves.len(), HALF)?;
    check_graph_weights(&cache.package.files(PackageDevice::Cpu).graph, singles.len(), FLOAT)?;
    check_reductions(&graph, &norms)?;
    check_length(&graph)?;
    Ok(())
}

#[test]
fn the_gpu_graph_keeps_norms_wide_scales_weights_and_uses_sixteen_bits() -> Tested {
    for kind in [TinyModel::Qwen3, TinyModel::Qwen3Mha, TinyModel::Qwen3Wide] {
        assert_packed(kind)?;
    }
    Ok(())
}

fn product<'a>(graph: &'a Graph, weight: &str) -> Result<&'a Node, Box<dyn std::error::Error>> {
    let of_weight = |node: &&Node| {
        let held = node.inputs.get(1).and_then(|input| graph.made(input).ok());
        let held = held.filter(|turned| turned.operator == "Transpose").and_then(|turned| turned.inputs.first());
        node.operator == "MatMul" && held.is_some_and(|name| name.ends_with(weight))
    };
    Ok(graph.nodes.iter().find(of_weight).ok_or_else(|| format!("no product with {weight}"))?)
}

fn fed(graph: &Graph, weight: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(first_input(product(graph, weight)?)?.to_owned())
}

fn scale(graph: &Graph, node: &Node) -> Option<[u8; 2]> {
    graph.halves.get(node.inputs.get(1)?).copied()
}

#[test]
fn each_product_of_a_layer_gets_an_input_of_its_own_on_a_gpu_and_shares_the_norm_on_the_processor() -> Tested {
    let cache = packed(TinyModel::Qwen3)?;
    let together =
        [&["self_attn.q_proj", "self_attn.k_proj", "self_attn.v_proj"][..], &["mlp.gate_proj", "mlp.up_proj"]];
    for (device, apart) in [(PackageDevice::Cpu, false), (PackageDevice::Gpu, true)] {
        let graph = Graph::read(&cache.package.files(device).graph)?;
        for layer in 0..2 {
            for parts in together {
                let name = |part: &&str| fed(&graph, &format!("layers.{layer}.{part}.weight"));
                let inputs: BTreeSet<String> = parts.iter().map(name).collect::<Result<_, _>>()?;
                assert_eq!(inputs.len(), if apart { parts.len() } else { 1 }, "{device:?} {parts:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn what_a_product_is_fed_lessened_is_raised_again_by_as_much() -> Tested {
    let cache = packed(TinyModel::Qwen3)?;
    let graph = Graph::read(&cache.package.files(PackageDevice::Gpu).graph)?;
    for (part, [less, more]) in
        [("self_attn.q_proj", [0.5, 2.0]), ("self_attn.k_proj", [0.25, 4.0]), ("mlp.up_proj", [0.5, 2.0])]
    {
        let product = product(&graph, &format!("layers.1.{part}.weight"))?;
        let fed = graph.made(first_input(product)?)?;
        let lessened = graph.made(fed.inputs.get(1).ok_or("one factor alone")?)?;
        let raised = graph.used(Graph::output_of(product)?)?;
        let scales = [scale(&graph, lessened), scale(&graph, raised)];
        assert_eq!(scales, [Some(f16_bytes(less)?), Some(f16_bytes(more)?)], "{part}");
    }
    Ok(())
}

#[test]
fn a_modernbert_ranker_is_packed_in_sixteen_bits_with_wide_casts() -> Tested {
    let cache = packed(TinyModel::Ranker)?;
    let singles = weights::read(&cache.package.files(PackageDevice::Cpu).weights)?;
    let halves = read_half(&cache.package.files(PackageDevice::Gpu).weights)?;
    assert_eq!(singles.len(), halves.len());
    let graph = Graph::read(&cache.package.files(PackageDevice::Gpu).graph)?;
    let mut targets = BTreeSet::new();
    for node in &graph.nodes {
        if node.operator == "Cast" {
            targets.insert(cast_target(node)?);
        }
    }
    assert!(targets.contains(&FLOAT) && targets.contains(&HALF), "{targets:?}");
    Ok(())
}

#[test]
fn a_mean_is_taken_over_the_positions_that_are_there_by_choice_and_not_by_a_product() -> Tested {
    for device in [PackageDevice::Cpu, PackageDevice::Gpu] {
        let cache = packed(TinyModel::ModernBert)?;
        let graph = Graph::read(&cache.package.files(device).graph)?;
        let mut chosen = 0_usize;
        for node in graph.nodes.iter().filter(|node| node.operator == "Where") {
            let summed = graph.used(Graph::output_of(node)?).is_ok_and(|next| next.operator == "ReduceSum");
            if summed {
                assert_eq!(graph.made(first_input(node)?)?.operator, "Unsqueeze");
                chosen = chosen.saturating_add(1);
            }
        }
        assert_eq!(chosen, 1);
    }
    Ok(())
}

#[test]
fn the_sixteen_bit_conversion_rounds_to_even_and_refuses_overflow() {
    let known = [
        (0.0_f32, Some(0x0000)),
        (-0.0_f32, Some(0x8000)),
        (1.0, Some(0x3c00)),
        (-1.0, Some(0xbc00)),
        (1.5, Some(0x3e00)),
        (65504.0, Some(0x7bff)),
        (65520.0, None),
        (-65520.0, None),
        (65536.0, None),
        (f32::from_bits(0x3f80_1000), Some(0x3c00)),
        (f32::from_bits(0x3f80_3000), Some(0x3c02)),
        (f32::from_bits(0x3380_0000), Some(0x0001)),
        (f32::from_bits(0x3300_0000), Some(0x0000)),
        (f32::from_bits(0x33c0_0000), Some(0x0002)),
        (f32::from_bits(0x3880_0000), Some(0x0400)),
        (f32::from_bits(0x387f_e000), Some(0x0400)),
        (f32::from_bits(0x3800_0000), Some(0x0200)),
        (f32::from_bits(0x0d80_0000), Some(0x0000)),
        (f32::INFINITY, Some(0x7c00)),
        (f32::NEG_INFINITY, Some(0xfc00)),
    ];
    for (value, wanted) in known {
        assert_eq!(sift_infer::pack::halved(value), wanted, "{value}");
    }
    let unnumbered = [(0x7fc0_0000, 0x7e00), (0xffc0_0000, 0xfe00), (0x7f80_2000, 0x7e00), (0xffff_ffff, 0xfe00)];
    for (bits, wanted) in unnumbered {
        assert_eq!(sift_infer::pack::halved(f32::from_bits(bits)), Some(wanted), "{bits:x}");
    }
}

#[test]
fn a_weight_value_that_overflows_sixteen_bits_is_refused_with_its_name() -> Tested {
    let folder = tempfile::tempdir()?;
    write(folder.path(), QWEN)?;
    let path = folder.path().join("model.safetensors");
    let mut held = weights::read(&path)?;
    let weight = held.get_mut("layers.0.input_layernorm.weight").ok_or("the norm weight")?;
    let Some(first) = weight.values.first_mut() else { return Err("an empty norm weight".into()) };
    *first = 65520.0;
    weights::save(&path, &held, None)?;
    let runtime = sift_testkit::runtime::shared()?;
    let to = tempfile::tempdir()?;
    let said = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).err().map(|fault| fault.to_string());
    assert_eq!(
        said.as_deref(),
        Some("the tensor `layers.0.input_layernorm.weight` holds a value too large for a 16-bit float")
    );
    Ok(())
}
