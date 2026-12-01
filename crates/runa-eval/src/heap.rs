use crate::failure::Failure;
use crate::value::{CursorSource, ObjectId, Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The lists and dicts of one frame. Values cross frames only as constants, so a frame's heap
/// belongs to it alone and goes when it ends.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Heap {
    #[serde(rename = "objects")]
    list_objects: Vec<Object>,
}

/// An object of a heap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Object {
    /// A list.
    List {
        /// Its items.
        #[serde(rename = "items")]
        list_items: Vec<Value>,
    },
    /// A dict.
    Dict {
        /// Its entries.
        dict: Dict,
    },
}

/// A dict: entries in insertion order, found by key through an index.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "Vec<(Value, Value)>", into = "Vec<(Value, Value)>")]
pub struct Dict {
    list_entries: Vec<(Value, Value)>,
    map_index: HashMap<DictKey, usize>,
}

/// A key as a dict compares it: `True` is `1`, `1.0` is `1`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DictKey {
    /// `None`.
    None,
    /// An integer, or a `bool`, or a float with an integer value.
    Int(i64),
    /// A float with a fraction, by its bits.
    Float(u64),
    /// Text.
    Str(String),
    /// A tuple of keys.
    Tuple(Vec<DictKey>),
}

/// A frame's slots and its heap.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Frame {
    /// The slots, `None` until written.
    #[serde(rename = "slots")]
    pub list_slots: Vec<Option<Value>>,
    /// The lists and dicts its values hold.
    pub heap: Heap,
}

impl Frame {
    /// A frame of empty slots and an empty heap.
    pub fn new(slot_count: usize) -> Frame {
        Frame {
            list_slots: vec![None; slot_count],
            heap: Heap::default(),
        }
    }

    /// Drop the objects no slot, nor any of some other values, reaches, renumbering the rest.
    pub fn collect(&mut self, list_roots: &mut [Value]) {
        let count = self.heap.list_objects.len();
        let mut list_marked = vec![false; count];
        let mut list_pending: Vec<ObjectId> = Vec::new();
        for value in self.list_slots.iter().flatten().chain(list_roots.iter()) {
            Heap::objects_of(value, &mut list_pending);
        }
        while let Some(id) = list_pending.pop() {
            let Some(is_marked) = list_marked.get_mut(id.0) else {
                continue;
            };
            if *is_marked {
                continue;
            }
            *is_marked = true;
            match &self.heap.list_objects[id.0] {
                Object::List { list_items } => {
                    list_items
                        .iter()
                        .for_each(|item| Heap::objects_of(item, &mut list_pending));
                }
                Object::Dict { dict } => {
                    for (key, value) in &dict.list_entries {
                        Heap::objects_of(key, &mut list_pending);
                        Heap::objects_of(value, &mut list_pending);
                    }
                }
            }
        }
        let mut list_renumbered = vec![None; count];
        let mut list_kept = Vec::new();
        for (index, object) in std::mem::take(&mut self.heap.list_objects)
            .into_iter()
            .enumerate()
        {
            if list_marked[index] {
                list_renumbered[index] = Some(ObjectId(list_kept.len()));
                list_kept.push(object);
            }
        }
        for object in &mut list_kept {
            match object {
                Object::List { list_items } => list_items
                    .iter_mut()
                    .for_each(|item| Heap::renumber(item, &list_renumbered)),
                Object::Dict { dict } => {
                    for (_, value) in &mut dict.list_entries {
                        Heap::renumber(value, &list_renumbered);
                    }
                }
            }
        }
        self.heap.list_objects = list_kept;
        for value in self.list_slots.iter_mut().flatten() {
            Heap::renumber(value, &list_renumbered);
        }
        for value in list_roots.iter_mut() {
            Heap::renumber(value, &list_renumbered);
        }
    }
}

impl Heap {
    /// How many objects the heap holds.
    pub fn len(&self) -> usize {
        self.list_objects.len()
    }

    /// Whether the heap holds no object.
    pub fn is_empty(&self) -> bool {
        self.list_objects.is_empty()
    }

    /// Add a list, giving its value.
    pub fn new_list(&mut self, list_items: Vec<Value>) -> Value {
        let object = ObjectId(self.list_objects.len());
        self.list_objects.push(Object::List { list_items });
        Value::List { object }
    }

    /// Add a dict, giving its value.
    pub fn new_dict(&mut self, dict: Dict) -> Value {
        let object = ObjectId(self.list_objects.len());
        self.list_objects.push(Object::Dict { dict });
        Value::Dict { object }
    }

    /// A list's items.
    ///
    /// # Errors
    ///
    /// A failure when the object is not a list of this heap.
    pub fn list(&self, object: ObjectId) -> Result<&Vec<Value>, Failure> {
        match self.list_objects.get(object.0) {
            Some(Object::List { list_items }) => Ok(list_items),
            _ => Err(Self::missing(object)),
        }
    }

    /// A list's items, to change.
    ///
    /// # Errors
    ///
    /// A failure when the object is not a list of this heap.
    pub fn list_mut(&mut self, object: ObjectId) -> Result<&mut Vec<Value>, Failure> {
        match self.list_objects.get_mut(object.0) {
            Some(Object::List { list_items }) => Ok(list_items),
            _ => Err(Self::missing(object)),
        }
    }

    /// A dict.
    ///
    /// # Errors
    ///
    /// A failure when the object is not a dict of this heap.
    pub fn dict(&self, object: ObjectId) -> Result<&Dict, Failure> {
        match self.list_objects.get(object.0) {
            Some(Object::Dict { dict }) => Ok(dict),
            _ => Err(Self::missing(object)),
        }
    }

    /// A dict, to change.
    ///
    /// # Errors
    ///
    /// A failure when the object is not a dict of this heap.
    pub fn dict_mut(&mut self, object: ObjectId) -> Result<&mut Dict, Failure> {
        match self.list_objects.get_mut(object.0) {
            Some(Object::Dict { dict }) => Ok(dict),
            _ => Err(Self::missing(object)),
        }
    }

    fn missing(object: ObjectId) -> Failure {
        Failure::base(format!("the frame holds no object {}", object.0))
    }

    fn objects_of(value: &Value, list_pending: &mut Vec<ObjectId>) {
        match value {
            Value::List { object } | Value::Dict { object } => list_pending.push(*object),
            Value::Tuple { list_items } => list_items
                .iter()
                .for_each(|item| Heap::objects_of(item, list_pending)),
            Value::Cursor { source, .. } => match source.as_ref() {
                CursorSource::List { object } => list_pending.push(*object),
                CursorSource::Items { list_items } => list_items
                    .iter()
                    .for_each(|item| Heap::objects_of(item, list_pending)),
                CursorSource::Range { .. } => {}
            },
            _ => {}
        }
    }

    fn renumber(value: &mut Value, list_renumbered: &[Option<ObjectId>]) {
        match value {
            Value::List { object } | Value::Dict { object } => {
                if let Some(Some(renumbered)) = list_renumbered.get(object.0) {
                    *object = *renumbered;
                }
            }
            Value::Tuple { list_items } => list_items
                .iter_mut()
                .for_each(|item| Heap::renumber(item, list_renumbered)),
            Value::Cursor { source, .. } => match source.as_mut() {
                CursorSource::List { object } => {
                    if let Some(Some(renumbered)) = list_renumbered.get(object.0) {
                        *object = *renumbered;
                    }
                }
                CursorSource::Items { list_items } => list_items
                    .iter_mut()
                    .for_each(|item| Heap::renumber(item, list_renumbered)),
                CursorSource::Range { .. } => {}
            },
            _ => {}
        }
    }
}

impl DictKey {
    /// The key a value is found by.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a list, a dict or another value that cannot be a key.
    pub fn of(value: &Value) -> Result<DictKey, Failure> {
        match value {
            Value::None => Ok(DictKey::None),
            Value::Bool { value } => Ok(DictKey::Int(i64::from(*value))),
            Value::Int { value } => Ok(DictKey::Int(*value)),
            Value::Float { value } => {
                let truncated = value.trunc();
                if truncated == *value && truncated.abs() < 9.0e18 {
                    Ok(DictKey::Int(Self::float_to_int(truncated)))
                } else {
                    Ok(DictKey::Float(value.to_bits()))
                }
            }
            Value::Str { value } => Ok(DictKey::Str(value.clone())),
            Value::Tuple { list_items } => Ok(DictKey::Tuple(
                list_items
                    .iter()
                    .map(DictKey::of)
                    .collect::<Result<Vec<_>, _>>()?,
            )),
            other => Err(Failure::type_error(format!(
                "unhashable type: '{}'",
                other.type_name()
            ))),
        }
    }

    /// An integral float as an integer: its value is integral and within range.
    #[allow(clippy::cast_possible_truncation)]
    fn float_to_int(value: f64) -> i64 {
        value as i64
    }
}

impl Dict {
    /// An empty dict.
    pub fn new() -> Dict {
        Dict::default()
    }

    /// How many entries it holds.
    pub fn len(&self) -> usize {
        self.list_entries.len()
    }

    /// Whether it holds no entry.
    pub fn is_empty(&self) -> bool {
        self.list_entries.is_empty()
    }

    /// The entries, in insertion order.
    pub fn entries(&self) -> &[(Value, Value)] {
        &self.list_entries
    }

    /// The value of a key.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a key that cannot be one.
    pub fn get(&self, key: &Value) -> Result<Option<&Value>, Failure> {
        let dict_key = DictKey::of(key)?;
        Ok(self
            .map_index
            .get(&dict_key)
            .and_then(|index| self.list_entries.get(*index))
            .map(|(_, value)| value))
    }

    /// Whether a key is there.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a key that cannot be one.
    pub fn contains(&self, key: &Value) -> Result<bool, Failure> {
        Ok(self.map_index.contains_key(&DictKey::of(key)?))
    }

    /// Set a key's value: an equal key already there keeps its place and its first spelling.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a key that cannot be one.
    pub fn insert(&mut self, key: Value, value: Value) -> Result<(), Failure> {
        let dict_key = DictKey::of(&key)?;
        if let Some(index) = self.map_index.get(&dict_key) {
            if let Some(entry) = self.list_entries.get_mut(*index) {
                entry.1 = value;
            }
            return Ok(());
        }
        self.map_index.insert(dict_key, self.list_entries.len());
        self.list_entries.push((key, value));
        Ok(())
    }

    /// Take a key's value out.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a key that cannot be one.
    pub fn remove(&mut self, key: &Value) -> Result<Option<Value>, Failure> {
        let dict_key = DictKey::of(key)?;
        let Some(index) = self.map_index.remove(&dict_key) else {
            return Ok(None);
        };
        let (_, value) = self.list_entries.remove(index);
        for later in self.map_index.values_mut() {
            if *later > index {
                *later -= 1;
            }
        }
        Ok(Some(value))
    }

    /// Empty it.
    pub fn clear(&mut self) {
        self.list_entries.clear();
        self.map_index.clear();
    }
}

impl From<Vec<(Value, Value)>> for Dict {
    fn from(list_entries: Vec<(Value, Value)>) -> Dict {
        let mut dict = Dict::new();
        for (key, value) in list_entries {
            if let Ok(dict_key) = DictKey::of(&key) {
                if let Some(index) = dict.map_index.get(&dict_key) {
                    if let Some(entry) = dict.list_entries.get_mut(*index) {
                        entry.1 = value;
                    }
                    continue;
                }
                dict.map_index.insert(dict_key, dict.list_entries.len());
                dict.list_entries.push((key, value));
            }
        }
        dict
    }
}

impl From<Dict> for Vec<(Value, Value)> {
    fn from(dict: Dict) -> Vec<(Value, Value)> {
        dict.list_entries
    }
}
