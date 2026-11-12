//! Parses finder requests and formats protocol error responses.

use serde_json::Value;

use crate::{errors, preprocess};

/// A validated semantic search request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The query exactly as supplied by the caller.
    pub query: String,
    /// The maximum number of results to return.
    pub top_n: usize,
    /// Whether the caller requested diagnostic output.
    pub debug: bool,
    /// Whether this call requests prepared input for a host embedding function.
    pub prepare: bool,
    /// Optional query vector and the embedding space asserted by the caller.
    pub external_embedding: Option<ExternalEmbedding>,
}

/// A numeric query embedding supplied by the session's embedding function.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalEmbedding {
    /// Vector produced from the exact prepared query input.
    pub vector: Vec<f32>,
    /// Identity returned by skill_prepare_query for this index.
    pub parameters: Value,
}

/// Parses one JSON search request, applying `default` when `top_n` is omitted.
pub fn parse_json(input: &str, default: usize) -> Result<Request, String> {
    let request: Value =
        serde_json::from_str(input).map_err(|error| errors::invalid_json(&error.to_string()))?;
    let Some(fields) = request.as_object() else {
        return Err(errors::invalid_json("expected one JSON object"));
    };

    let Some(query) = fields.get("query") else {
        return Err(errors::MISSING_QUERY.to_owned());
    };
    let Some(query) = query.as_str() else {
        return Err("The \"query\" field must be a string. Send a text query, for example {\"query\": \"code review\"}.".to_owned());
    };
    validate_query(query)?;
    let prepare = validate_tool(fields.get("tool"))?;
    let external_embedding = parse_embedding(fields, prepare)?;
    let top_n = parse_top_n(fields.get("top_n"), default)?;
    let debug = parse_json_debug(fields.get("debug"))?;

    Ok(Request {
        query: query.to_owned(),
        top_n,
        debug,
        prepare,
        external_embedding,
    })
}

/// Parses an optional `search` command followed by a query and optional result limit.
pub fn parse_command(args: &[String], default: usize) -> Result<Request, String> {
    let command_args = if args.first().is_some_and(|arg| arg == "search") {
        &args[1..]
    } else {
        args
    };
    let (query_parts, top_n, debug) = parse_command_arguments(command_args, default)?;
    if query_parts.is_empty() {
        return Err(errors::NO_COMMAND_QUERY.to_owned());
    }
    let query = query_parts.join(" ");
    validate_query(&query)?;

    Ok(Request {
        query,
        top_n,
        debug,
        prepare: false,
        external_embedding: None,
    })
}

/// Serializes a one-field JSON error response without appending a newline.
pub fn error_response(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

fn validate_query(query: &str) -> Result<(), String> {
    let normalized = preprocess::normalize(query);
    if normalized.chars().any(char::is_alphanumeric) {
        Ok(())
    } else {
        Err(errors::EMPTY_QUERY.to_owned())
    }
}

fn validate_tool(tool: Option<&Value>) -> Result<bool, String> {
    let Some(tool) = tool else {
        return Ok(false);
    };
    if tool.as_str() == Some("skill_search") {
        return Ok(false);
    }
    if tool.as_str() == Some("skill_prepare_query") {
        return Ok(true);
    }
    let value = tool
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| tool.to_string());
    Err(errors::unknown_tool(&value))
}

fn parse_top_n(value: Option<&Value>, default: usize) -> Result<usize, String> {
    let Some(value) = value else {
        return Ok(default);
    };
    let Some(count) = value.as_u64().filter(|count| (1..=100).contains(count)) else {
        return Err(errors::top_n(value, default));
    };
    Ok(count as usize)
}

fn parse_json_debug(value: Option<&Value>) -> Result<bool, String> {
    let Some(value) = value else {
        return Ok(false);
    };
    value.as_bool().ok_or_else(|| {
        "The \"debug\" field must be a boolean. Set it to true or false, or leave it out."
            .to_owned()
    })
}

fn parse_command_arguments(
    args: &[String],
    default: usize,
) -> Result<(Vec<String>, usize, bool), String> {
    let mut query_parts = Vec::new();
    let mut top_n = None;
    let mut debug = false;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--top-n" if top_n.is_none() => {
                let value = args.get(index + 1).map(String::as_str);
                top_n = Some(parse_command_top_n(value, default)?);
                index += 2;
            }
            "--debug" if !debug => {
                debug = true;
                index += 1;
            }
            "--debug" => return Err(duplicate_debug_error()),
            argument if argument.starts_with('-') => return Err(unknown_argument(argument)),
            _ => {
                query_parts.push(args[index].clone());
                index += 1;
            }
        }
    }

    Ok((query_parts, top_n.unwrap_or(default), debug))
}

fn parse_command_top_n(value: Option<&str>, default: usize) -> Result<usize, String> {
    let parsed = value
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .unwrap_or_else(|| value.map_or(Value::Null, |raw| Value::String(raw.to_owned())));
    parse_top_n(Some(&parsed), default)
}

fn unknown_argument(argument: &str) -> String {
    format!(
        "The command argument {argument} is not supported. Run: skill-finder search \"code review\" [--top-n N], or send a JSON request on standard input."
    )
}

fn duplicate_debug_error() -> String {
    "The --debug flag was provided more than once. Use it only once to enable debug output, or omit it to disable debug output.".to_owned()
}

fn parse_embedding(
    fields: &serde_json::Map<String, Value>,
    prepare: bool,
) -> Result<Option<ExternalEmbedding>, String> {
    let Some(value) = fields.get("embedding") else {
        if fields.contains_key("embedding_parameters") {
            return Err("Embedding identity was supplied without a vector. Supply embedding and embedding_parameters together for skill_search.".into());
        }
        return Ok(None);
    };
    if prepare {
        return Err("skill_prepare_query does not accept an embedding. Prepare the input first, then call skill_search with the resulting vector.".into());
    }
    let parameters = fields.get("embedding_parameters").filter(|value| value.is_object())
        .ok_or_else(|| "The embedding identity is missing or invalid. Supply embedding_parameters unchanged from skill_prepare_query.".to_owned())?;
    let values = value.as_array().filter(|values| !values.is_empty())
        .ok_or_else(|| "The embedding must be a nonempty numeric array. Use the vector returned by the session embedding function.".to_owned())?;
    let vector = values.iter().map(|value| {
        value.as_f64().map(|value| value as f32).filter(|value| value.is_finite())
            .ok_or_else(|| "The embedding contains an invalid number. Supply finite numeric values from the session embedding function.".to_owned())
    }).collect::<Result<Vec<_>, _>>()?;
    if vector.iter().all(|value| *value == 0.0) {
        return Err("The embedding has zero magnitude. Obtain a nonzero vector from the configured embedding encoder.".into());
    }
    Ok(Some(ExternalEmbedding {
        vector,
        parameters: parameters.clone(),
    }))
}
