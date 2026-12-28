//! A Claude transcript's record with only what the engine reads of it. A record can hold megabytes (a screenshot, a file's
//! whole text before an edit): what isn't named here is passed over without being copied, and the texts that are read
//! point into the line. A field of another kind than expected reads as missing; it never spoils the record.

use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

/// The visitor methods of the kinds a type has no use for.
macro_rules! unread {
    ($($kind:ident)*) => { $(unread!(@$kind);)* };
    (@bool) => {
        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
    };
    (@number) => {
        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
    };
    (@text) => {
        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
    };
    (@null) => {
        fn visit_unit<E>(self) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
        fn visit_none<E>(self) -> Result<Self::Value, E> { Ok(Self::Value::default()) }
    };
    (@list) => {
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            while a.next_element::<IgnoredAny>()?.is_some() {}
            Ok(Self::Value::default())
        }
    };
    (@object) => {
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(Self::Value::default())
        }
    };
}

fn expecting(f: &mut fmt::Formatter) -> fmt::Result {
    f.write_str("any JSON value")
}

/// A text.
#[derive(Clone, Debug, Default)]
pub struct Str<'a>(Option<Cow<'a, str>>);

impl Str<'_> {
    pub fn get(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

impl<'a> From<&'a str> for Str<'a> {
    fn from(s: &'a str) -> Self {
        Str(Some(Cow::Borrowed(s)))
    }
}

impl<'a> From<Option<&'a str>> for Str<'a> {
    fn from(s: Option<&'a str>) -> Self {
        Str(s.map(Cow::Borrowed))
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Str<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Str<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Str<'de>, E> {
                Ok(Str(Some(Cow::Borrowed(s))))
            }
            fn visit_str<E>(self, s: &str) -> Result<Str<'de>, E> {
                Ok(Str(Some(Cow::Owned(s.to_owned()))))
            }
            unread!(bool number null list object);
        }
        d.deserialize_any(V)
    }
}

/// A number (none: `None`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Num(pub Option<f64>);

impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Num;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_i64<E>(self, n: i64) -> Result<Num, E> {
                Ok(Num(Some(n as f64)))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Num, E> {
                Ok(Num(Some(n as f64)))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Num, E> {
                Ok(Num(Some(n)))
            }
            unread!(bool text null list object);
        }
        d.deserialize_any(V)
    }
}

/// A whole number, 0 when it is none.
#[derive(Clone, Copy, Debug, Default)]
pub struct Int(pub i64);

impl<'de> Deserialize<'de> for Int {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Int;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_i64<E>(self, n: i64) -> Result<Int, E> {
                Ok(Int(n))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Int, E> {
                Ok(Int(i64::try_from(n).unwrap_or(i64::MAX)))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Int, E> {
                Ok(Int(n as i64))
            }
            unread!(bool text null list object);
        }
        d.deserialize_any(V)
    }
}

/// Whether the value is `true`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Yes(pub bool);

impl<'de> Deserialize<'de> for Yes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Yes;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_bool<E>(self, b: bool) -> Result<Yes, E> {
                Ok(Yes(b))
            }
            unread!(number text null list object);
        }
        d.deserialize_any(V)
    }
}

/// A value as a label shows it: a text or a number (`None`: null or missing; empty: another kind).
#[derive(Clone, Debug, Default)]
pub struct Plain(pub Option<String>);

impl<'de> Deserialize<'de> for Plain {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Plain;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_bool<E>(self, b: bool) -> Result<Plain, E> {
                Ok(Plain(Some(b.to_string())))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Plain, E> {
                Ok(Plain(Some(n.to_string())))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Plain, E> {
                Ok(Plain(Some(n.to_string())))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Plain, E> {
                Ok(Plain(Some(n.to_string())))
            }
            fn visit_str<E>(self, s: &str) -> Result<Plain, E> {
                Ok(Plain(Some(s.to_owned())))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Plain, A::Error> {
                while a.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Plain(Some(String::new())))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Plain, A::Error> {
                while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Plain(Some(String::new())))
            }
            unread!(null);
        }
        d.deserialize_any(V)
    }
}

/// Whether there is a value at all (not null).
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen(pub bool);

impl<'de> Deserialize<'de> for Seen {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Seen(Option::<IgnoredAny>::deserialize(d)?.is_some()))
    }
}

/// How many items a list has (`None`: not a list).
#[derive(Clone, Copy, Debug, Default)]
pub struct Count(pub Option<usize>);

impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Count;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Count, A::Error> {
                let mut n = 0;
                while a.next_element::<IgnoredAny>()?.is_some() {
                    n += 1;
                }
                Ok(Count(Some(n)))
            }
            unread!(bool number text null object);
        }
        d.deserialize_any(V)
    }
}

/// An object (`None`: another kind).
#[derive(Clone, Debug)]
pub struct Obj<T>(pub Option<T>);

impl<T> Default for Obj<T> {
    fn default() -> Self {
        Obj(None)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Obj<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Obj<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<Obj<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(a)).map(|v| Obj(Some(v)))
            }
            unread!(bool number text null list);
        }
        d.deserialize_any(V(PhantomData))
    }
}

/// A list (`None`: another kind).
#[derive(Clone, Debug)]
pub struct List<T>(pub Option<Vec<T>>);

impl<T> Default for List<T> {
    fn default() -> Self {
        List(None)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for List<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = List<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<List<T>, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = a.next_element()? {
                    out.push(v);
                }
                Ok(List(Some(out)))
            }
            unread!(bool number text null object);
        }
        d.deserialize_any(V(PhantomData))
    }
}

/// A message's content: a text, or its blocks.
#[derive(Clone, Debug, Default)]
pub enum Content<'a> {
    #[default]
    None,
    Text(Cow<'a, str>),
    Blocks(Vec<Obj<Block<'a>>>),
}

impl<'a> Content<'a> {
    pub fn blocks(&self) -> impl Iterator<Item = &Block<'a>> {
        let list: &[Obj<Block<'a>>] = if let Content::Blocks(b) = self { b } else { &[] };
        list.iter().filter_map(|b| b.0.as_ref())
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Content<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Content<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                expecting(f)
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Content<'de>, E> {
                Ok(Content::Text(Cow::Borrowed(s)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Content<'de>, E> {
                Ok(Content::Text(Cow::Owned(s.to_owned())))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Content<'de>, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = a.next_element()? {
                    out.push(v);
                }
                Ok(Content::Blocks(out))
            }
            unread!(bool number null object);
        }
        d.deserialize_any(V)
    }
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase", bound(deserialize = "'de: 'a"))]
pub struct Record<'a> {
    pub session_id: Str<'a>,
    pub uuid: Str<'a>,
    pub timestamp: Str<'a>,
    pub is_sidechain: Yes,
    pub agent_id: Str<'a>,
    pub cwd: Str<'a>,
    pub git_branch: Str<'a>,
    #[serde(rename = "type")]
    pub kind: Str<'a>,
    pub subtype: Str<'a>,
    pub ai_title: Str<'a>,
    pub custom_title: Str<'a>,
    pub last_prompt: Str<'a>,
    pub effort: Str<'a>,
    pub is_api_error_message: Yes,
    pub error: Str<'a>,
    pub is_meta: Yes,
    pub level: Str<'a>,
    pub content: Str<'a>,
    pub duration_ms: Num,
    pub message: Obj<Message<'a>>,
    pub tool_use_result: Obj<ToolResult<'a>>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct Message<'a> {
    pub id: Str<'a>,
    pub model: Str<'a>,
    pub stop_reason: Str<'a>,
    pub usage: Obj<Usage<'a>>,
    pub content: Content<'a>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct Usage<'a> {
    pub input_tokens: Int,
    pub output_tokens: Int,
    pub cache_read_input_tokens: Int,
    pub cache_creation_input_tokens: Int,
    pub cache_creation: Obj<CacheCreation>,
    pub speed: Str<'a>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct CacheCreation {
    pub ephemeral_1h_input_tokens: Int,
}

/// A block of a message: a text, a tool's call or its result (the result's own content isn't read).
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct Block<'a> {
    #[serde(rename = "type")]
    pub kind: Str<'a>,
    pub id: Str<'a>,
    pub name: Str<'a>,
    pub text: Str<'a>,
    pub tool_use_id: Str<'a>,
    pub is_error: Yes,
    pub input: Obj<Input<'a>>,
}

/// What a tool was called with, as far as a label, a file or a command is made of it.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct Input<'a> {
    pub query: Str<'a>,
    pub url: Str<'a>,
    pub file_path: Str<'a>,
    pub notebook_path: Str<'a>,
    pub path: Str<'a>,
    pub glob: Str<'a>,
    pub pattern: Str<'a>,
    pub description: Str<'a>,
    pub command: Str<'a>,
    pub subagent_type: Str<'a>,
    pub skill: Str<'a>,
    pub name: Str<'a>,
    #[serde(rename = "scriptPath")]
    pub script_path: Str<'a>,
    pub to: Str<'a>,
    pub action: Str<'a>,
    pub todos: Count,
    pub actions: Count,
    pub questions: List<Obj<Question<'a>>>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct Question<'a> {
    pub question: Str<'a>,
}

/// `toolUseResult`: a web fetch's or search's outcome, a subagent's end.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase", bound(deserialize = "'de: 'a"))]
pub struct ToolResult<'a> {
    pub url: Seen,
    pub code: Plain,
    pub bytes: Int,
    pub query: Seen,
    pub results: List<Obj<SearchPart<'a>>>,
    pub agent_id: Str<'a>,
    pub status: Str<'a>,
    pub description: Str<'a>,
    pub resolved_model: Str<'a>,
    pub interrupted: Yes,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct SearchPart<'a> {
    pub content: List<Obj<Link<'a>>>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, bound(deserialize = "'de: 'a"))]
pub struct Link<'a> {
    pub url: Str<'a>,
}

/// What the chats list reads of a record.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase", bound(deserialize = "'de: 'a"))]
pub struct ListRecord<'a> {
    pub custom_title: Str<'a>,
    pub ai_title: Str<'a>,
    pub last_prompt: Str<'a>,
    pub cwd: Str<'a>,
}
