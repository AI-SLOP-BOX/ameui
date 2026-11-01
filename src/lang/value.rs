use super::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Optional(Option<Box<Value>>),
    List(Vec<Value>),
    Record(BTreeMap<String, Value>),
}

pub(super) fn value_at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for segment in path.split('.') {
        let Value::Record(fields) = current else {
            return None;
        };
        current = fields.get(segment)?;
    }
    Some(current)
}

pub(super) fn record_field_at_path<'a>(
    mut fields: &'a BTreeMap<String, Value>,
    path: &str,
) -> Option<&'a Value> {
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        let value = fields.get(segment)?;
        if segments.peek().is_none() {
            return Some(value);
        }
        let Value::Record(nested) = value else {
            return None;
        };
        fields = nested;
    }
    None
}

pub(super) fn set_value_at_path(value: &mut Value, path: &str, replacement: Value) -> bool {
    let mut segments = path.split('.').peekable();
    let mut current = value;
    while let Some(segment) = segments.next() {
        let Value::Record(fields) = current else {
            return false;
        };
        let Some(field) = fields.get_mut(segment) else {
            return false;
        };
        if segments.peek().is_none() {
            *field = replacement;
            return true;
        }
        current = field;
    }
    false
}

pub(super) fn map_value_path<'a>(
    values: &'a HashMap<String, Value>,
    name: &str,
) -> Option<&'a Value> {
    values.get(name).or_else(|| {
        let (root, path) = name.split_once('.')?;
        value_at_path(values.get(root)?, path)
    })
}

impl Value {
    pub(super) fn type_name(&self) -> &'static str {
        match self {
            Self::Int(_) => "Int",
            Self::Float(_) => "Float",
            Self::Bool(_) => "Bool",
            Self::String(_) => "String",
            Self::Optional(_) => "Optional",
            Self::List(_) => "List",
            Self::Record(_) => "Record",
        }
    }

    pub(super) fn display(&self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Bool(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::Optional(Some(value)) => value.display(),
            Self::Optional(None) => String::new(),
            Self::List(_) => "<list>".to_owned(),
            Self::Record(_) => "<record>".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScalarType {
    Int,
    Float,
    Bool,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AmeType {
    Int,
    Float,
    Bool,
    String,
    Enum(u32),
    Optional(ScalarType),
    Record(u32),
    ListRecord,
}

pub(super) fn record_schema_key(id: u32) -> String {
    format!("\0{id}")
}

impl AmeType {
    pub(super) fn from_value(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Int(_) => Self::Int,
            Value::Float(_) => Self::Float,
            Value::Bool(_) => Self::Bool,
            Value::String(_) => Self::String,
            Value::Optional(Some(value)) => match Self::from_value(value)? {
                Self::Int => Self::Optional(ScalarType::Int),
                Self::Float => Self::Optional(ScalarType::Float),
                Self::Bool => Self::Optional(ScalarType::Bool),
                Self::String
                | Self::Enum(_)
                | Self::Optional(_)
                | Self::Record(_)
                | Self::ListRecord => return None,
            },
            Value::Optional(None) => return None,
            Value::List(_) | Value::Record(_) => Self::ListRecord,
        })
    }

    pub(super) fn from_name(name: &str) -> Option<Self> {
        match name {
            "Int" => Some(Self::Int),
            "Float" => Some(Self::Float),
            "Bool" => Some(Self::Bool),
            "String" => Some(Self::String),
            "Int?" => Some(Self::Optional(ScalarType::Int)),
            "Float?" => Some(Self::Optional(ScalarType::Float)),
            "Bool?" => Some(Self::Optional(ScalarType::Bool)),
            "String?" => Some(Self::Optional(ScalarType::String)),
            _ => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Float => "Float",
            Self::Bool => "Bool",
            Self::String => "String",
            Self::Enum(_) => "enum",
            Self::Optional(ScalarType::Int) => "Int?",
            Self::Optional(ScalarType::Float) => "Float?",
            Self::Optional(ScalarType::Bool) => "Bool?",
            Self::Optional(ScalarType::String) => "String?",
            Self::Record(_) => "Record",
            Self::ListRecord => "List<Record>",
        }
    }
}

pub(super) fn value_matches_type(
    expected: &AmeType,
    item_record: Option<&str>,
    value: &Value,
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> bool {
    match (expected, value) {
        (AmeType::Int, Value::Int(_))
        | (AmeType::Bool, Value::Bool(_))
        | (AmeType::String, Value::String(_)) => true,
        (AmeType::Enum(enum_id), Value::String(case)) => enum_variants
            .get(enum_id)
            .is_some_and(|variants| variants.contains(case)),
        (AmeType::Float, Value::Float(value)) => value.is_finite(),
        (AmeType::Optional(_), Value::Optional(None)) => true,
        (AmeType::Optional(inner), Value::Optional(Some(value))) => scalar_matches(*inner, value),
        (AmeType::Optional(inner), value) => scalar_matches(*inner, value),
        (AmeType::Record(record_id), Value::Record(values)) => records
            .get(&record_schema_key(*record_id))
            .is_some_and(|fields| {
                values.len() == fields.len()
                    && fields.iter().all(|(name, ty)| {
                        values.get(name).is_some_and(|value| {
                            value_matches_type(ty, None, value, records, enum_variants)
                        })
                    })
            }),
        (AmeType::ListRecord, Value::List(items)) => {
            let Some(record_name) = item_record else {
                return false;
            };
            let Some(fields) = records.get(record_name) else {
                return false;
            };
            items.iter().all(|item| {
                let Value::Record(values) = item else {
                    return false;
                };
                values.len() == fields.len()
                    && fields.iter().all(|(name, ty)| {
                        values.get(name).is_some_and(|value| {
                            value_matches_type(ty, None, value, records, enum_variants)
                        })
                    })
            })
        }
        _ => false,
    }
}

pub(super) fn scalar_matches(expected: ScalarType, value: &Value) -> bool {
    match (expected, value) {
        (ScalarType::Int, Value::Int(_))
        | (ScalarType::Bool, Value::Bool(_))
        | (ScalarType::String, Value::String(_)) => true,
        (ScalarType::Float, Value::Float(value)) => value.is_finite(),
        _ => false,
    }
}

pub(super) fn contains_non_finite_float(value: &Value) -> bool {
    match value {
        Value::Float(value) => !value.is_finite(),
        Value::Optional(Some(value)) => contains_non_finite_float(value),
        Value::List(items) => items.iter().any(contains_non_finite_float),
        Value::Record(fields) => fields.values().any(contains_non_finite_float),
        _ => false,
    }
}

pub(super) fn optionalize(expected: AmeType, value: Value) -> Value {
    if let AmeType::Optional(inner) = expected {
        match value {
            Value::Optional(None) => Value::Optional(None),
            Value::Optional(Some(value)) => Value::Optional(Some(value)),
            value if scalar_matches(inner, &value) => Value::Optional(Some(Box::new(value))),
            value => value,
        }
    } else {
        value
    }
}

pub(super) fn normalize_binding_numbers(
    expected: AmeType,
    item_record: Option<&str>,
    value: Value,
    records: &HashMap<String, HashMap<String, AmeType>>,
) -> Value {
    match (expected, value) {
        (AmeType::Float, Value::Int(value)) if value.unsigned_abs() <= 9_007_199_254_740_991 => {
            Value::Float(value as f64)
        }
        (AmeType::Optional(ScalarType::Float), Value::Int(value))
            if value.unsigned_abs() <= 9_007_199_254_740_991 =>
        {
            Value::Optional(Some(Box::new(Value::Float(value as f64))))
        }
        (AmeType::Optional(ScalarType::Float), Value::Optional(Some(value))) => match *value {
            Value::Int(value) if value.unsigned_abs() <= 9_007_199_254_740_991 => {
                Value::Optional(Some(Box::new(Value::Float(value as f64))))
            }
            value => Value::Optional(Some(Box::new(value))),
        },
        (AmeType::Record(record_id), Value::Record(fields)) => {
            let field_types = records.get(&record_schema_key(record_id));
            Value::Record(
                fields
                    .into_iter()
                    .map(|(name, value)| {
                        let value = match field_types.and_then(|types| types.get(&name)).copied() {
                            Some(ty) => normalize_binding_numbers(ty, None, value, records),
                            None => value,
                        };
                        (name, value)
                    })
                    .collect(),
            )
        }
        (AmeType::ListRecord, Value::List(items)) => {
            let field_types = item_record.and_then(|name| records.get(name));
            Value::List(
                items
                    .into_iter()
                    .map(|item| match item {
                        Value::Record(fields) => Value::Record(
                            fields
                                .into_iter()
                                .map(|(name, value)| {
                                    let value = match field_types
                                        .and_then(|types| types.get(&name))
                                        .copied()
                                    {
                                        Some(ty) => {
                                            normalize_binding_numbers(ty, None, value, records)
                                        }
                                        None => value,
                                    };
                                    (name, value)
                                })
                                .collect(),
                        ),
                        item => item,
                    })
                    .collect(),
            )
        }
        (_, value) => value,
    }
}

pub(super) fn is_null_literal(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Literal(Value::Optional(None)) | Expr::TypedNull(_)
    )
}
