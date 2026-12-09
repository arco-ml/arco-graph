//! Connector protocol 1, the tool side: `hello` and `encode`, one JSON object per line.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Result;
use crate::model::{Model, PASSAGE_PROMPT, QUERY_PROMPT};

const PROTOCOL: u64 = 1;
/// Largest number of texts in one `encode` request (arco-graphd sends 64).
pub const MAX_TEXTS: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Request {
    Hello { protocol: u64 },
    Encode { kind: Kind, texts: Vec<String> },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Query,
    Passage,
}

/// One conversation with arco-graphd. The model is loaded before it starts; a model that did
/// not load is reported in the opening reply, with no path or file content.
pub struct Session {
    model: std::result::Result<Model, String>,
}

impl Session {
    pub fn new(model: Result<Model>) -> Self {
        Self {
            model: model.map_err(|error| {
                eprintln!("arco-e5: {error}");
                "cannot load the E5 model".to_owned()
            }),
        }
    }

    /// The reply line to one request line.
    pub fn answer(&mut self, line: &[u8]) -> String {
        let reply = match serde_json::from_slice::<Request>(line) {
            Ok(Request::Hello { protocol }) => self.hello(protocol),
            Ok(Request::Encode { kind, texts }) => self.encode(&kind, &texts),
            Err(_) => Err("unknown or malformed request".to_owned()),
        };
        reply
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    fn hello(&self, protocol: u64) -> std::result::Result<Value, String> {
        if protocol != PROTOCOL {
            return Err(format!(
                "protocol {protocol} not supported, this tool speaks {PROTOCOL}"
            ));
        }
        let model = self.model.as_ref().map_err(Clone::clone)?;
        let namespace: String = model.namespace.iter().map(|b| format!("{b:02x}")).collect();
        Ok(json!({
            "protocol": PROTOCOL,
            "tool": "arco-e5",
            "version": env!("CARGO_PKG_VERSION"),
            "capabilities": ["encode"],
            "encode": { "dimension": model.dimension, "namespace": namespace },
        }))
    }

    fn encode(&self, kind: &Kind, texts: &[String]) -> std::result::Result<Value, String> {
        let model = self.model.as_ref().map_err(Clone::clone)?;
        if texts.len() > MAX_TEXTS {
            return Err(format!("at most {MAX_TEXTS} texts per request"));
        }
        let prompt = match kind {
            Kind::Query => QUERY_PROMPT,
            Kind::Passage => PASSAGE_PROMPT,
        };
        let vectors = model.encode_all(prompt, texts).map_err(|error| {
            // The cause can quote the texts: it goes to the tool's own stderr only.
            eprintln!("arco-e5: {error}");
            "inference failed".to_owned()
        })?;
        let vectors: Vec<String> = vectors
            .iter()
            .map(|v| STANDARD.encode(v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()))
            .collect();
        Ok(json!({ "vectors": vectors }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_without_model() -> Session {
        Session::new(Err("missing directory".into()))
    }

    #[test]
    fn requests_are_checked_before_the_model() {
        let mut session = session_without_model();
        assert_eq!(
            session.answer(b"not json"),
            r#"{"error":"unknown or malformed request"}"#
        );
        assert_eq!(
            session.answer(br#"{"rank":{}}"#),
            r#"{"error":"unknown or malformed request"}"#
        );
        assert!(
            session
                .answer(br#"{"hello":{"protocol":2}}"#)
                .contains("protocol 2 not supported")
        );
        // A model that did not load is said in a word, without its path.
        assert_eq!(
            session.answer(br#"{"hello":{"protocol":1}}"#),
            r#"{"error":"cannot load the E5 model"}"#
        );
        assert_eq!(
            session.answer(br#"{"encode":{"kind":"query","texts":["a"]}}"#),
            r#"{"error":"cannot load the E5 model"}"#
        );
    }
}

#[cfg(test)]
mod with_model {
    use super::*;

    #[test]
    fn hello_describes_the_model_and_encode_returns_one_vector_per_text() {
        let dir = tempfile::tempdir().unwrap();
        crate::model::tests::tiny_model(dir.path());
        let model = Model::load(dir.path()).unwrap();
        let (dimension, namespace) = (model.dimension, model.namespace);
        let mut session = Session::new(Ok(model));
        let hello: Value =
            serde_json::from_str(&session.answer(br#"{"hello":{"protocol":1}}"#)).unwrap();
        assert_eq!(hello["protocol"], 1);
        assert_eq!(hello["capabilities"], json!(["encode"]));
        assert_eq!(hello["encode"]["dimension"], dimension);
        let hex = hello["encode"]["namespace"].as_str().unwrap();
        assert_eq!(hex.len(), 64);
        assert_eq!(
            hex,
            namespace
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let reply: Value =
            serde_json::from_str(&session.answer(
                br#"{"encode":{"kind":"passage","texts":["invoice payment","dry storage"]}}"#,
            ))
            .unwrap();
        let vectors = reply["vectors"].as_array().unwrap();
        assert_eq!(vectors.len(), 2);
        for vector in vectors {
            assert_eq!(
                STANDARD.decode(vector.as_str().unwrap()).unwrap().len(),
                dimension * 4
            );
        }
        let query: Value = serde_json::from_str(
            &session.answer(br#"{"encode":{"kind":"query","texts":["invoice payment"]}}"#),
        )
        .unwrap();
        assert_ne!(query["vectors"][0], vectors[0]);
        let too_many =
            json!({"encode":{"kind":"query","texts":vec!["a"; MAX_TEXTS + 1]}}).to_string();
        assert!(
            session
                .answer(too_many.as_bytes())
                .contains("at most 256 texts")
        );
    }
}
