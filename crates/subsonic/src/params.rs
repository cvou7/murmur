//! A request's parameters, from the address and from a form body. The same
//! name can come many times (`songId=…&songId=…`).

#[derive(Debug, Default, Clone)]
pub struct Params(Vec<(String, String)>);

impl Params {
    pub fn parse(query: Option<&str>, form: Option<&[u8]>) -> Params {
        let mut all: Vec<(String, String)> = Vec::new();
        for part in [query.map(str::as_bytes), form].into_iter().flatten() {
            all.extend(url::form_urlencoded::parse(part).into_owned());
        }
        Params(all)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Every value given for `name`, in order.
    pub fn all(&self, name: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn num(&self, name: &str) -> Option<i64> {
        self.get(name)?.trim().parse().ok()
    }

    /// How many to return: at least none, at most `max`.
    pub fn count(&self, name: &str, default: usize, max: usize) -> usize {
        self.num(name)
            .map(|n| n.max(0) as usize)
            .unwrap_or(default)
            .min(max)
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        match self.get(name)?.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_and_form_together_with_repeats() {
        let p = Params::parse(
            Some("u=me&songId=tr-1&songId=tr-2&name=a%20b+c"),
            Some(b"songId=tr-3&size=-4"),
        );
        assert_eq!(p.all("songId"), ["tr-1", "tr-2", "tr-3"]);
        assert_eq!(p.get("name"), Some("a b c"));
        assert_eq!(p.count("size", 10, 500), 0);
        assert_eq!(p.count("none", 10, 500), 10);
    }
}
