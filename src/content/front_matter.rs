//! TOML (`+++`) and YAML (`---`) front matter.
use chrono::NaiveDate;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
pub(super) struct FrontMatter {
    pub title: String,
    pub description: Option<String>,
    pub date: Option<NaiveDate>,
    pub updated: Option<NaiveDate>,
    pub slug: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    pub template: Option<String>,
    #[serde(default)]
    pub extra: BTreeMap<String, serde_json::Value>,
    #[serde(flatten)]
    pub rest: BTreeMap<String, serde_json::Value>,
}

/// Splits a content file into its front matter and its Markdown body.
pub(super) fn parse(source: &str) -> Result<(FrontMatter, &str), String> {
    let mut lines = source.split_inclusive('\n');
    let fence = lines.next().unwrap_or("").trim();
    if fence != "+++" && fence != "---" {
        return Err("expected TOML (+++) or YAML (---) front matter".into());
    }
    let start = source.len() - lines.clone().map(str::len).sum::<usize>();
    let mut end = start;
    for line in lines {
        if line.trim() == fence {
            let raw = &source[start..end];
            let matter = if fence == "+++" {
                parse_toml(raw)?
            } else {
                serde_yaml_ng::from_str(raw).map_err(|e| e.to_string())?
            };
            return Ok((matter, &source[end + line.len()..]));
        }
        end += line.len();
    }
    Err("unclosed front matter".into())
}

fn parse_toml(raw: &str) -> Result<FrontMatter, String> {
    let mut data: toml::Table = toml::from_str(raw).map_err(|e| e.to_string())?;
    // TOML has a native date type. Serde reads `NaiveDate` from a string.
    for key in ["date", "updated"] {
        if let Some(toml::Value::Datetime(date)) = data.get(key) {
            data.insert(key.into(), toml::Value::String(date.to_string()));
        }
    }
    data.try_into().map_err(|e: toml::de::Error| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_toml_with_native_dates() {
        let source = "+++\ntitle = \"Hello\"\ndate = 2020-01-02\nupdated = \"2020-02-03\"\ntags = [\"rust\"]\ncustom = 1\n\n[extra]\nauthor = \"Adam\"\n+++\nBody\n+++\n";
        let (matter, body) = parse(source).unwrap();
        assert_eq!(matter.title, "Hello");
        assert_eq!(matter.date, NaiveDate::from_ymd_opt(2020, 1, 2));
        assert_eq!(matter.updated, NaiveDate::from_ymd_opt(2020, 2, 3));
        assert_eq!(matter.tags, ["rust"]);
        assert_eq!(matter.rest["custom"], 1);
        assert_eq!(matter.extra["author"], "Adam");
        assert_eq!(body, "Body\n+++\n");
    }

    #[test]
    fn reads_yaml() {
        let source =
            "---\r\ntitle: Hello\r\ndate: 2020-01-02\r\ndraft: true\r\nslug: custom\r\n---\r\nBody";
        let (matter, body) = parse(source).unwrap();
        assert_eq!(matter.title, "Hello");
        assert_eq!(matter.date, NaiveDate::from_ymd_opt(2020, 1, 2));
        assert!(matter.draft);
        assert_eq!(matter.slug.as_deref(), Some("custom"));
        assert_eq!(body, "Body");
    }

    #[test]
    fn rejects_malformed_front_matter() {
        for (source, expected) in [
            ("No front matter", "expected TOML"),
            ("", "expected TOML"),
            ("---\ntitle: Hello\n", "unclosed"),
            ("+++\ntitle: Hello\n---\n", "unclosed"),
            ("---\ndate: 2020-01-01\n---\n", "title"),
            ("+++\ntitle = \n+++\n", "TOML"),
            ("---\ntitle: Hello\ndate: tomorrow\n---\n", "date"),
        ] {
            let error = parse(source).unwrap_err();
            assert!(error.contains(expected), "{source:?}: {error}");
        }
    }
}
