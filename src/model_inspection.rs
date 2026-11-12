//! Read-only ONNX metadata inspection; never creates a runtime session.
use fastembed::UserDefinedEmbeddingModel;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct Details {
    pub parameters: Option<u64>,
    pub precision: Option<String>,
    pub dimensions: Option<u64>,
    pub tokens: Option<u64>,
}

pub(crate) fn inspect(model: &UserDefinedEmbeddingModel, output: Option<&str>) -> Details {
    let mut details = inspect_onnx(&model.onnx_file, output).unwrap_or_default();
    let config: Value =
        serde_json::from_slice(&model.tokenizer_files.config_file).unwrap_or_default();
    let tokenizer: Value =
        serde_json::from_slice(&model.tokenizer_files.tokenizer_config_file).unwrap_or_default();
    let tokens: Value =
        serde_json::from_slice(&model.tokenizer_files.tokenizer_file).unwrap_or_default();
    details.tokens = [
        tokens["truncation"]["max_length"].as_u64(),
        tokenizer["model_max_length"].as_u64(),
        config["max_position_embeddings"].as_u64(),
        config["n_positions"].as_u64(),
    ]
    .into_iter()
    .flatten()
    .filter(|n| (1..=1_000_000).contains(n))
    .min();
    details
}

// Field numbers and tensor types follow the official ONNX protobuf schema:
// https://github.com/onnx/onnx/blob/main/onnx/onnx.proto
struct Field<'a> {
    number: u64,
    wire: u64,
    integer: Option<u64>,
    bytes: &'a [u8],
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..70).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        if shift == 63 && byte > 1 {
            return None;
        }
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (value, rest) = bytes.split_at_checked(length)?;
    *bytes = rest;
    Some(value)
}

fn field<'a>(bytes: &mut &'a [u8]) -> Option<Field<'a>> {
    let tag = varint(bytes)?;
    if tag >> 3 == 0 {
        return None;
    }
    let mut result = Field {
        number: tag >> 3,
        wire: tag & 7,
        integer: None,
        bytes: &[],
    };
    match tag & 7 {
        0 => result.integer = Some(varint(bytes)?),
        1 => {
            take(bytes, 8)?;
        }
        2 => {
            let length = usize::try_from(varint(bytes)?).ok()?;
            result.bytes = take(bytes, length)?;
        }
        5 => {
            take(bytes, 4)?;
        }
        _ => return None,
    }
    Some(result)
}

fn fields(mut bytes: &[u8]) -> Option<Vec<Field<'_>>> {
    let mut result = Vec::new();
    while !bytes.is_empty() {
        // A bounded metadata walk; raw tensor storage stays borrowed and is never decoded.
        if result.len() == 1_000_000 {
            return None;
        }
        result.push(field(&mut bytes)?);
    }
    Some(result)
}

fn message<'a>(items: &[Field<'a>], number: u64) -> Option<&'a [u8]> {
    let selected = items
        .iter()
        .filter(|f| f.number == number)
        .collect::<Vec<_>>();
    (selected.len() == 1 && selected[0].wire == 2).then(|| selected[0].bytes)
}

fn inspect_onnx(bytes: &[u8], output: Option<&str>) -> Option<Details> {
    let model = fields(bytes)?;
    let graph = fields(message(&model, 7)?)?;
    let tensors = graph
        .iter()
        .filter(|f| f.number == 5)
        .map(|f| tensor(f.bytes))
        .collect::<Option<Vec<_>>>();
    let mut details = Details::default();
    if let Some(tensors) = tensors
        && !graph.iter().any(|f| f.number == 15)
        && !has_subgraphs(&graph)?
    {
        details.precision = tensor_precision(&tensors);
        details.parameters = tensor_count(&tensors);
    }
    details.dimensions = output_dimension(&graph, output);
    Some(details)
}

struct Tensor<'a> {
    name: &'a [u8],
    shape: Vec<u64>,
    kind: u64,
}

fn tensor(bytes: &[u8]) -> Option<Tensor<'_>> {
    let items = fields(bytes)?;
    if items.iter().any(|f| f.number == 3) {
        return None;
    }
    let name = message(&items, 8)?;
    if name.is_empty() {
        return None;
    }
    let kind = items.iter().find(|f| f.number == 2)?.integer?;
    let mut shape = Vec::new();
    for item in items.iter().filter(|f| f.number == 1) {
        tensor_dimensions(item, &mut shape)?;
    }
    Some(Tensor { name, shape, kind })
}

fn tensor_dimensions(item: &Field<'_>, shape: &mut Vec<u64>) -> Option<()> {
    if !matches!(item.wire, 0 | 2) {
        return None;
    }
    if let Some(value) = item.integer {
        shape.push(value);
    } else {
        let mut packed = item.bytes;
        while !packed.is_empty() {
            if shape.len() >= 64 {
                return None;
            }
            shape.push(varint(&mut packed)?);
        }
    }
    if shape.len() > 64 || shape.iter().any(|n| *n > i64::MAX as u64) {
        return None;
    }
    Some(())
}

fn tensor_count(tensors: &[Tensor<'_>]) -> Option<u64> {
    if tensors.is_empty() {
        return None;
    }
    let mut unique = BTreeMap::new();
    for tensor in tensors {
        if let Some(previous) = unique.insert(tensor.name, (&tensor.shape, tensor.kind))
            && previous != (&tensor.shape, tensor.kind)
        {
            return None;
        }
    }
    unique.values().try_fold(0u64, |total, (shape, _)| {
        let elements = shape.iter().try_fold(1u64, |n, dim| n.checked_mul(*dim))?;
        total.checked_add(elements)
    })
}

fn tensor_precision(tensors: &[Tensor<'_>]) -> Option<String> {
    if tensors.is_empty() {
        return None;
    }
    let types = tensors
        .iter()
        .map(|t| type_name(t.kind))
        .collect::<Option<BTreeSet<_>>>()?;
    Some(types.into_iter().collect::<Vec<_>>().join(", "))
}

fn type_name(kind: u64) -> Option<&'static str> {
    const TYPES: &[&str] = &[
        "unknown",
        "float32",
        "uint8",
        "int8",
        "uint16",
        "int16",
        "int32",
        "int64",
        "string",
        "bool",
        "float16",
        "float64",
        "uint32",
        "uint64",
        "complex64",
        "complex128",
        "bfloat16",
        "float8e4m3fn",
        "float8e4m3fnuz",
        "float8e5m2",
        "float8e5m2fnuz",
        "uint4",
        "int4",
        "float4e2m1",
        "float8e8m0",
        "uint2",
        "int2",
        "float6e2m3",
        "float6e3m2",
    ];
    if kind == 0 {
        return None;
    }
    TYPES.get(usize::try_from(kind).ok()?).copied()
}

fn has_subgraphs(graph: &[Field<'_>]) -> Option<bool> {
    for node in graph.iter().filter(|f| f.number == 1) {
        for attribute in fields(node.bytes)?.iter().filter(|f| f.number == 5) {
            if fields(attribute.bytes)?
                .iter()
                .any(|f| matches!(f.number, 6 | 11))
            {
                return Some(true);
            }
        }
    }
    Some(false)
}

fn output_dimension(graph: &[Field<'_>], selected: Option<&str>) -> Option<u64> {
    let mut dimensions = BTreeSet::new();
    for output in graph.iter().filter(|f| f.number == 12) {
        let items = fields(output.bytes)?;
        let name = std::str::from_utf8(message(&items, 1)?).ok()?;
        if relevant_output(name, selected) {
            dimensions.insert(value_dimension(&items)?);
        }
    }
    (dimensions.len() == 1).then(|| *dimensions.first().unwrap())
}

fn relevant_output(name: &str, selected: Option<&str>) -> bool {
    selected.map_or_else(
        || {
            matches!(
                name,
                "last_hidden_state" | "sentence_embedding" | "token_embeddings"
            )
        },
        |key| key == name,
    )
}

fn value_dimension(items: &[Field<'_>]) -> Option<u64> {
    let kind = fields(message(items, 2)?)?;
    let tensor = fields(message(&kind, 1)?)?;
    let shape = fields(message(&tensor, 2)?)?;
    let dims = shape.iter().filter(|f| f.number == 1).collect::<Vec<_>>();
    if !(2..=3).contains(&dims.len()) {
        return None;
    }
    let last = fields(dims.last()?.bytes)?;
    let value = last.iter().find(|f| f.number == 1)?.integer?;
    (value > 0 && value <= i64::MAX as u64).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(number: u8, value: &[u8]) -> Vec<u8> {
        assert!(value.len() < 128);
        [vec![number * 8 + 2, value.len() as u8], value.to_vec()].concat()
    }
    fn fixture() -> Vec<u8> {
        let tensor = [vec![8, 2, 8, 3, 16, 1], bytes(8, b"weights")].concat();
        let scalar = [vec![16, 3], bytes(8, b"bias")].concat();
        let shape = [bytes(1, &[18, 1, b'b']), bytes(1, &[8, 12])].concat();
        let output = [
            bytes(1, b"sentence_embedding"),
            bytes(2, &bytes(1, &[vec![8, 1], bytes(2, &shape)].concat())),
        ]
        .concat();
        bytes(
            7,
            &[
                bytes(5, &tensor),
                bytes(5, &scalar),
                bytes(5, &tensor),
                bytes(12, &output),
            ]
            .concat(),
        )
    }
    #[test]
    fn initializer_stats_and_output() {
        // Deduplicate named initializers, include scalars, and read the static embedding axis.
        let details = inspect_onnx(&fixture(), None).unwrap();
        assert_eq!(details.parameters, Some(7));
        assert_eq!(details.precision.as_deref(), Some("float32, int8"));
        assert_eq!(details.dimensions, Some(12));
    }
    #[test]
    fn unsupported_stats_are_unknown() {
        // Sparse initializers and malformed/overflowing metadata must not produce guessed counts.
        let mut model = fields(&fixture()).unwrap()[0].bytes.to_vec();
        model.extend(bytes(15, &[]));
        assert_eq!(
            inspect_onnx(&bytes(7, &model), None).unwrap().parameters,
            None
        );
        assert!(inspect_onnx(&[58, 255], None).is_none());
        assert!(varint(&mut [255u8; 11].as_slice()).is_none());
        let tensor = [
            bytes(8, b"bad"),
            vec![16, 1],
            bytes(1, &[255, 255, 255, 255, 255, 255, 255, 255, 127, 3]),
        ]
        .concat();
        assert_eq!(
            inspect_onnx(&bytes(7, &bytes(5, &tensor)), None)
                .unwrap()
                .parameters,
            None
        );
    }
    #[test]
    fn token_metadata_ignores_sentinels() {
        // Tokenizer limits constrain model metadata; huge unset sentinels never become capacities.
        let model = |config: &[u8], tokenizer: &[u8]| {
            UserDefinedEmbeddingModel::new(
                vec![],
                fastembed::TokenizerFiles {
                    tokenizer_file: vec![],
                    special_tokens_map_file: vec![],
                    config_file: config.to_vec(),
                    tokenizer_config_file: tokenizer.to_vec(),
                },
            )
        };
        assert_eq!(
            inspect(
                &model(
                    br#"{"max_position_embeddings":512}"#,
                    br#"{"model_max_length":256}"#
                ),
                None
            )
            .tokens,
            Some(256)
        );
        assert_eq!(
            inspect(
                &model(br#"{"n_positions":2048}"#, br#"{"model_max_length":1e30}"#),
                None
            )
            .tokens,
            Some(2048)
        );
        assert_eq!(
            inspect(
                &model(
                    br#"{"max_position_embeddings":0}"#,
                    br#"{"model_max_length":-1}"#
                ),
                None
            )
            .tokens,
            None
        );
        assert_eq!(inspect(&model(b"invalid", b"{}"), None).tokens, None);
    }
    #[test]
    fn packed_shapes_and_future_types() {
        // Packed dimensions work, while an unknown future tensor type never receives a guessed name.
        let tensor = [bytes(8, b"packed"), vec![16, 99], bytes(1, &[2, 3])].concat();
        let details = inspect_onnx(&bytes(7, &bytes(5, &tensor)), None).unwrap();
        assert_eq!(details.parameters, Some(6));
        assert_eq!(details.precision, None);
        assert_eq!(details.dimensions, None);
        assert_eq!(
            inspect_onnx(&fixture(), Some("missing"))
                .unwrap()
                .dimensions,
            None
        );
    }
    #[test]
    fn tokenizer_truncation_limits_metadata() {
        // A declared tokenizer truncation limit takes precedence over larger positional capacity.
        let model = UserDefinedEmbeddingModel::new(
            vec![],
            fastembed::TokenizerFiles {
                tokenizer_file: br#"{"truncation":{"max_length":128}}"#.to_vec(),
                config_file: br#"{"max_position_embeddings":512}"#.to_vec(),
                tokenizer_config_file: br#"{"model_max_length":256}"#.to_vec(),
                special_tokens_map_file: vec![],
            },
        );
        assert_eq!(inspect(&model, None).tokens, Some(128));
    }
    #[test]
    fn conflicting_tensor_metadata_is_unknown() {
        // Conflicting named tensor types and subgraphs cannot yield a trustworthy complete count.
        let tensor = [bytes(8, b"duplicate"), vec![8, 2, 16, 1]].concat();
        let other = [bytes(8, b"duplicate"), vec![8, 2, 16, 3]].concat();
        let graph = [bytes(5, &tensor), bytes(5, &other)].concat();
        assert_eq!(
            inspect_onnx(&bytes(7, &graph), None).unwrap().parameters,
            None
        );
        let node = bytes(5, &bytes(6, &[]));
        let graph = [bytes(5, &tensor), bytes(1, &node)].concat();
        let details = inspect_onnx(&bytes(7, &graph), None).unwrap();
        assert_eq!(details.parameters, None);
        assert_eq!(details.precision, None);
    }
}
