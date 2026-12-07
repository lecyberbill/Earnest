//! Graphe orienté : arêtes persistées avec index aller (`edge_out:`),
//! retour (`edge_in:`), listes d'adjacence (`adj_out:` / `adj_in:`) et
//! catalogue par nœud source (`edges_of:`) qui permet `edges_from` sans itération.

use crate::doc::{tables, DocError, TABLES_KEY};
use crate::value::{valid_label, RecordId, Value, ValueError};
use kv_wal_engine::Engine;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

/// Une arête orientée.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// Source.
    pub from: RecordId,
    /// Label de l'arête.
    pub label: String,
    /// Destination.
    pub to: RecordId,
    /// Propriétés de l'arête.
    pub props: Value,
}

/// Erreurs graphe.
#[derive(Debug)]
pub enum GraphError {
    /// Erreur document/moteur.
    Doc(DocError),
    /// Label invalide.
    InvalidLabel(String),
    /// Erreur de valeur / encodage.
    Value(ValueError),
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Doc(err) => write!(f, "{err}"),
            Self::InvalidLabel(label) => write!(f, "invalid edge label: {label:?}"),
            Self::Value(err) => write!(f, "value error: {err}"),
        }
    }
}

impl std::error::Error for GraphError {}

impl From<DocError> for GraphError {
    fn from(err: DocError) -> Self {
        Self::Doc(err)
    }
}

impl From<ValueError> for GraphError {
    fn from(err: ValueError) -> Self {
        Self::Value(err)
    }
}

/// Clé de l'index aller : `edge_out:<from>:<label>:<to>`.
pub fn edge_out_key(from: &RecordId, label: &str, to: &RecordId) -> Vec<u8> {
    let mut key = b"edge_out:".to_vec();
    key.extend_from_slice(from.as_key().as_bytes());
    key.push(b':');
    key.extend_from_slice(label.as_bytes());
    key.push(b':');
    key.extend_from_slice(to.as_key().as_bytes());
    key
}

/// Clé de l'index retour : `edge_in:<to>:<label>:<from>`.
pub fn edge_in_key(to: &RecordId, label: &str, from: &RecordId) -> Vec<u8> {
    let mut key = b"edge_in:".to_vec();
    key.extend_from_slice(to.as_key().as_bytes());
    key.push(b':');
    key.extend_from_slice(label.as_bytes());
    key.push(b':');
    key.extend_from_slice(from.as_key().as_bytes());
    key
}

/// Clé de la liste d'adjacence sortante : `adj_out:<from>:<label>`.
pub fn adj_out_key(from: &RecordId, label: &str) -> Vec<u8> {
    let mut key = b"adj_out:".to_vec();
    key.extend_from_slice(from.as_key().as_bytes());
    key.push(b':');
    key.extend_from_slice(label.as_bytes());
    key
}

/// Clé de la liste d'adjacence entrante : `adj_in:<to>:<label>`.
pub fn adj_in_key(to: &RecordId, label: &str) -> Vec<u8> {
    let mut key = b"adj_in:".to_vec();
    key.extend_from_slice(to.as_key().as_bytes());
    key.push(b':');
    key.extend_from_slice(label.as_bytes());
    key
}

fn encode_str_list(items: &[String]) -> Vec<u8> {
    Value::Array(items.iter().cloned().map(Value::Str).collect()).encode()
}

fn encode_edge(edge: &Edge) -> Value {
    let mut map = BTreeMap::new();
    map.insert("label".to_owned(), Value::Str(edge.label.clone()));
    map.insert("to".to_owned(), Value::Str(edge.to.as_key()));
    map.insert("props".to_owned(), edge.props.clone());
    Value::Object(map)
}

fn decode_edge(value: &Value, from: &RecordId) -> Result<Edge, GraphError> {
    let Some(map) = value.as_object() else {
        return Err(GraphError::Value(ValueError::InvalidRecordId(
            "edge must be an object".to_owned(),
        )));
    };
    let label = map
        .get("label")
        .and_then(Value::as_str)
        .ok_or_else(|| GraphError::Value(ValueError::InvalidRecordId("missing label".to_owned())))?;
    let to = map
        .get("to")
        .and_then(Value::as_str)
        .ok_or_else(|| GraphError::Value(ValueError::InvalidRecordId("missing to".to_owned())))?;
    let props = map.get("props").cloned().unwrap_or(Value::Null);
    Ok(Edge {
        from: from.clone(),
        label: label.to_owned(),
        to: RecordId::parse(to)?,
        props,
    })
}

fn decode_adjacency(engine: &Engine, key: &[u8]) -> Result<Vec<String>, GraphError> {
    match engine.get(key) {
        None => Ok(Vec::new()),
        Some(bytes) => match Value::decode(bytes)? {
            Value::Array(items) => {
                let mut ids: Vec<String> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                ids.sort();
                Ok(ids)
            }
            _ => Ok(Vec::new()),
        },
    }
}

/// Enregistre une table dans `meta:tables` (idempotent).
fn register_table(engine: &mut Engine, table: &str) -> Result<(), DocError> {
    let mut tabs = tables(engine)?;
    if tabs.iter().any(|name| name == table) {
        return Ok(());
    }
    tabs.push(table.to_owned());
    tabs.sort();
    let mut tx = engine.begin_tx();
    tx.put(TABLES_KEY, encode_str_list(&tabs));
    engine.commit_tx(tx).map(|_| ()).map_err(DocError::Engine)
}

/// Liste tous les labels d'arêtes déclarés (travaux : on reconstruit via un
/// scan de tables ; sans itération moteur, on maintient un catalogue `edge_labels:`).
fn edge_labels_key() -> Vec<u8> {
    b"edge_labels:".to_vec()
}

fn load_edge_labels(engine: &Engine) -> Result<Vec<String>, GraphError> {
    match engine.get(&edge_labels_key()) {
        None => Ok(Vec::new()),
        Some(bytes) => match Value::decode(bytes)? {
            Value::Array(items) => {
                let mut labels: Vec<String> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                labels.sort();
                Ok(labels)
            }
            _ => Ok(Vec::new()),
        },
    }
}

fn remember_edge_label(engine: &mut Engine, label: &str) -> Result<(), GraphError> {
    let mut labels = load_edge_labels(engine)?;
    if labels.iter().any(|l| l == label) {
        return Ok(());
    }
    labels.push(label.to_owned());
    labels.sort();
    let mut tx = engine.begin_tx();
    tx.put(edge_labels_key(), encode_str_list(&labels));
    engine.commit_tx(tx).map(|_| ()).map_err(|err| DocError::Engine(err).into())
}

/// Crée (ou met à jour) une arête de façon atomique.
pub fn relate(
    engine: &mut Engine,
    from: &RecordId,
    label: &str,
    to: &RecordId,
    props: Value,
) -> Result<(), GraphError> {
    if !valid_label(label) {
        return Err(GraphError::InvalidLabel(label.to_owned()));
    }
    register_table(engine, &from.table)?;
    register_table(engine, &to.table)?;
    remember_edge_label(engine, label)?;
    let mut out_ids = decode_adjacency(engine, &adj_out_key(from, label))?;
    let mut in_ids = decode_adjacency(engine, &adj_in_key(to, label))?;
    let mut out_set: BTreeSet<String> = out_ids.drain(..).collect();
    out_set.insert(to.as_key());
    let mut in_set: BTreeSet<String> = in_ids.drain(..).collect();
    in_set.insert(from.as_key());
    let edge = encode_edge(&Edge {
        from: from.clone(),
        label: label.to_owned(),
        to: to.clone(),
        props,
    });
    let mut tx = engine.begin_tx();
    tx.put(edge_out_key(from, label, to), edge.encode());
    tx.put(edge_in_key(to, label, from), edge.encode());
    tx.put(adj_out_key(from, label), encode_str_list(&out_set.iter().cloned().collect::<Vec<_>>()));
    tx.put(adj_in_key(to, label), encode_str_list(&in_set.iter().cloned().collect::<Vec<_>>()));
    engine.commit_tx(tx).map(|_| ()).map_err(DocError::Engine)?;
    Ok(())
}

/// Supprime une arête dans les deux sens. Retourne `true` si supprimée.
pub fn unrelate(engine: &mut Engine, from: &RecordId, label: &str, to: &RecordId) -> Result<bool, GraphError> {
    if !valid_label(label) {
        return Err(GraphError::InvalidLabel(label.to_owned()));
    }
    let mut out_ids = decode_adjacency(engine, &adj_out_key(from, label))?;
    let Some(position) = out_ids.iter().position(|existing| existing == &to.as_key()) else {
        return Ok(false);
    };
    out_ids.remove(position);
    let mut in_ids = decode_adjacency(engine, &adj_in_key(to, label))?;
    if let Some(position) = in_ids.iter().position(|existing| existing == &from.as_key()) {
        in_ids.remove(position);
    }
    let mut tx = engine.begin_tx();
    tx.delete(edge_out_key(from, label, to));
    tx.delete(edge_in_key(to, label, from));
    if out_ids.is_empty() {
        tx.delete(adj_out_key(from, label));
    } else {
        tx.put(adj_out_key(from, label), encode_str_list(&out_ids));
    }
    if in_ids.is_empty() {
        tx.delete(adj_in_key(to, label));
    } else {
        tx.put(adj_in_key(to, label), encode_str_list(&in_ids));
    }
    engine.commit_tx(tx).map(|_| ()).map_err(DocError::Engine)?;
    Ok(true)
}

/// Voisins sortants : documents atteignables depuis `from` via `label`, triés.
pub fn neighbors_out(engine: &Engine, from: &RecordId, label: &str) -> Result<Vec<RecordId>, GraphError> {
    let ids = decode_adjacency(engine, &adj_out_key(from, label))?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(RecordId::parse(&id)?);
    }
    Ok(out)
}

/// Voisins entrants : documents pointant vers `from` via `label`, triés.
pub fn neighbors_in(engine: &Engine, to: &RecordId, label: &str) -> Result<Vec<RecordId>, GraphError> {
    let ids = decode_adjacency(engine, &adj_in_key(to, label))?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(RecordId::parse(&id)?);
    }
    Ok(out)
}

/// Propriétés de l'arête `from ->[label]-> to`, ou `None`.
pub fn edge_props(engine: &Engine, from: &RecordId, label: &str, to: &RecordId) -> Result<Option<Value>, GraphError> {
    match engine.get(&edge_out_key(from, label, to)) {
        None => Ok(None),
        Some(bytes) => Ok(Some(Value::decode(bytes)?.get("props").cloned().unwrap_or(Value::Null))),
    }
}

/// BFS multi-label : traverse `start` en profondeur `max_depth`,
/// retourne (profondeur, label, nœud) pour chaque nœud atteint hors start.
pub fn traverse_bfs(
    engine: &Engine,
    start: &RecordId,
    edge_labels: &[&str],
    max_depth: usize,
) -> Result<Vec<(usize, String, RecordId)>, GraphError> {
    let mut results: Vec<(usize, String, RecordId)> = Vec::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    visited.insert(start.as_key());
    let mut queue: VecDeque<(RecordId, usize)> = VecDeque::new();
    queue.push_back((start.clone(), 0));
    while let Some((node, depth)) = queue.pop_front() {
        if depth >= max_depth {
            continue;
        }
        for label in edge_labels {
            for next in neighbors_out(engine, &node, label)? {
                if visited.insert(next.as_key()) {
                    results.push((depth + 1, (*label).to_owned(), next.clone()));
                    queue.push_back((next, depth + 1));
                }
            }
        }
    }
    Ok(results)
}

/// Toutes les arêtes sortantes d'un nœud (tous labels), triées.
pub fn edges_from(engine: &Engine, from: &RecordId) -> Result<Vec<Edge>, GraphError> {
    let labels = load_edge_labels(engine)?;
    let mut edges = Vec::new();
    for label in labels {
        let mut out_ids = decode_adjacency(engine, &adj_out_key(from, &label))?;
        out_ids.sort();
        for id in out_ids {
            let to = RecordId::parse(&id)?;
            if let Some(bytes) = engine.get(&edge_out_key(from, &label, &to)) {
                let value = Value::decode(bytes)?;
                edges.push(decode_edge(&value, from)?);
            }
        }
    }
    edges.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.to.cmp(&b.to)));
    Ok(edges)
}

/// Toutes les arêtes entrantes d'un nœud (tous labels), triées.
pub fn edges_to(engine: &Engine, to: &RecordId) -> Result<Vec<Edge>, GraphError> {
    let labels = load_edge_labels(engine)?;
    let mut edges = Vec::new();
    for label in labels {
        let mut in_ids = decode_adjacency(engine, &adj_in_key(to, &label))?;
        in_ids.sort();
        for id in in_ids {
            let from = RecordId::parse(&id)?;
            if let Some(bytes) = engine.get(&edge_in_key(to, &label, &from)) {
                let value = Value::decode(bytes)?;
                let mut edge = decode_edge(&value, &from)?;
                edge.label = label.clone();
                edges.push(edge);
            }
        }
    }
    edges.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.from.cmp(&b.from)));
    Ok(edges)
}