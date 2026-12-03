//! Canonical provider-neutral embedding HTTP request/response envelope.
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Prepare the standard embedding body without credentials.
pub(super) fn request_body(
    model: &str,
    texts: &[String],
    dimensions: Option<usize>,
    parameters: &BTreeMap<String, Value>,
    float_encoding: bool,
) -> Value {
    let mut body = json!({"model":model,"input":request_input(texts)});
    if float_encoding {
        body["encoding_format"] = json!("float");
    }
    if let Some(dimensions) = dimensions {
        body["dimensions"] = json!(dimensions);
    }
    for (key, value) in parameters {
        body[key] = value.clone();
    }
    body
}

/// Uses a bare string for one text and an array for several texts.
fn request_input(texts: &[String]) -> Value {
    if texts.len() == 1 {
        json!(texts[0])
    } else {
        json!(texts)
    }
}

/// Validate response count and restore input order from optional OpenAI-compatible indices.
pub(super) fn api_vectors(body: &Value, expected: usize) -> Result<Vec<Vec<f32>>, String> {
    let entries = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(invalid_response)?;
    if entries.len() != expected {
        return Err(invalid_response());
    }
    let indexed = entries.iter().any(|entry| entry.get("index").is_some());
    let mut vectors = vec![None; expected];
    for (position, entry) in entries.iter().enumerate() {
        let index = response_index(entry, position, indexed, expected)?;
        if vectors[index].is_some() {
            return Err(invalid_response());
        }
        vectors[index] = Some(numeric_vector(
            entry.get("embedding").ok_or_else(invalid_response)?,
        )?);
    }
    vectors
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(invalid_response)
}

/// Decode an ordered list of vectors used by Ollama and batch CLI adapters.
pub(super) fn ordered_vectors(body: &Value, expected: usize) -> Result<Vec<Vec<f32>>, String> {
    let values = body
        .get("embeddings")
        .and_then(Value::as_array)
        .ok_or_else(invalid_response)?;
    if values.len() != expected {
        return Err(invalid_response());
    }
    values.iter().map(numeric_vector).collect()
}

fn response_index(
    entry: &Value,
    position: usize,
    indexed: bool,
    expected: usize,
) -> Result<usize, String> {
    if !indexed {
        return Ok(position);
    }
    entry
        .get("index")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .filter(|index| *index < expected)
        .ok_or_else(invalid_response)
}

fn numeric_vector(value: &Value) -> Result<Vec<f32>, String> {
    let values = value
        .as_array()
        .filter(|values| !values.is_empty())
        .ok_or_else(invalid_response)?;
    values
        .iter()
        .map(|value| {
            value
                .as_f64()
                .map(|value| value as f32)
                .filter(|value| value.is_finite())
                .ok_or_else(invalid_response)
        })
        .collect()
}

fn invalid_response() -> String {
    "The embedding response has missing, extra, duplicated, or invalid vectors. Check the provider's response schema, indices, and output dimensions.".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_api_response_must_cover_every_input_exactly_once() {
        // Duplicate, partial, missing, mixed and extra indices cannot associate vectors to skills.
        for body in [
            json!({"data":[{"index":0,"embedding":[1.0]},{"index":0,"embedding":[2.0]}]}),
            json!({"data":[{"index":0,"embedding":[1.0]},{"embedding":[2.0]}]}),
            json!({"data":[{"index":2,"embedding":[1.0]},{"index":0,"embedding":[2.0]}]}),
            json!({"data":[{"embedding":[1.0]}]}),
            json!({"data":[{"embedding":[1.0]},{"embedding":[2.0]},{"embedding":[3.0]}]}),
            json!({"data":[{"embedding":["secret"]},{"embedding":[2.0]}]}),
            json!({"data":[{"embedding":[1e300]},{"embedding":[2.0]}]}),
        ] {
            assert!(api_vectors(&body, 2).is_err());
        }
        assert_eq!(
            api_vectors(
                &json!({"data":[{"index":1,"embedding":[2.0]},{"index":0,"embedding":[1.0]}]}),
                2
            )
            .unwrap(),
            vec![vec![1.0], vec![2.0]]
        );
        assert_eq!(
            api_vectors(
                &json!({"data":[{"embedding":[1.0]},{"embedding":[2.0]}]}),
                2
            )
            .unwrap(),
            vec![vec![1.0], vec![2.0]]
        );
    }
}

#[cfg(test)]
mod request_body_tests {
    use super::*;

    fn texts(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn helper_request_input_uses_a_string_for_one_text_only() {
        assert_eq!(request_input(&texts(&["a"])), json!("a"));
        assert_eq!(request_input(&texts(&["a", "b"])), json!(["a", "b"]));
    }

    #[test]
    fn single_text_body_has_only_model_and_plain_input() {
        let body = request_body("m", &texts(&["a"]), None, &BTreeMap::new(), false);
        assert_eq!(body.to_string(), r#"{"input":"a","model":"m"}"#);
    }

    #[test]
    fn several_texts_body_uses_an_input_array() {
        let body = request_body("m", &texts(&["a", "b"]), None, &BTreeMap::new(), false);
        assert_eq!(body.to_string(), r#"{"input":["a","b"],"model":"m"}"#);
    }

    #[test]
    fn empty_text_list_body_uses_an_empty_input_array() {
        let body = request_body("m", &[], None, &BTreeMap::new(), false);
        assert_eq!(body.to_string(), r#"{"input":[],"model":"m"}"#);
    }

    #[test]
    fn float_encoding_adds_float_encoding_format() {
        let body = request_body("m", &texts(&["a"]), None, &BTreeMap::new(), true);
        assert_eq!(
            body.to_string(),
            r#"{"encoding_format":"float","input":"a","model":"m"}"#
        );
    }

    #[test]
    fn dimensions_are_added_when_present() {
        let body = request_body("m", &texts(&["a"]), Some(3), &BTreeMap::new(), false);
        assert_eq!(
            body.to_string(),
            r#"{"dimensions":3,"input":"a","model":"m"}"#
        );
    }

    #[test]
    fn parameters_are_merged_and_can_replace_the_model() {
        let mut parameters = BTreeMap::new();
        parameters.insert("task".to_owned(), json!("doc"));
        parameters.insert("model".to_owned(), json!("other"));
        let body = request_body("m", &texts(&["a"]), None, &parameters, false);
        assert_eq!(
            body.to_string(),
            r#"{"input":"a","model":"other","task":"doc"}"#
        );
    }

    #[test]
    fn parameters_replace_dimensions_and_encoding_format() {
        let mut parameters = BTreeMap::new();
        parameters.insert("dimensions".to_owned(), json!(9));
        parameters.insert("encoding_format".to_owned(), json!("int8"));
        let body = request_body("m", &texts(&["a"]), Some(3), &parameters, true);
        assert_eq!(
            body.to_string(),
            r#"{"dimensions":9,"encoding_format":"int8","input":"a","model":"m"}"#
        );
    }
}
