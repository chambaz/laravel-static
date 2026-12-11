//! TOML (`+++`) and YAML (`---`) front matter.
use jiff::civil::Date;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{any::Any, collections::BTreeMap, fmt, sync::Arc};

/// The fields that Russet reads itself. All other fields are the data of the entry.
#[derive(Debug, Deserialize)]
pub(super) struct FrontMatter {
    pub title: String,
    pub description: Option<String>,
    #[serde(default, deserialize_with = "date")]
    pub date: Option<Date>,
    #[serde(default, deserialize_with = "date")]
    pub updated: Option<Date>,
    pub slug: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    pub template: Option<String>,
    /// All other fields.
    #[serde(flatten)]
    pub data: Map<String, Value>,
}

/// The front matter fields of an untyped collection that Russet does not read.
pub type Metadata = BTreeMap<String, Value>;

/// The data of an entry: a value of the type of its collection, and the same value as JSON.
#[derive(Clone)]
pub(crate) struct EntryData {
    value: Arc<dyn Any + Send + Sync>,
    json: Value,
}

impl EntryData {
    pub(crate) fn get<T: 'static>(&self) -> Option<&T> {
        self.value.downcast_ref()
    }
}

impl fmt::Debug for EntryData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.json.fmt(f)
    }
}

impl Serialize for EntryData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.json.serialize(serializer)
    }
}

/// Reads the data of an entry as the type of its collection.
#[derive(Clone, Copy)]
pub(crate) struct DataType {
    pub name: &'static str,
    pub parse: fn(Map<String, Value>) -> Result<EntryData, String>,
}

impl DataType {
    pub(crate) fn of<T>() -> Self
    where
        T: DeserializeOwned + Serialize + Send + Sync + 'static,
    {
        Self {
            name: std::any::type_name::<T>(),
            parse: |data| {
                let value: T = serde_json::from_value(Value::Object(data))
                    .map_err(|e| format!("front matter: {e}"))?;
                // Templates receive the typed value, with its defaults and renamed fields.
                let json = serde_json::to_value(&value).map_err(|e| e.to_string())?;
                Ok(EntryData {
                    value: Arc::new(value),
                    json,
                })
            },
        }
    }
}

impl fmt::Debug for DataType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// Reads a date, such as `2026-12-10`, or the date of a date-time, such as
/// `2026-12-10T09:30:00Z` or `2026-12-10 09:30`.
fn date<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Date>, D::Error> {
    let Some(value) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let day = match value.get(10..11) {
        Some("T" | "t" | " ") => &value[..10],
        _ => &value,
    };
    Date::strptime("%Y-%m-%d", day).map(Some).map_err(|_| {
        serde::de::Error::custom(format!(
            "invalid date {value:?}, expected a date such as 2026-12-10"
        ))
    })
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
            let value = if fence == "+++" {
                let table: toml::Table = toml::from_str(raw).map_err(|e| e.to_string())?;
                toml_to_json(toml::Value::Table(table))
            } else {
                // Empty YAML front matter has no fields.
                match raw.trim() {
                    "" => Value::Object(Map::new()),
                    // YAML 1.2 booleans: `yes` and `no` are strings, such as a title `No`.
                    raw => match serde_saphyr::from_str_with_options(
                        raw,
                        serde_saphyr::options! { strict_booleans: true },
                    )
                    .map_err(|e| e.to_string())?
                    {
                        Value::Null => Value::Object(Map::new()),
                        value => value,
                    },
                }
            };
            let matter = serde_json::from_value(value).map_err(|e| e.to_string())?;
            return Ok((matter, &source[end + line.len()..]));
        }
        end += line.len();
    }
    Err("unclosed front matter".into())
}

/// Converts TOML to JSON. A TOML date or date-time becomes a string, such as `"2020-01-02"`.
fn toml_to_json(value: toml::Value) -> Value {
    match value {
        toml::Value::String(text) => Value::String(text),
        toml::Value::Integer(number) => number.into(),
        toml::Value::Float(number) => {
            serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
        }
        toml::Value::Boolean(value) => value.into(),
        toml::Value::Datetime(date) => date.to_string().into(),
        toml::Value::Array(items) => items.into_iter().map(toml_to_json).collect(),
        toml::Value::Table(table) => Value::Object(
            table
                .into_iter()
                .map(|(key, value)| (key, toml_to_json(value)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date as ymd;

    #[test]
    fn reads_toml_with_native_dates() {
        let source = "+++\ntitle = \"Hello\"\ndate = 2020-01-02\nupdated = \"2020-02-03\"\ntags = [\"rust\"]\ncustom = 1\n\n[extra]\nauthor = \"Adam\"\nseen = [2021-03-04]\n+++\nBody\n+++\n";
        let (matter, body) = parse(source).unwrap();
        assert_eq!(matter.title, "Hello");
        assert_eq!(matter.date, Some(ymd(2020, 1, 2)));
        assert_eq!(matter.updated, Some(ymd(2020, 2, 3)));
        assert_eq!(matter.tags, ["rust"]);
        assert_eq!(matter.data["custom"], 1);
        assert_eq!(matter.data["extra"]["author"], "Adam");
        assert_eq!(matter.data["extra"]["seen"][0], "2021-03-04");
        assert!(!matter.data.contains_key("title"));
        assert_eq!(body, "Body\n+++\n");
    }

    #[test]
    fn reads_date_times_as_their_date() {
        for source in [
            "+++\ntitle = \"A\"\ndate = 2026-12-10T09:30:00Z\n+++\n",
            "+++\ntitle = \"A\"\ndate = 2026-12-10T09:30:00-08:00\n+++\n",
            "+++\ntitle = \"A\"\ndate = 2026-12-10 09:30:00\n+++\n",
            "---\ntitle: A\ndate: 2026-12-10T09:30:00Z\n---\n",
            "---\ntitle: A\ndate: \"2026-12-10 09:30\"\n---\n",
        ] {
            let (matter, _) = parse(source).unwrap();
            assert_eq!(matter.date, Some(ymd(2026, 12, 10)), "{source}");
        }
    }

    #[test]
    fn reads_yaml() {
        let source =
            "---\r\ntitle: Hello\r\ndate: 2020-01-02\r\ndraft: true\r\nslug: custom\r\n---\r\nBody";
        let (matter, body) = parse(source).unwrap();
        assert_eq!(matter.title, "Hello");
        assert_eq!(matter.date, Some(ymd(2020, 1, 2)));
        assert!(matter.draft);
        assert_eq!(matter.slug.as_deref(), Some("custom"));
        assert!(matter.data.is_empty());
        assert_eq!(body, "Body");
    }

    #[test]
    fn rejects_malformed_front_matter() {
        for (source, expected) in [
            ("No front matter", "expected TOML"),
            ("", "expected TOML"),
            ("---\ntitle: Hello\n", "unclosed"),
            ("+++\ntitle: Hello\n---\n", "unclosed"),
            ("---\n---\n", "title"),
            ("---\ndate: 2020-01-01\n---\n", "title"),
            ("+++\ntitle = \n+++\n", "TOML"),
            ("---\ntitle: Hello\ndate: tomorrow\n---\n", "invalid date"),
            ("---\n- a list\n---\n", "sequence"),
        ] {
            let error = parse(source).unwrap_err();
            assert!(error.contains(expected), "{source:?}: {error}");
        }
    }

    #[derive(Debug, Deserialize, Serialize, PartialEq)]
    struct Post {
        author: String,
        #[serde(default)]
        featured: bool,
    }

    #[test]
    fn typed_data_is_checked_and_keeps_defaults() {
        let parse = DataType::of::<Post>().parse;
        let mut data = Map::new();
        data.insert("author".into(), "Adam".into());
        let entry = parse(data).unwrap();
        assert_eq!(
            entry.get::<Post>(),
            Some(&Post {
                author: "Adam".into(),
                featured: false
            })
        );
        assert_eq!(entry.json["featured"], false);
        assert!(entry.get::<Metadata>().is_none());
        let error = parse(Map::new()).unwrap_err();
        assert!(error.contains("missing field `author`"), "{error}");
    }

    #[test]
    fn untyped_data_keeps_every_field() {
        let mut data = Map::new();
        data.insert("anything".into(), 1.into());
        let entry = (DataType::of::<Metadata>().parse)(data).unwrap();
        assert_eq!(entry.get::<Metadata>().unwrap()["anything"], 1);
    }
}
