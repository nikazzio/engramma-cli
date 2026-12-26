//! Typed access to a TOML file. An error names the file, the line and the key,
//! never the value: a value can be private.
use crate::{Error, Result, log::sanitize};
use std::{cell::RefCell, ops::Range};
use toml_edit::{Document, Item, TableLike};

type Span = Option<Range<usize>>;

pub(super) struct Source<'a> {
    pub(super) name: &'a str,
    text: &'a str,
    unknown: RefCell<Vec<String>>,
}

impl<'a> Source<'a> {
    pub(super) fn new(name: &'a str, text: &'a str) -> Self {
        Self {
            name,
            text,
            unknown: RefCell::default(),
        }
    }

    pub(super) fn parse(&self) -> Result<Document<&'a str>> {
        Document::parse(self.text).map_err(|error| self.error(error.span(), error.message()))
    }

    fn place(&self, span: Span) -> String {
        span.map_or_else(
            || self.name.to_owned(),
            |span| {
                let before = self.text.bytes().take(span.start);
                let line = before.filter(|&byte| byte == b'\n').count() + 1;
                format!("{}, line {line}", self.name)
            },
        )
    }

    pub(super) fn error(&self, span: Span, message: &str) -> Error {
        Error::fail(format!("{}: {message}", self.place(span)))
    }

    /// Keys that this release does not know, each with its place.
    pub(super) fn into_unknown(self) -> Vec<String> {
        self.unknown.into_inner()
    }
}

/// A value and the key that leads to it.
pub(super) struct Node<'a> {
    source: &'a Source<'a>,
    path: String,
    span: Span,
    item: &'a Item,
}

impl<'a> Node<'a> {
    pub(super) fn error(&self, message: &str) -> Error {
        self.source
            .error(self.span.clone(), &format!("{}: {message}", self.path))
    }

    fn safe(&self, value: &'a str) -> Result<&'a str> {
        if value.contains(char::is_control) {
            return Err(self.error("control characters are not allowed"));
        }
        Ok(value)
    }

    pub(super) fn is_text(&self) -> bool {
        self.item.is_str()
    }

    /// A text that may be empty.
    pub(super) fn text(&self) -> Result<&'a str> {
        let value = self.item.as_str();
        self.safe(value.ok_or_else(|| self.error("needs a text in quotes"))?)
    }

    /// A text that a command can receive as an argument.
    pub(super) fn argument(&self) -> Result<&'a str> {
        let value = self.text()?;
        self.check(argument(value))?;
        Ok(value)
    }

    /// An argument without spaces.
    pub(super) fn word(&self) -> Result<&'a str> {
        let value = self.text()?;
        self.check(word(value))?;
        Ok(value)
    }

    pub(super) fn check(&self, result: std::result::Result<(), &str>) -> Result<()> {
        result.map_err(|message| self.error(message))
    }

    pub(super) fn flag(&self) -> Result<bool> {
        let value = self.item.as_bool();
        value.ok_or_else(|| self.error("needs true or false"))
    }

    pub(super) fn number(&self) -> Option<i64> {
        self.item.as_integer()
    }

    pub(super) fn texts(&self) -> Result<Vec<&'a str>> {
        let expected = || self.error("needs a list of texts, such as [\"one\", \"two\"]");
        self.item
            .as_array()
            .ok_or_else(expected)?
            .iter()
            .map(|value| self.safe(value.as_str().ok_or_else(expected)?))
            .collect()
    }

    pub(super) fn table(&self) -> Result<Table<'a>> {
        let entries = self.item.as_table_like();
        Ok(Table {
            source: self.source,
            path: self.path.clone(),
            span: self.span.clone(),
            entries: entries.ok_or_else(|| self.error("needs a table"))?,
        })
    }

    pub(super) fn tables(&self) -> Result<Vec<Table<'a>>> {
        let tables = self.item.as_array_of_tables();
        Ok(tables
            .ok_or_else(|| self.error(&format!("needs one [[{}]] table each", self.path)))?
            .iter()
            .map(|table| Table {
                source: self.source,
                path: self.path.clone(),
                span: table.span(),
                entries: table,
            })
            .collect())
    }
}

pub(super) fn argument(value: &str) -> std::result::Result<(), &'static str> {
    if value.is_empty() {
        Err("cannot be empty")
    } else if value.starts_with('-') {
        Err("cannot start with -")
    } else if value.contains(char::is_control) {
        Err("control characters are not allowed")
    } else {
        Ok(())
    }
}

pub(super) fn word(value: &str) -> std::result::Result<(), &'static str> {
    argument(value)?;
    if value.contains(char::is_whitespace) {
        return Err("cannot contain spaces");
    }
    Ok(())
}

pub(super) struct Table<'a> {
    source: &'a Source<'a>,
    path: String,
    span: Span,
    entries: &'a dyn TableLike,
}

impl<'a> Table<'a> {
    pub(super) fn root(source: &'a Source<'a>, document: &'a Document<&str>) -> Self {
        Self {
            source,
            path: String::new(),
            span: None,
            entries: document.as_table(),
        }
    }

    pub(super) fn error(&self, message: &str) -> Error {
        let message = if self.path.is_empty() {
            message.to_owned()
        } else {
            format!("{}: {message}", self.path)
        };
        self.source.error(self.span.clone(), &message)
    }

    pub(super) fn get(&self, key: &str) -> Option<Node<'a>> {
        let (key, item) = self.entries.get_key_value(key)?;
        let name = sanitize(key.get());
        Some(Node {
            source: self.source,
            path: if self.path.is_empty() {
                name
            } else {
                format!("{}.{name}", self.path)
            },
            span: key.span(),
            item,
        })
    }

    pub(super) fn required(&self, key: &str) -> Result<Node<'a>> {
        self.get(key)
            .ok_or_else(|| self.error(&format!("{key} is missing")))
    }

    pub(super) fn flag(&self, key: &str, default: bool) -> Result<bool> {
        self.get(key).map_or(Ok(default), |node| node.flag())
    }

    /// Every entry, in the order of the file.
    pub(super) fn entries(&self) -> impl Iterator<Item = (&'a str, Node<'a>)> {
        self.entries
            .iter()
            .filter_map(|(key, _)| Some((key, self.get(key)?)))
    }

    /// Takes note of the other keys. A release that knows them can have written them.
    pub(super) fn knows(&self, keys: &[&str]) {
        for (key, node) in self.entries() {
            if !keys.contains(&key) {
                let place = self.source.place(node.span);
                let message = format!("{place}: unknown key {}", node.path);
                self.source.unknown.borrow_mut().push(message);
            }
        }
    }
}
