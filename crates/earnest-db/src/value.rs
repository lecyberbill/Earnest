//! `Value` : type dynamique déterministe + codage binaire LE.
//!
//! Format binaire (déterministe) : tag `u8`
//! 0=Null, 1=Bool(u8), 2=Int(i64 LE), 3=Float(f64 bits LE),
//! 4=Str(u32 len LE + utf8), 5=Bytes(u32 len + octets),
//! 6=Array(u32 count + éléments), 7=Object(u32 count + [u32 key_len + key + value]*).

use std::collections::BTreeMap;
use std::fmt;

/// Valeur dynamique d'earnest-db.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Valeur absente.
    Null,
    /// Booléen.
    Bool(bool),
    /// Entier 64 bits.
    Int(i64),
    /// Flottant 64 bits.
    Float(f64),
    /// Chaîne UTF-8.
    Str(String),
    /// Octets bruts.
    Bytes(Vec<u8>),
    /// Liste ordonnée.
    Array(Vec<Value>),
    /// Objet à clés triées.
    Object(BTreeMap<String, Value>),
}

/// Erreurs de décodage / validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueError {
    /// Tag binaire inconnu.
    UnknownTag(u8),
    /// Flux tronqué.
    UnexpectedEof,
    /// Octets en trop après la valeur.
    TrailingBytes,
    /// UTF-8 invalide.
    InvalidUtf8,
    /// Longueur déclarée absurde.
    LengthOverflow,
    /// Identifiant de table ou label invalide.
    InvalidRecordId(String),
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTag(tag) => write!(f, "unknown value tag: {tag}"),
            Self::UnexpectedEof => write!(f, "unexpected end of input"),
            Self::TrailingBytes => write!(f, "trailing bytes after value"),
            Self::InvalidUtf8 => write!(f, "invalid utf-8 sequence"),
            Self::LengthOverflow => write!(f, "declared length overflows input"),
            Self::InvalidRecordId(reason) => write!(f, "invalid record id: {reason}"),
        }
    }
}

impl std::error::Error for ValueError {}

/// Identifiant de record `table:id`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordId {
    /// Nom de la table.
    pub table: String,
    /// Identifiant local.
    pub id: String,
}

impl RecordId {
    /// Construit et valide un `RecordId`.
    pub fn new(table: &str, id: &str) -> Result<Self, ValueError> {
        if !valid_ident(table) {
            return Err(ValueError::InvalidRecordId(format!("bad table name: {table:?}")));
        }
        if id.is_empty() || id.contains(':') || id.chars().any(char::is_control) {
            return Err(ValueError::InvalidRecordId(format!("bad record id: {id:?}")));
        }
        Ok(Self { table: table.to_owned(), id: id.to_owned() })
    }

    /// Parse `"table:id"`.
    pub fn parse(s: &str) -> Result<Self, ValueError> {
        let (table, id) = s.split_once(':').ok_or_else(|| {
            ValueError::InvalidRecordId(format!("missing ':' separator in {s:?}"))
        })?;
        Self::new(table, id)
    }

    /// Clé logique `"table:id"`.
    pub fn as_key(&self) -> String {
        format!("{}:{}", self.table, self.id)
    }
}

impl fmt::Display for RecordId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.table, self.id)
    }
}

/// Valide un nom de table : 1er caractère alphabétique ou `_`, sans `:`,
/// sans contrôle et sans espace ni ponctuation (lettres/chiffres/`_` seulement).
pub fn valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    s.chars()
        .all(|c| c.is_alphanumeric() || c == '_')
}

/// Valide un label d'arête (mêmes règles qu'une table).
pub fn valid_label(s: &str) -> bool {
    valid_ident(s)
}

fn take<'a>(buf: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8], ValueError> {
    if *pos + n > buf.len() {
        return Err(ValueError::UnexpectedEof);
    }
    let slice = &buf[*pos..*pos + n];
    *pos += n;
    Ok(slice)
}

fn read_u32(bytes: &[u8], pos: &mut usize) -> Result<usize, ValueError> {
    let slice = take(bytes, pos, 4)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize)
}

impl Value {
    /// Sérialise de façon déterministe.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            Self::Null => out.push(0),
            Self::Bool(b) => {
                out.push(1);
                out.push(u8::from(*b));
            }
            Self::Int(v) => {
                out.push(2);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Self::Float(v) => {
                out.push(3);
                out.extend_from_slice(&v.to_bits().to_le_bytes());
            }
            Self::Str(s) => {
                out.push(4);
                out.extend_from_slice(&(s.len() as u32).to_le_bytes());
                out.extend_from_slice(s.as_bytes());
            }
            Self::Bytes(b) => {
                out.push(5);
                out.extend_from_slice(&(b.len() as u32).to_le_bytes());
                out.extend_from_slice(b);
            }
            Self::Array(items) => {
                out.push(6);
                out.extend_from_slice(&(items.len() as u32).to_le_bytes());
                for item in items {
                    item.encode_into(out);
                }
            }
            Self::Object(map) => {
                out.push(7);
                out.extend_from_slice(&(map.len() as u32).to_le_bytes());
                for (key, value) in map {
                    out.extend_from_slice(&(key.len() as u32).to_le_bytes());
                    out.extend_from_slice(key.as_bytes());
                    value.encode_into(out);
                }
            }
        }
    }

    /// Désérialise strictement (aucun octet résiduel toléré).
    pub fn decode(bytes: &[u8]) -> Result<Self, ValueError> {
        let mut pos = 0usize;
        let value = Self::decode_at(bytes, &mut pos)?;
        if pos != bytes.len() {
            return Err(ValueError::TrailingBytes);
        }
        Ok(value)
    }

    fn decode_at(bytes: &[u8], pos: &mut usize) -> Result<Self, ValueError> {
        let tag = take(bytes, pos, 1)?[0];
        match tag {
            0 => Ok(Self::Null),
            1 => {
                let b = take(bytes, pos, 1)?[0];
                Ok(Self::Bool(b != 0))
            }
            2 => {
                let slice = take(bytes, pos, 8)?;
                let mut arr = [0u8; 8];
                arr.copy_from_slice(slice);
                Ok(Self::Int(i64::from_le_bytes(arr)))
            }
            3 => {
                let slice = take(bytes, pos, 8)?;
                let mut arr = [0u8; 8];
                arr.copy_from_slice(slice);
                Ok(Self::Float(f64::from_bits(u64::from_le_bytes(arr))))
            }
            4 => {
                let len = read_u32(bytes, pos)?;
                let slice = take(bytes, pos, len)?;
                let s = std::str::from_utf8(slice).map_err(|_| ValueError::InvalidUtf8)?;
                Ok(Self::Str(s.to_owned()))
            }
            5 => {
                let len = read_u32(bytes, pos)?;
                let slice = take(bytes, pos, len)?;
                Ok(Self::Bytes(slice.to_vec()))
            }
            6 => {
                let count = read_u32(bytes, pos)?;
                let mut items = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    items.push(Self::decode_at(bytes, pos)?);
                }
                Ok(Self::Array(items))
            }
            7 => {
                let count = read_u32(bytes, pos)?;
                let mut map = BTreeMap::new();
                for _ in 0..count {
                    let key_len = read_u32(bytes, pos)?;
                    let key_slice = take(bytes, pos, key_len)?;
                    let key = std::str::from_utf8(key_slice)
                        .map_err(|_| ValueError::InvalidUtf8)?
                        .to_owned();
                    let value = Self::decode_at(bytes, pos)?;
                    map.insert(key, value);
                }
                Ok(Self::Object(map))
            }
            other => Err(ValueError::UnknownTag(other)),
        }
    }

    /// Accès si `Str`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Accès si `Int`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Accès numérique (Int ou Float).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// Accès si `Bool`.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Accès si `Array`.
    pub fn as_array(&self) -> Option<&Vec<Self>> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    /// Accès si `Object`.
    pub fn as_object(&self) -> Option<&BTreeMap<String, Self>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    /// Champ d'un objet.
    pub fn get(&self, field: &str) -> Option<&Self> {
        match self {
            Self::Object(map) => map.get(field),
            _ => None,
        }
    }

    /// `true` si la valeur est `Null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Str(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Str(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

/// Construit un `Value::Object` à partir de paires `(clé, valeur)`.
pub fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_roundtrip_is_deterministic() {
        let null = Value::Null;
        let boolean = Value::Bool(true);
        let integer = Value::Int(i64::MIN);
        let floating = Value::Float(std::f64::consts::PI);
        let string = Value::Str("héllo".to_owned());
        let bytes = Value::Bytes(vec![0u8, 255, 7]);
        let array = Value::Array(vec![Value::Int(1), Value::Bool(false)]);
        let mut a = BTreeMap::new();
        a.insert("z".to_owned(), Value::Int(1));
        a.insert("a".to_owned(), Value::Str("x".to_owned()));
        a.insert(
            "nested".to_owned(),
            Value::Object(a.clone()),
        );
        let mut b = BTreeMap::new();
        b.insert("a".to_owned(), Value::Str("x".to_owned()));
        b.insert("z".to_owned(), Value::Int(1));
        b.insert(
            "nested".to_owned(),
            Value::Object(a),
        );
        let object = Value::Object(b);

        for value in [null, boolean, integer, floating, string, bytes, array, object] {
            let encoded = value.encode();
            let decoded = Value::decode(&encoded).expect("decode");
            assert_eq!(decoded, value);
            assert_eq!(decoded.encode(), encoded, "encode doit être déterministe");
        }

        // Troncature => UnexpectedEof ; tag inconnu => UnknownTag ; résidu => TrailingBytes.
        let encoded = Value::Int(42).encode();
        assert_eq!(Value::decode(&encoded[..encoded.len() - 1]), Err(ValueError::UnexpectedEof));
        let bad = vec![8u8];
        assert_eq!(Value::decode(&bad), Err(ValueError::UnknownTag(8)));
        let mut trailing = Value::Int(1).encode();
        trailing.push(0);
        assert_eq!(Value::decode(&trailing), Err(ValueError::TrailingBytes));

        // RecordId.
        let rid = RecordId::new("entries", "doc-1").expect("valid");
        assert_eq!(rid.as_key(), "entries:doc-1");
        assert_eq!(RecordId::parse("entries:doc-1").expect("parse"), rid);
        assert!(RecordId::new("bad table", "x").is_err());
        assert!(RecordId::new("table", "a:b").is_err());
        assert!(valid_ident("ok_1"));
        assert!(!valid_ident("9lives"));
        assert!(valid_label("caused_by"));
    }
}