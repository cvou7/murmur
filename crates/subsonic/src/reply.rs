//! Answers in the protocol's envelope, as JSON or XML.
//!
//! Every answer is built once as JSON. The XML form follows from it by the
//! protocol's own rule: plain values are attributes, objects are child
//! elements, lists repeat the element, and `value` is the element's text.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Map, Value};

use crate::params::Params;

/// The Subsonic version this server speaks.
pub const VERSION: &str = "1.16.1";

/// A failed request, with the protocol's own code.
#[derive(Debug, Clone, PartialEq)]
pub struct Fail {
    pub code: u32,
    pub message: String,
}

impl Fail {
    pub fn new(code: u32, message: impl Into<String>) -> Fail {
        Fail {
            code,
            message: message.into(),
        }
    }
    pub fn generic(message: impl Into<String>) -> Fail {
        Fail::new(0, message)
    }
    pub fn missing(param: &str) -> Fail {
        Fail::new(10, format!("Required parameter is missing: {param}"))
    }
    pub fn not_allowed(message: impl Into<String>) -> Fail {
        Fail::new(50, message)
    }
    pub fn not_found(what: &str) -> Fail {
        Fail::new(70, format!("{what} was not found"))
    }
}

/// What a method answers: nothing but "ok", or one named element.
pub type Answer = Result<Option<(&'static str, Value)>, Fail>;

enum Format {
    Xml,
    Json,
}

fn format_of(p: &Params) -> Format {
    match p.get("f") {
        Some("json") => Format::Json,
        // Never as a script: that would let any web page read the answers.
        // Only old web players used it, and phones have no need of it.
        Some("jsonp") => Format::Json,
        _ => Format::Xml,
    }
}

pub fn respond(p: &Params, answer: Answer) -> Response {
    let mut body = Map::new();
    body.insert(
        "status".into(),
        json!(if answer.is_ok() { "ok" } else { "failed" }),
    );
    body.insert("version".into(), json!(VERSION));
    body.insert("type".into(), json!("Murmur"));
    body.insert("serverVersion".into(), json!(env!("CARGO_PKG_VERSION")));
    body.insert("openSubsonic".into(), json!(true));
    match answer {
        Ok(Some((name, v))) => {
            body.insert(name.into(), v);
        }
        Ok(None) => {}
        Err(f) => {
            body.insert(
                "error".into(),
                json!({ "code": f.code, "message": f.message }),
            );
        }
    }
    let (kind, text) = match format_of(p) {
        Format::Json => (
            "application/json; charset=utf-8",
            json!({ "subsonic-response": body }).to_string(),
        ),
        Format::Xml => {
            let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
            body.insert("xmlns".into(), json!("http://subsonic.org/restapi"));
            element(&mut out, "subsonic-response", &Value::Object(body));
            ("text/xml; charset=utf-8", out)
        }
    };
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "no-store"),
        ],
        text,
    )
        .into_response()
}

/// As [`respond`], with an HTTP status too: for pictures and music, where an
/// app may look only at that.
pub fn respond_status(p: &Params, status: StatusCode, f: Fail) -> Response {
    let mut r = respond(p, Err(f));
    *r.status_mut() = status;
    r
}

fn plain(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            // Not allowed in XML at all.
            c if (c as u32) < 0x20 || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
}

fn element(out: &mut String, name: &str, v: &Value) {
    out.push('<');
    out.push_str(name);
    let Value::Object(map) = v else {
        out.push('>');
        escape(out, &plain(v).unwrap_or_default());
        out.push_str(&format!("</{name}>"));
        return;
    };
    let mut inner = String::new();
    for (k, v) in map {
        match v {
            Value::Null => {}
            Value::Object(_) => element(&mut inner, k, v),
            Value::Array(items) => {
                for i in items {
                    element(&mut inner, k, i);
                }
            }
            v => {
                let text = plain(v).unwrap_or_default();
                if k == "value" {
                    escape(&mut inner, &text);
                } else {
                    out.push_str(&format!(" {k}=\""));
                    escape(out, &text);
                    out.push('"');
                }
            }
        }
    }
    if inner.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        out.push_str(&inner);
        out.push_str(&format!("</{name}>"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_follows_the_protocols_shape() {
        let mut out = String::new();
        element(
            &mut out,
            "album",
            &json!({
                "id": "al-1", "name": "Rock & \"Roll\" <1>\u{1}", "songCount": 2, "none": null,
                "song": [{ "id": "tr-1", "isDir": false }, { "id": "tr-2" }],
                "genre": { "songCount": 3, "value": "R&B" },
                "versions": [1, 2],
            }),
        );
        assert_eq!(
            out,
            "<album id=\"al-1\" name=\"Rock &amp; &quot;Roll&quot; &lt;1&gt;\" songCount=\"2\">\
             <genre songCount=\"3\">R&amp;B</genre>\
             <song id=\"tr-1\" isDir=\"false\"/><song id=\"tr-2\"/>\
             <versions>1</versions><versions>2</versions></album>"
        );
    }

    #[test]
    fn never_answers_as_a_script() {
        let p = Params::parse(Some("f=jsonp&callback=cb1"), None);
        assert!(matches!(format_of(&p), Format::Json));
    }
}
