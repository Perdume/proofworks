//! Expression evaluation with go-cty semantics, as `Expression.Value(nil)`
//! computes it in hashicorp/hcl v2.25.0 + go-cty v1.19.0: no variables and
//! no functions at the top level, `for` scopes and splat items inside.
//!
//! The evaluator mirrors the Go code path for path, including the parts
//! that look accidental (error-dropping short circuits in `||`/`&&`,
//! conditionals that keep only the chosen branch's diagnostics, the
//! `cty/convert` unification rules and the order in which errors and
//! panics surface). Sets cannot be produced without functions and are not
//! modelled.

use crate::ast::*;
use crate::nfc::nfc;
use crate::num::{Accuracy, BigFloat};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// Largest binary exponent rendered exactly when a number is formatted.
const MAX_BITS: u64 = crate::canon::MAX_RENDER_BITS;

/// Index of `name` in a list of `(name, _)` pairs sorted by name with no
/// name twice, as every list of object attributes and every list derived
/// from one in order is here: object values are built only by
/// [`object_val`], and object types only from those values, in the order
/// of another object type, or in the order of the first of the types being
/// unified. It is the index the linear search for the first `name` would
/// find, without walking the list: done for every attribute of an object,
/// that walk took the square of the object's size.
fn find_sorted<T>(list: &[(Vec<u8>, T)], name: &[u8]) -> Option<usize> {
    list.binary_search_by(|(k, _)| k.as_slice().cmp(name)).ok()
}

/// cty types. Object attributes are kept sorted by name.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum Type {
    Dynamic,
    String,
    Number,
    Bool,
    List(Box<Type>),
    Map(Box<Type>),
    Set(Box<Type>),
    Tuple(Vec<Type>),
    Object(Vec<(Vec<u8>, Type)>),
}

impl Type {
    fn is_primitive(&self) -> bool {
        matches!(self, Type::String | Type::Number | Type::Bool)
    }
    fn is_collection(&self) -> bool {
        matches!(self, Type::List(_) | Type::Map(_) | Type::Set(_))
    }
    fn elem(&self) -> Type {
        match self {
            Type::List(e) | Type::Map(e) | Type::Set(e) => (**e).clone(),
            _ => Type::Dynamic,
        }
    }
    fn attr(&self, name: &[u8]) -> Option<&Type> {
        match self {
            Type::Object(a) => find_sorted(a, name).map(|i| &a[i].1),
            _ => None,
        }
    }
    fn has_dynamic(&self) -> bool {
        match self {
            Type::Dynamic => true,
            Type::List(e) | Type::Map(e) | Type::Set(e) => e.has_dynamic(),
            Type::Tuple(ts) => ts.iter().any(|t| t.has_dynamic()),
            Type::Object(a) => a.iter().any(|(_, t)| t.has_dynamic()),
            _ => false,
        }
    }
    fn can_iterate(&self) -> bool {
        matches!(
            self,
            Type::List(_) | Type::Map(_) | Type::Set(_) | Type::Tuple(_) | Type::Object(_)
        )
    }
}

/// `TestConformance`: does `given` conform to `want` (`Dynamic` in `want`
/// matches anything)?
fn conforms(given: &Type, want: &Type) -> bool {
    match (given, want) {
        (_, Type::Dynamic) => true,
        (Type::List(a), Type::List(b))
        | (Type::Map(a), Type::Map(b))
        | (Type::Set(a), Type::Set(b)) => conforms(a, b),
        (Type::Tuple(a), Type::Tuple(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| conforms(x, y))
        }
        (Type::Object(a), Type::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((ka, x), (kb, y))| ka == kb && conforms(x, y))
        }
        (a, b) => a == b,
    }
}

/// cty values.
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub enum Value {
    /// Unknown value of a type; the flag is the "definitely not null" refinement.
    Unknown(Type, bool),
    Null(Type),
    Bool(bool),
    Number(BigFloat),
    String(Vec<u8>),
    List(Type, Vec<Value>),
    Set(Type, Vec<Value>),
    Map(Type, Vec<(Vec<u8>, Value)>),
    Tuple(Vec<Value>),
    Object(Vec<(Vec<u8>, Value)>),
}

const DYN: Value = Value::Unknown(Type::Dynamic, false);

impl Value {
    /// The value's cty type.
    pub fn ty(&self) -> Type {
        match self {
            Value::Unknown(t, _) | Value::Null(t) => t.clone(),
            Value::Bool(_) => Type::Bool,
            Value::Number(_) => Type::Number,
            Value::String(_) => Type::String,
            Value::List(t, _) => Type::List(Box::new(t.clone())),
            Value::Set(t, _) => Type::Set(Box::new(t.clone())),
            Value::Map(t, _) => Type::Map(Box::new(t.clone())),
            Value::Tuple(v) => Type::Tuple(v.iter().map(Value::ty).collect()),
            Value::Object(v) => Type::Object(v.iter().map(|(k, x)| (k.clone(), x.ty())).collect()),
        }
    }
    fn is_known(&self) -> bool {
        !matches!(self, Value::Unknown(..))
    }
    fn is_null(&self) -> bool {
        matches!(self, Value::Null(_))
    }
    fn definitely_not_null(&self) -> bool {
        match self {
            Value::Unknown(_, nn) => *nn,
            Value::Null(_) => false,
            _ => true,
        }
    }
    /// Re-type a dynamically typed null/unknown as an element of `ety`
    /// (what `ListVal`/`MapVal` do with raw values).
    fn retype(self, ety: &Type) -> Value {
        match self {
            Value::Null(Type::Dynamic) => Value::Null(ety.clone()),
            Value::Unknown(Type::Dynamic, nn) => Value::Unknown(ety.clone(), nn),
            v => v,
        }
    }
    fn elements(&self) -> Vec<(Value, Value)> {
        match self {
            Value::List(_, xs) | Value::Set(_, xs) | Value::Tuple(xs) => xs
                .iter()
                .enumerate()
                .map(|(i, x)| (Value::Number(BigFloat::from_i64(i as i64)), x.clone()))
                .collect(),
            Value::Map(_, kv) | Value::Object(kv) => kv
                .iter()
                .map(|(k, x)| (Value::String(k.clone()), x.clone()))
                .collect(),
            _ => Vec::new(),
        }
    }
    /// No unknowns anywhere (`IsWhollyKnown`).
    fn wholly_known_type(&self) -> bool {
        match self {
            Value::Null(_) => true,
            Value::Unknown(Type::Dynamic, _) => false,
            Value::Unknown(t, _) => !t.can_iterate() || !t.has_dynamic(),
            Value::List(_, xs) | Value::Set(_, xs) | Value::Tuple(xs) => {
                xs.iter().all(Value::wholly_known_type)
            }
            Value::Map(_, kv) | Value::Object(kv) => kv.iter().all(|(_, x)| x.wholly_known_type()),
            _ => true,
        }
    }
}

fn str_val(s: &[u8]) -> Value {
    Value::String(nfc(s))
}

fn unknown(t: Type) -> Value {
    Value::Unknown(t, false)
}

fn unknown_nn(t: Type) -> Value {
    // RefineNotNull on a DynamicPseudoType unknown is a no-op in cty.
    let nn = t != Type::Dynamic;
    Value::Unknown(t, nn)
}

/// `ObjectVal`: keys sorted; a later duplicate replaces an earlier one.
///
/// A stable sort keeps duplicates in their order, so the last of each run
/// of equal keys is the value that stays. (Inserting each key into the
/// sorted list moved the whole list for keys written in descending order:
/// 14 s for an object of 768 KiB.)
fn object_val(mut items: Vec<(Vec<u8>, Value)>) -> Value {
    items.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut out: Vec<(Vec<u8>, Value)> = Vec::with_capacity(items.len());
    for (k, v) in items {
        match out.last_mut() {
            Some((last, x)) if *last == k => *x = v,
            _ => out.push((k, v)),
        }
    }
    Value::Object(out)
}

fn first_elem_type(vals: &[Value]) -> Option<Type> {
    let mut ety = Type::Dynamic;
    for v in vals {
        let t = v.ty();
        if ety == Type::Dynamic {
            ety = t;
        } else if t != Type::Dynamic && t != ety {
            return None;
        }
    }
    Some(ety)
}

/// `CanListVal` + `ListVal`.
fn list_val(vals: Vec<Value>) -> Option<Value> {
    let ety = first_elem_type(&vals)?;
    Some(Value::List(
        ety.clone(),
        vals.into_iter().map(|v| v.retype(&ety)).collect(),
    ))
}

/// `CanMapVal` + `MapVal` (keys sorted, unique).
fn map_val(items: Vec<(Vec<u8>, Value)>) -> Option<Value> {
    let vals: Vec<Value> = items.iter().map(|(_, v)| v.clone()).collect();
    let ety = first_elem_type(&vals)?;
    match object_val(items) {
        Value::Object(kv) => Some(Value::Map(
            ety.clone(),
            kv.into_iter().map(|(k, v)| (k, v.retype(&ety))).collect(),
        )),
        _ => None,
    }
}

/// Why an evaluation could not produce a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// An error diagnostic / conversion error.
    Error,
    /// The Go implementation panics (the oracle reports `P`).
    Panic,
    /// A number too large to format exactly.
    TooBig,
}

/// Evaluation failure for a whole body.
#[derive(Debug, PartialEq, Eq)]
pub enum EvalError {
    /// Some attribute produced error diagnostics (or a JSON-incompatible value).
    Error,
    /// The Go implementation would panic.
    Panic,
    /// Number too large to handle exactly.
    TooBig,
}

type CR = Result<Value, Fail>;
type Conv = Rc<dyn Fn(&Value) -> CR>;

fn num_text(f: &BigFloat) -> Result<Vec<u8>, Fail> {
    f.text_f_shortest(MAX_BITS).ok_or(Fail::TooBig)
}

// ---------------------------------------------------------------------------
// cty/convert

/// `convert.Convert(v, want)`, lossy conversions included (cty's non-safe conversions).
pub fn convert(v: &Value, want: &Type) -> CR {
    let t = v.ty();
    if t == *want {
        return Ok(v.clone());
    }
    match get_conversion(&t, want, true) {
        None => Err(Fail::Error),
        Some(c) => c(v),
    }
}

/// `dynamicReplace`
fn dynamic_replace(inp: &Type, out: &Type) -> Type {
    if *inp == Type::Dynamic {
        return out.clone();
    }
    match out {
        Type::Dynamic => inp.clone(),
        Type::String | Type::Number | Type::Bool => out.clone(),
        Type::Map(oe) => match inp {
            Type::Map(ie) => Type::Map(Box::new(dynamic_replace(ie, oe))),
            Type::Object(a) => {
                let tys: Vec<Type> = a.iter().map(|(_, t)| t.clone()).collect();
                let u = unify(&tys, true).0.unwrap_or(Type::Dynamic);
                Type::Map(Box::new(dynamic_replace(&u, oe)))
            }
            _ => out.clone(),
        },
        Type::Object(oa) => {
            let mut res = Vec::new();
            match inp {
                Type::Map(ie) => {
                    for (k, t) in oa {
                        res.push((k.clone(), dynamic_replace(ie, t)));
                    }
                }
                Type::Object(_) => {
                    for (k, t) in oa {
                        match inp.attr(k) {
                            None => res.push((k.clone(), t.clone())),
                            Some(it) => res.push((k.clone(), dynamic_replace(it, t))),
                        }
                    }
                }
                _ => {}
            }
            Type::Object(res)
        }
        Type::Set(oe) | Type::List(oe) => {
            let wrap = |t: Type| {
                if matches!(out, Type::Set(_)) {
                    Type::Set(Box::new(t))
                } else {
                    Type::List(Box::new(t))
                }
            };
            match inp {
                Type::Set(ie) | Type::List(ie) => wrap(dynamic_replace(ie, oe)),
                Type::Tuple(ts) => {
                    let u = unify(ts, true).0.unwrap_or(Type::Dynamic);
                    wrap(dynamic_replace(&u, oe))
                }
                _ => out.clone(),
            }
        }
        Type::Tuple(ots) => {
            let its = match inp {
                Type::Tuple(t) => t.clone(),
                _ => Vec::new(),
            };
            Type::Tuple(
                ots.iter()
                    .enumerate()
                    .map(|(i, ot)| dynamic_replace(its.get(i).unwrap_or(&Type::Dynamic), ot))
                    .collect(),
            )
        }
    }
}

/// `getConversion`: the wrapper that handles unknown and null inputs.
fn get_conversion(inp: &Type, out: &Type, unsafe_: bool) -> Option<Conv> {
    let known = get_conversion_known(inp, out, unsafe_)?;
    let out = out.clone();
    Some(Rc::new(move |v: &Value| {
        if out == Type::Dynamic {
            return Ok(v.clone());
        }
        match v {
            Value::Unknown(t, nn) => Ok(Value::Unknown(dynamic_replace(t, &out), *nn)),
            Value::Null(t) => Ok(Value::Null(dynamic_replace(t, &out))),
            _ => known(v),
        }
    }))
}

fn get_conversion_known(inp: &Type, out: &Type, unsafe_: bool) -> Option<Conv> {
    if *out == Type::Dynamic {
        return Some(Rc::new(|v: &Value| Ok(v.clone())));
    }
    if unsafe_ && *inp == Type::Dynamic {
        let out = out.clone();
        return Some(Rc::new(move |v: &Value| {
            convert(v, &out).map_err(|e| if e == Fail::Error { Fail::Error } else { e })
        }));
    }
    if inp.is_primitive() && out.is_primitive() {
        return match (inp, out) {
            (Type::Number, Type::String) => Some(Rc::new(|v: &Value| match v {
                Value::Number(f) => Ok(str_val(&num_text(f)?)),
                _ => Err(Fail::Panic),
            })),
            (Type::Bool, Type::String) => Some(Rc::new(|v: &Value| match v {
                Value::Bool(b) => Ok(Value::String(if *b {
                    b"true".to_vec()
                } else {
                    b"false".to_vec()
                })),
                _ => Err(Fail::Panic),
            })),
            (Type::String, Type::Number) if unsafe_ => Some(Rc::new(|v: &Value| match v {
                Value::String(s) => match BigFloat::parse(s, 512) {
                    Some(f) => Ok(Value::Number(f)),
                    None => Err(Fail::Error),
                },
                _ => Err(Fail::Panic),
            })),
            (Type::String, Type::Bool) if unsafe_ => Some(Rc::new(|v: &Value| match v {
                Value::String(s) => match s.as_slice() {
                    b"true" | b"1" => Ok(Value::Bool(true)),
                    b"false" | b"0" => Ok(Value::Bool(false)),
                    _ => Err(Fail::Error),
                },
                _ => Err(Fail::Panic),
            })),
            _ => None,
        };
    }
    match (inp, out) {
        (Type::Object(_), Type::Object(_)) => conv_object_to_object(inp, out, unsafe_),
        (Type::Tuple(_), Type::Tuple(_)) => conv_tuple_to_tuple(inp, out, unsafe_),
        (Type::List(ie) | Type::Set(ie), Type::List(oe)) => {
            if ie == oe {
                return Some(conv_collection_to_list((**oe).clone(), None));
            }
            let c = get_conversion(ie, oe, unsafe_)?;
            Some(conv_collection_to_list((**oe).clone(), Some(c)))
        }
        // Sets cannot be constructed without functions.
        (_, Type::Set(_)) => None,
        (Type::Map(ie), Type::Map(oe)) => {
            let c = get_conversion(ie, oe, unsafe_)?;
            Some(conv_collection_to_map((**oe).clone(), c))
        }
        (Type::Tuple(_), Type::List(oe)) => conv_tuple_to_list(inp, oe, unsafe_),
        (Type::Object(_), Type::Map(oe)) => conv_object_to_map(inp, oe, unsafe_),
        (Type::Map(_), Type::Object(_)) if unsafe_ => conv_map_to_object(inp, out, unsafe_),
        _ => None,
    }
}

fn conv_object_to_object(inp: &Type, out: &Type, unsafe_: bool) -> Option<Conv> {
    let Type::Object(oa) = out else { return None };
    let mut convs: Vec<(Vec<u8>, Option<Conv>)> = Vec::new();
    for (name, oty) in oa {
        let ity = inp.attr(name)?;
        if ity == oty {
            convs.push((name.clone(), None));
            continue;
        }
        convs.push((name.clone(), Some(get_conversion(ity, oty, unsafe_)?)));
    }
    Some(Rc::new(move |v: &Value| {
        let Value::Object(kv) = v else {
            return Err(Fail::Panic);
        };
        let mut res = Vec::new();
        for (name, val) in kv {
            // `convs` is in the order of `oa`
            let Some((_, c)) = find_sorted(&convs, name).map(|i| &convs[i]) else {
                continue;
            };
            let val = match c {
                Some(c) => c(val)?,
                None => val.clone(),
            };
            res.push((name.clone(), val));
        }
        Ok(object_val(res))
    }))
}

fn conv_tuple_to_tuple(inp: &Type, out: &Type, unsafe_: bool) -> Option<Conv> {
    let (Type::Tuple(it), Type::Tuple(ot)) = (inp, out) else {
        return None;
    };
    if it.len() != ot.len() {
        return None;
    }
    let mut convs: Vec<Option<Conv>> = Vec::new();
    for (i, o) in it.iter().zip(ot) {
        if i == o {
            convs.push(None);
        } else {
            convs.push(Some(get_conversion(i, o, unsafe_)?));
        }
    }
    Some(Rc::new(move |v: &Value| {
        let Value::Tuple(xs) = v else {
            return Err(Fail::Panic);
        };
        let mut res = Vec::new();
        for (x, c) in xs.iter().zip(&convs) {
            res.push(match c {
                Some(c) => c(x)?,
                None => x.clone(),
            });
        }
        Ok(Value::Tuple(res))
    }))
}

fn conv_collection_to_list(ety: Type, conv: Option<Conv>) -> Conv {
    Rc::new(move |v: &Value| {
        // cty applies this to tuples too (see unify_structural_as).
        let mut elems = Vec::new();
        for (_, x) in v.elements() {
            elems.push(match &conv {
                Some(c) => c(&x)?,
                None => x,
            });
        }
        if elems.is_empty() {
            let t = if ety != Type::Dynamic {
                ety.clone()
            } else {
                match v.ty() {
                    Type::List(e) | Type::Set(e) => *e,
                    // `ElementType()` of a tuple type panics.
                    _ => return Err(Fail::Panic),
                }
            };
            return Ok(Value::List(t, Vec::new()));
        }
        list_val(elems).ok_or(Fail::Error)
    })
}

fn conv_collection_to_map(ety: Type, conv: Conv) -> Conv {
    Rc::new(move |v: &Value| {
        let mut elems = Vec::new();
        for (k, x) in v.elements() {
            let Value::String(k) = k else {
                return Err(Fail::Panic);
            };
            elems.push((k, conv(&x)?));
        }
        if elems.is_empty() {
            let t = if ety != Type::Dynamic {
                ety.clone()
            } else {
                match v.ty() {
                    Type::Map(e) => *e,
                    _ => return Err(Fail::Panic),
                }
            };
            return Ok(Value::Map(t, Vec::new()));
        }
        if ety.is_collection() || matches!(ety, Type::Object(_)) {
            elems = unify_collection_elements(elems, false)?;
        }
        map_val(elems).ok_or(Fail::Error)
    })
}

fn conv_tuple_to_list(inp: &Type, list_ety: &Type, unsafe_: bool) -> Option<Conv> {
    let Type::Tuple(etys) = inp else { return None };
    if etys.is_empty() {
        let t = list_ety.clone();
        return Some(Rc::new(move |_: &Value| {
            Ok(Value::List(t.clone(), Vec::new()))
        }));
    }
    let mut lety = list_ety.clone();
    if lety == Type::Dynamic {
        lety = unify(etys, unsafe_).0?;
        if lety == Type::Dynamic && etys.iter().any(|t| *t != Type::Dynamic) {
            return None;
        }
    }
    let mut convs: Vec<Option<Conv>> = Vec::new();
    for t in etys {
        if *t == lety {
            convs.push(None);
        } else {
            convs.push(Some(get_conversion(t, &lety, unsafe_)?));
        }
    }
    Some(Rc::new(move |v: &Value| {
        let Value::Tuple(xs) = v else {
            return Err(Fail::Panic);
        };
        let mut elems = Vec::new();
        for (x, c) in xs.iter().zip(&convs) {
            elems.push(match c {
                Some(c) => c(x)?,
                None => x.clone(),
            });
        }
        let elems = unify_list_elements(elems, unsafe_)?;
        list_val(elems).ok_or(Fail::Error)
    }))
}

fn conv_object_to_map(inp: &Type, map_ety: &Type, unsafe_: bool) -> Option<Conv> {
    let Type::Object(atys) = inp else { return None };
    if atys.is_empty() {
        let t = map_ety.clone();
        return Some(Rc::new(move |_: &Value| {
            Ok(Value::Map(t.clone(), Vec::new()))
        }));
    }
    let mut mety = map_ety.clone();
    if mety == Type::Dynamic {
        let tys: Vec<Type> = atys.iter().map(|(_, t)| t.clone()).collect();
        mety = unify(&tys, unsafe_).0?;
    }
    let mut convs: Vec<(Vec<u8>, Conv)> = Vec::new();
    for (name, t) in atys {
        if *t == mety {
            continue;
        }
        convs.push((name.clone(), get_conversion(t, &mety, unsafe_)?));
    }
    Some(Rc::new(move |v: &Value| {
        let Value::Object(kv) = v else {
            return Err(Fail::Panic);
        };
        let mut elems = Vec::new();
        for (k, x) in kv {
            // `convs` is a part of `atys`, in its order
            let x = match find_sorted(&convs, k) {
                Some(i) => (convs[i].1)(x)?,
                None => x.clone(),
            };
            elems.push((k.clone(), x));
        }
        if mety.is_collection() || matches!(mety, Type::Object(_)) {
            elems = unify_collection_elements(elems, unsafe_)?;
        }
        map_val(elems).ok_or(Fail::Error)
    }))
}

fn conv_map_to_object(inp: &Type, out: &Type, unsafe_: bool) -> Option<Conv> {
    let Type::Object(oa) = out else { return None };
    let mety = inp.elem();
    let mut convs: Vec<(Vec<u8>, Conv)> = Vec::new();
    for (name, t) in oa {
        if *t == mety {
            continue;
        }
        convs.push((name.clone(), get_conversion(&mety, t, unsafe_)?));
    }
    let names: Vec<Vec<u8>> = oa.iter().map(|(k, _)| k.clone()).collect();
    Some(Rc::new(move |v: &Value| {
        let Value::Map(_, kv) = v else {
            return Err(Fail::Panic);
        };
        // `names` and `convs` are in the order of `oa`, `kv` and so `elems`
        // in key order
        let mut elems = Vec::new();
        for (k, x) in kv {
            if names.binary_search(k).is_err() {
                continue;
            }
            let x = match find_sorted(&convs, k) {
                Some(i) => (convs[i].1)(x)?,
                None => x.clone(),
            };
            elems.push((k.clone(), x));
        }
        for n in &names {
            if find_sorted(&elems, n).is_none() {
                return Err(Fail::Error);
            }
        }
        Ok(object_val(elems))
    }))
}

/// `conversionUnifyCollectionElements`
fn unify_collection_elements(
    elems: Vec<(Vec<u8>, Value)>,
    unsafe_: bool,
) -> Result<Vec<(Vec<u8>, Value)>, Fail> {
    let tys: Vec<Type> = elems.iter().map(|(_, v)| v.ty()).collect();
    let u = unify(&tys, unsafe_).0.ok_or(Fail::Error)?;
    let mut out = Vec::new();
    for (k, v) in elems {
        if v.ty() == u {
            out.push((k, v));
            continue;
        }
        // A missing conversion is a nil function call in Go.
        let c = get_conversion(&v.ty(), &u, unsafe_).ok_or(Fail::Panic)?;
        out.push((k, c(&v)?));
    }
    Ok(out)
}

/// `conversionUnifyListElements`
fn unify_list_elements(elems: Vec<Value>, unsafe_: bool) -> Result<Vec<Value>, Fail> {
    let tys: Vec<Type> = elems.iter().map(Value::ty).collect();
    let u = unify(&tys, unsafe_).0.ok_or(Fail::Error)?;
    let mut out = Vec::new();
    for v in elems {
        if v.ty() == u {
            out.push(v);
            continue;
        }
        let c = get_conversion(&v.ty(), &u, unsafe_).ok_or(Fail::Panic)?;
        out.push(c(&v)?);
    }
    Ok(out)
}

type Unified = (Option<Type>, Vec<Option<Conv>>);

/// `convert.unify`
fn unify(types: &[Type], unsafe_: bool) -> Unified {
    if types.is_empty() {
        return (None, Vec::new());
    }
    let (mut map_c, mut list_c, mut set_c, mut obj_c, mut tup_c, mut dyn_c) = (0, 0, 0, 0, 0, 0);
    for t in types {
        match t {
            Type::Map(_) => map_c += 1,
            Type::List(_) => list_c += 1,
            Type::Set(_) => set_c += 1,
            Type::Object(_) => obj_c += 1,
            Type::Tuple(_) => tup_c += 1,
            Type::Dynamic => dyn_c += 1,
            _ => {}
        }
    }
    let n = types.len();
    if map_c > 0 && map_c + dyn_c == n {
        return unify_collection_types(Kind::Map, types, unsafe_, dyn_c > 0);
    } else if map_c > 0 && map_c + obj_c + dyn_c == n {
        let r = unify_objects_as_maps(types, unsafe_);
        if matches!(r.0, Some(Type::Map(_))) {
            return r;
        }
    } else if list_c > 0 && list_c + dyn_c == n {
        return unify_collection_types(Kind::List, types, unsafe_, dyn_c > 0);
    } else if list_c > 0 && list_c + tup_c + dyn_c == n {
        let r = unify_tuples_as_list(types, unsafe_);
        if matches!(r.0, Some(Type::List(_))) {
            return r;
        }
    } else if set_c > 0 && set_c + dyn_c == n {
        return unify_collection_types(Kind::Set, types, unsafe_, dyn_c > 0);
    } else if obj_c > 0 && obj_c + dyn_c == n {
        return unify_object_types(types, unsafe_, dyn_c > 0);
    } else if tup_c > 0 && tup_c + dyn_c == n {
        return unify_tuple_types(types, unsafe_, dyn_c > 0);
    } else if obj_c > 0 && tup_c > 0 {
        return (None, Vec::new());
    }
    let classes = type_classes(types);
    let order = classes
        .as_ref()
        .and_then(|(reps, class)| sort_type_classes(types, reps, class))
        .unwrap_or_else(|| sort_types(types));
    // A candidate that one of the types cannot be converted to fails the
    // same way as every later candidate of the same type: tried once, not
    // once per element (a thousand numbers and one bool tried each number
    // against all the others).
    let mut failed = vec![false; classes.as_ref().map_or(0, |(reps, _)| reps.len())];
    'pref: for want_idx in order {
        if let Some((_, class)) = &classes {
            if failed[class[want_idx]] {
                continue;
            }
        }
        let want = &types[want_idx];
        let mut convs: Vec<Option<Conv>> = Vec::new();
        for (i, t) in types.iter().enumerate() {
            if i == want_idx || t == want {
                convs.push(None);
                continue;
            }
            match get_conversion(t, want, unsafe_) {
                None => {
                    if let Some((_, class)) = &classes {
                        failed[class[want_idx]] = true;
                    }
                    continue 'pref;
                }
                Some(c) => convs.push(Some(c)),
            }
        }
        return (Some(want.clone()), convs);
    }
    (None, Vec::new())
}

/// Distinct types that [`type_classes`] tells apart, at most: past them
/// [`unify`] compares every type with every other, as `sortTypes` does.
const MAX_TYPE_CLASSES: usize = 64;

/// The distinct types of `tys` (the index of the first of each, in order)
/// and the class of every type, or `None` past [`MAX_TYPE_CLASSES`].
fn type_classes(tys: &[Type]) -> Option<(Vec<usize>, Vec<usize>)> {
    let mut reps: Vec<usize> = Vec::new();
    let mut class = Vec::with_capacity(tys.len());
    for (i, t) in tys.iter().enumerate() {
        match reps.iter().position(|&r| tys[r] == *t) {
            Some(c) => class.push(c),
            None if reps.len() == MAX_TYPE_CLASSES => return None,
            None => {
                class.push(reps.len());
                reps.push(i);
            }
        }
    }
    Some((reps, class))
}

/// [`sort_types`] computed on the classes of identical types: the same
/// order, without comparing every type with every other (the square of the
/// number of elements in time, and in memory for the edges).
///
/// `compare_types` gives the same answer for identical types, so an edge
/// runs from every type of one class to every type of another or none does,
/// and a type has the same in-degree as the others of its class. Each one
/// taken from the queue lowers the in-degree of the classes after its own by
/// one; the types of the classes that reach zero join the queue together, in
/// the order of their indices, as Go's loop over the edges adds them. That
/// needs `compare_types(a, b) == -compare_types(b, a)` (so an edge does not
/// depend on which index comes first): `None` if two classes break it.
fn sort_type_classes(tys: &[Type], reps: &[usize], class: &[usize]) -> Option<Vec<usize>> {
    let m = reps.len();
    // before[a * m + b]: an edge from every type of class a to every type of b
    let mut before = vec![false; m * m];
    for a in 0..m {
        let ta = &tys[reps[a]];
        if compare_types(ta, ta) != 0 {
            return None;
        }
        for b in a + 1..m {
            let tb = &tys[reps[b]];
            let c = compare_types(ta, tb);
            if compare_types(tb, ta) != -c {
                return None;
            }
            if c < 0 {
                before[a * m + b] = true;
            } else if c > 0 {
                before[b * m + a] = true;
            }
        }
    }
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); m];
    for (i, &c) in class.iter().enumerate() {
        members[c].push(i);
    }
    let mut indeg: Vec<usize> = (0..m)
        .map(|b| (0..m).filter(|&a| before[a * m + b]).map(|a| members[a].len()).sum())
        .collect();
    let mut result: Vec<usize> = (0..tys.len()).filter(|&i| indeg[class[i]] == 0).collect();
    let mut freed = Vec::new();
    let mut head = 0;
    while head < result.len() {
        let a = class[result[head]];
        head += 1;
        for b in 0..m {
            if before[a * m + b] {
                indeg[b] -= 1;
                if indeg[b] == 0 {
                    freed.extend_from_slice(&members[b]);
                }
            }
        }
        freed.sort_unstable();
        result.append(&mut freed);
    }
    // Go's result slice is pre-sized; unfilled slots hold index 0.
    result.resize(tys.len(), 0);
    Some(result)
}

#[derive(Clone, Copy)]
enum Kind {
    List,
    Map,
    Set,
}

fn wrap_kind(k: Kind, t: Type) -> Type {
    match k {
        Kind::List => Type::List(Box::new(t)),
        Kind::Map => Type::Map(Box::new(t)),
        Kind::Set => Type::Set(Box::new(t)),
    }
}

fn convs_to(types: &[Type], ret: &Type, unsafe_: bool) -> Option<Vec<Option<Conv>>> {
    let mut convs = Vec::new();
    for t in types {
        if t == ret {
            convs.push(None);
            continue;
        }
        convs.push(Some(get_conversion(t, ret, unsafe_)?));
    }
    Some(convs)
}

fn unify_all_as_dynamic(types: &[Type]) -> Unified {
    let convs = types
        .iter()
        .map(|_| Some(Rc::new(|_: &Value| Ok(DYN)) as Conv))
        .collect();
    (Some(Type::Dynamic), convs)
}

fn unify_collection_types(k: Kind, types: &[Type], unsafe_: bool, has_dyn: bool) -> Unified {
    if has_dyn {
        return unify_all_as_dynamic(types);
    }
    let etys: Vec<Type> = types.iter().map(Type::elem).collect();
    let Some(e) = unify(&etys, unsafe_).0 else {
        return (None, Vec::new());
    };
    let ret = wrap_kind(k, e);
    match convs_to(types, &ret, unsafe_) {
        None => (None, Vec::new()),
        Some(c) => (Some(ret), c),
    }
}

fn unify_object_types(types: &[Type], unsafe_: bool, has_dyn: bool) -> Unified {
    if has_dyn {
        return unify_all_as_dynamic(types);
    }
    let Type::Object(first) = &types[0] else {
        return (None, Vec::new());
    };
    for t in &types[1..] {
        let Type::Object(a) = t else {
            return (None, Vec::new());
        };
        if a.len() != first.len() || a.iter().any(|(k, _)| find_sorted(first, k).is_none()) {
            return unify_object_types_to_map(types, unsafe_);
        }
    }
    let mut ret = Vec::new();
    for (name, _) in first {
        let across: Vec<Type> = types
            .iter()
            .map(|t| t.attr(name).cloned().unwrap_or(Type::Dynamic))
            .collect();
        match unify(&across, unsafe_).0 {
            None => return (None, Vec::new()),
            Some(u) => ret.push((name.clone(), u)),
        }
    }
    let ret = Type::Object(ret);
    match convs_to(types, &ret, unsafe_) {
        None => unify_object_types_to_map(types, unsafe_),
        Some(c) => (Some(ret), c),
    }
}

fn unify_object_types_to_map(types: &[Type], unsafe_: bool) -> Unified {
    let mut atys = Vec::new();
    for t in types {
        if let Type::Object(a) = t {
            atys.extend(a.iter().map(|(_, t)| t.clone()));
        }
    }
    let Some(e) = unify(&atys, unsafe_).0 else {
        return (None, Vec::new());
    };
    let ret = Type::Map(Box::new(e));
    match convs_to(types, &ret, unsafe_) {
        None => (None, Vec::new()),
        Some(c) => (Some(ret), c),
    }
}

fn unify_tuple_types(types: &[Type], unsafe_: bool, has_dyn: bool) -> Unified {
    if has_dyn {
        return unify_all_as_dynamic(types);
    }
    let Type::Tuple(first) = &types[0] else {
        return (None, Vec::new());
    };
    for t in &types[1..] {
        let Type::Tuple(e) = t else {
            return (None, Vec::new());
        };
        if e.len() != first.len() {
            return unify_tuple_types_to_list(types, unsafe_);
        }
    }
    let mut ret = Vec::new();
    for i in 0..first.len() {
        let across: Vec<Type> = types
            .iter()
            .map(|t| match t {
                Type::Tuple(e) => e[i].clone(),
                _ => Type::Dynamic,
            })
            .collect();
        match unify(&across, unsafe_).0 {
            None => return (None, Vec::new()),
            Some(u) => ret.push(u),
        }
    }
    let ret = Type::Tuple(ret);
    match convs_to(types, &ret, unsafe_) {
        None => unify_tuple_types_to_list(types, unsafe_),
        Some(c) => (Some(ret), c),
    }
}

fn unify_tuple_types_to_list(types: &[Type], unsafe_: bool) -> Unified {
    let mut etys = Vec::new();
    for t in types {
        if let Type::Tuple(e) = t {
            etys.extend(e.iter().cloned());
        }
    }
    let Some(e) = unify(&etys, unsafe_).0 else {
        return (None, Vec::new());
    };
    let ret = Type::List(Box::new(e));
    match convs_to(types, &ret, unsafe_) {
        None => (None, Vec::new()),
        Some(c) => (Some(ret), c),
    }
}

/// `unifyTuplesAsList` / `unifyObjectsAsMaps`, including the composed
/// conversion that (as in cty) applies the second step to the original input.
fn unify_structural_as(types: &[Type], unsafe_: bool, lists: bool) -> Unified {
    let is_struct = |t: &Type| {
        if lists {
            matches!(t, Type::Tuple(_))
        } else {
            matches!(t, Type::Object(_))
        }
    };
    let idxs: Vec<usize> = (0..types.len()).filter(|&i| is_struct(&types[i])).collect();
    let structs: Vec<Type> = idxs.iter().map(|&i| types[i].clone()).collect();
    let (ty, sconvs) = if lists {
        unify_tuple_types_to_list(&structs, unsafe_)
    } else {
        unify_object_types_to_map(&structs, unsafe_)
    };
    let Some(ty) = ty else {
        return (None, Vec::new());
    };
    let ok_kind = |t: &Type| {
        if lists {
            matches!(t, Type::List(_))
        } else {
            matches!(t, Type::Map(_))
        }
    };
    if !ok_kind(&ty) {
        return (None, Vec::new());
    }
    let mut replaced = types.to_vec();
    for &i in &idxs {
        replaced[i] = ty.clone();
    }
    let (nt, mut convs) = unify(&replaced, unsafe_);
    match &nt {
        Some(t) if ok_kind(t) => {}
        _ => return (None, Vec::new()),
    }
    for (j, &i) in idxs.iter().enumerate() {
        let sc = sconvs[j].clone();
        let second = convs[i].clone();
        convs[i] = match (sc, second) {
            (sc, None) => sc,
            (Some(sc), Some(second)) => Some(Rc::new(move |v: &Value| {
                sc(v)?;
                second(v)
            })),
            (None, Some(second)) => Some(second),
        };
    }
    (nt, convs)
}

fn unify_tuples_as_list(types: &[Type], unsafe_: bool) -> Unified {
    unify_structural_as(types, unsafe_, true)
}

fn unify_objects_as_maps(types: &[Type], unsafe_: bool) -> Unified {
    unify_structural_as(types, unsafe_, false)
}

/// `sortTypes`: Kahn's algorithm with a FIFO queue.
fn sort_types(tys: &[Type]) -> Vec<usize> {
    let l = tys.len();
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); l];
    for i in 0..l.saturating_sub(1) {
        for j in i + 1..l {
            let c = compare_types(&tys[i], &tys[j]);
            if c < 0 {
                edges[i].push(j);
            } else if c > 0 {
                edges[j].push(i);
            }
        }
    }
    let mut indeg = vec![0usize; l];
    for outs in &edges {
        for &j in outs {
            indeg[j] += 1;
        }
    }
    let mut result: Vec<usize> = (0..l).filter(|&i| indeg[i] == 0).collect();
    let mut head = 0;
    while head < result.len() {
        let i = result[head];
        head += 1;
        for &j in &edges[i] {
            indeg[j] -= 1;
            if indeg[j] == 0 {
                result.push(j);
            }
        }
    }
    // Go's result slice is pre-sized; unfilled slots hold index 0.
    while result.len() < l {
        result.push(0);
    }
    result
}

fn compare_types(a: &Type, b: &Type) -> i32 {
    if *a == Type::Dynamic || *b == Type::Dynamic {
        if *a != Type::Dynamic {
            return -1;
        }
        if *b != Type::Dynamic {
            return 1;
        }
        return 0;
    }
    if a.is_primitive() && b.is_primitive() && (*a == Type::String || *b == Type::String) {
        if *a != Type::String {
            return 1;
        }
        if *b != Type::String {
            return -1;
        }
        return 0;
    }
    match (a, b) {
        (Type::List(x), Type::List(y))
        | (Type::Set(x), Type::Set(y))
        | (Type::Map(x), Type::Map(y)) => return compare_types(x, y),
        _ => {}
    }
    let (mut a, mut b, mut swap) = (a, b, 1);
    if matches!(
        (a, b),
        (Type::Tuple(_), Type::List(_))
            | (Type::Object(_), Type::Map(_))
            | (Type::Set(_), Type::Tuple(_))
            | (Type::Set(_), Type::List(_))
    ) {
        core::mem::swap(&mut a, &mut b);
        swap = -1;
    }
    if matches!(b, Type::Set(_)) && matches!(a, Type::Tuple(_) | Type::List(_)) {
        return -swap;
    }
    if matches!(
        (a, b),
        (Type::List(_), Type::Tuple(_)) | (Type::Map(_), Type::Object(_))
    ) {
        return -swap;
    }
    let pairwise = |pairs: Vec<(&Type, &Type)>| {
        let (mut asup, mut bsup) = (false, false);
        for (x, y) in pairs {
            let c = compare_types(x, y);
            if c < 0 {
                asup = true;
            } else if c > 0 {
                bsup = true;
            }
        }
        match (asup, bsup) {
            (true, false) => -swap,
            (false, true) => swap,
            _ => 0,
        }
    };
    match (a, b) {
        (Type::Object(x), Type::Object(y)) => {
            if x.len() != y.len() {
                return 0;
            }
            let mut pairs = Vec::new();
            for (k, t) in x {
                match b.attr(k) {
                    None => return 0,
                    Some(u) => pairs.push((t, u)),
                }
            }
            pairwise(pairs)
        }
        (Type::Tuple(x), Type::Tuple(y)) => {
            if x.len() != y.len() {
                return 0;
            }
            pairwise(x.iter().zip(y.iter()).collect())
        }
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// cty value operations

fn raw_number_equal(a: &BigFloat, b: &BigFloat) -> Result<bool, Fail> {
    if a.sign() != b.sign() {
        return Ok(false);
    }
    let (ai, aa) = a.int();
    let (bi, ba) = b.int();
    if aa != ba {
        return Ok(false);
    }
    if aa == Accuracy::Exact {
        return Ok(match (ai, bi) {
            (Some(x), Some(y)) => x.cmp(&y) == Ordering::Equal,
            _ => false,
        });
    }
    let mut x = num_text(a)?;
    let mut y = num_text(b)?;
    if x == b"-0" {
        x = b"0".to_vec();
    }
    if y == b"-0" {
        y = b"0".to_vec();
    }
    Ok(x == y)
}

/// `Value.Equals` (no marks, no range refinements beyond not-null).
fn equals(a: &Value, b: &Value) -> CR {
    let unk = || Ok(unknown_nn(Type::Bool));
    if a.is_null() && b.definitely_not_null() || b.is_null() && a.definitely_not_null() {
        return Ok(Value::Bool(false));
    }
    let (ak, bk) = (a.is_known(), b.is_known());
    if !ak && !bk {
        return unk();
    }
    if ak && !bk {
        return if a.is_null() || b.ty().has_dynamic() {
            unk()
        } else if a.ty() != b.ty() {
            Ok(Value::Bool(false))
        } else {
            unk()
        };
    }
    if bk && !ak {
        return if b.is_null() || a.ty().has_dynamic() {
            unk()
        } else if b.ty() != a.ty() {
            Ok(Value::Bool(false))
        } else {
            unk()
        };
    }
    match (a.is_null(), b.is_null()) {
        (true, true) => return Ok(Value::Bool(true)),
        (true, false) | (false, true) => return Ok(Value::Bool(false)),
        _ => {}
    }
    if !a.wholly_known_type() || !b.wholly_known_type() {
        let (at, bt) = (a.ty(), b.ty());
        if !conforms(&at, &bt) && !conforms(&bt, &at) {
            return Ok(Value::Bool(false));
        }
        return unk();
    }
    if a.ty() != b.ty() {
        return Ok(Value::Bool(false));
    }
    let all = |pairs: Vec<(&Value, &Value)>| -> CR {
        for (x, y) in pairs {
            match equals(x, y)? {
                Value::Bool(true) => {}
                Value::Bool(false) => return Ok(Value::Bool(false)),
                _ => return unk(),
            }
        }
        Ok(Value::Bool(true))
    };
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Bool(raw_number_equal(x, y)?)),
        (Value::Bool(x), Value::Bool(y)) => Ok(Value::Bool(x == y)),
        (Value::String(x), Value::String(y)) => Ok(Value::Bool(x == y)),
        (Value::Tuple(x), Value::Tuple(y)) => all(x.iter().zip(y.iter()).collect()),
        (Value::List(_, x), Value::List(_, y)) => {
            if x.len() != y.len() {
                return Ok(Value::Bool(false));
            }
            all(x.iter().zip(y.iter()).collect())
        }
        (Value::Object(x), Value::Object(y)) => all(x
            .iter()
            .zip(y.iter())
            .map(|((_, p), (_, q))| (p, q))
            .collect()),
        (Value::Map(_, x), Value::Map(_, y)) => {
            if x.len() != y.len() || x.iter().zip(y.iter()).any(|((k, _), (l, _))| k != l) {
                return Ok(Value::Bool(false));
            }
            all(x
                .iter()
                .zip(y.iter())
                .map(|((_, p), (_, q))| (p, q))
                .collect())
        }
        _ => Err(Fail::Panic),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Bin(BinOp),
    Neg,
    Not,
}

fn op_type(op: Op) -> Type {
    match op {
        Op::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod) | Op::Neg => {
            Type::Number
        }
        _ => Type::Bool,
    }
}

fn param_type(op: Op) -> Type {
    match op {
        Op::Bin(BinOp::Eq | BinOp::Ne) => Type::Dynamic,
        Op::Bin(BinOp::Or | BinOp::And) | Op::Not => Type::Bool,
        _ => Type::Number,
    }
}

fn allows_unknown(op: Op) -> bool {
    matches!(
        op,
        Op::Bin(BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    )
}

/// `function.Function.Call` for the operator functions.
fn call_op(op: Op, args: &[Value]) -> CR {
    let pty = param_type(op);
    for a in args {
        if a.is_null() && !matches!(op, Op::Bin(BinOp::Eq | BinOp::Ne)) {
            return Err(Fail::Error);
        }
        let t = a.ty();
        if t != Type::Dynamic && !conforms(&t, &pty) {
            return Err(Fail::Error);
        }
    }
    if !allows_unknown(op) && args.iter().any(|a| !a.is_known()) {
        return Ok(unknown_nn(op_type(op)));
    }
    // Impl panics are recovered by Call and become errors.
    let r = op_impl(op, args);
    match r {
        Err(Fail::Panic) => Err(Fail::Error),
        r => r,
    }
}

fn num2(args: &[Value]) -> Option<(&BigFloat, &BigFloat)> {
    match (&args[0], &args[1]) {
        (Value::Number(a), Value::Number(b)) => Some((a, b)),
        _ => None,
    }
}

fn op_impl(op: Op, args: &[Value]) -> CR {
    let nan = |_| Fail::Error;
    match op {
        Op::Not => match &args[0] {
            Value::Bool(b) => Ok(Value::Bool(!b)),
            _ => Ok(unknown_nn(Type::Bool)),
        },
        Op::Neg => match &args[0] {
            Value::Number(f) => Ok(Value::Number(BigFloat::neg(f))),
            _ => Ok(unknown_nn(Type::Number)),
        },
        Op::Bin(b) => match b {
            BinOp::Eq => equals(&args[0], &args[1]),
            BinOp::Ne => Ok(match equals(&args[0], &args[1])? {
                Value::Bool(x) => Value::Bool(!x),
                _ => unknown_nn(Type::Bool),
            }),
            BinOp::Or | BinOp::And => match (&args[0], &args[1]) {
                (Value::Bool(x), Value::Bool(y)) => Ok(Value::Bool(if b == BinOp::Or {
                    *x || *y
                } else {
                    *x && *y
                })),
                _ => Ok(unknown_nn(Type::Bool)),
            },
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let Some((x, y)) = num2(args) else {
                    return Ok(unknown_nn(Type::Bool));
                };
                let c = x.cmp(y);
                let strict = match b {
                    BinOp::Lt | BinOp::Le => c == Ordering::Less,
                    _ => c == Ordering::Greater,
                };
                if strict || matches!(b, BinOp::Lt | BinOp::Gt) {
                    return Ok(Value::Bool(strict));
                }
                // LessThanOrEqualTo = LessThan.Or(Equals)
                Ok(Value::Bool(raw_number_equal(x, y)?))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                let Some((x, y)) = num2(args) else {
                    return Ok(unknown_nn(Type::Number));
                };
                let r = match b {
                    BinOp::Add => BigFloat::add(x, y).map_err(nan)?,
                    BinOp::Sub => BigFloat::add(x, &BigFloat::neg(y)).map_err(nan)?,
                    BinOp::Mul => multiply(x, y).map_err(nan)?,
                    BinOp::Div => BigFloat::quo_prec(0, x, y).map_err(nan)?,
                    _ => return modulo(x, y),
                };
                Ok(Value::Number(r))
            }
        },
    }
}

fn multiply(x: &BigFloat, y: &BigFloat) -> Result<BigFloat, crate::num::NaN> {
    let mut prec = x.prec().max(y.prec());
    let mut r = BigFloat::mul_prec(512, x, y)?;
    let mp = r.min_prec();
    if mp > prec {
        prec = mp;
    }
    r.set_prec(prec);
    Ok(r)
}

/// `Value.Modulo` (inside `ModuloFunc`: NaN panics and nil dereferences
/// both end up as errors).
fn modulo(v: &BigFloat, o: &BigFloat) -> CR {
    if raw_number_equal(o, &BigFloat::from_i64(0))? {
        return Ok(Value::Number(v.clone()));
    }
    let rat = BigFloat::quo_prec(0, v, o).map_err(|_| Fail::Error)?;
    let (ri, _) = rat.int();
    let ri = ri.ok_or(Fail::Error)?;
    let work = BigFloat::copy_set_int(v, &ri);
    let work = BigFloat::mul_prec(work.prec(), o, &work).map_err(|_| Fail::Error)?;
    let work = BigFloat::sub_prec(work.prec(), v, &work).map_err(|_| Fail::Error)?;
    Ok(Value::Number(work))
}

fn int64_exact(f: &BigFloat) -> Option<i64> {
    match f.int() {
        (Some(i), Accuracy::Exact) => i.to_i64(),
        _ => None,
    }
}

/// `Value.HasIndex` for lists, maps and tuples. `None` = unknown.
fn has_index(c: &Value, key: &Value) -> Option<bool> {
    let ct = c.ty();
    let kt = key.ty();
    if kt == Type::Dynamic {
        return None;
    }
    match &ct {
        Type::List(_) | Type::Tuple(_) => {
            if kt != Type::Number {
                return Some(false);
            }
            let Value::Number(k) = key else { return None };
            if matches!(ct, Type::List(_)) && !c.is_known() {
                return None;
            }
            let Some(i) = int64_exact(k) else {
                return Some(false);
            };
            if i < 0 {
                return Some(false);
            }
            let len = match (&ct, c) {
                (Type::Tuple(ts), _) => ts.len(),
                (_, Value::List(_, xs)) => xs.len(),
                _ => 0,
            };
            Some((i as usize) < len)
        }
        Type::Map(_) => {
            if kt != Type::String {
                return Some(false);
            }
            let Value::String(k) = key else { return None };
            let Value::Map(_, kv) = c else { return None };
            Some(kv.iter().any(|(x, _)| x == k))
        }
        _ => Some(false),
    }
}

/// `Value.Index` after a successful `HasIndex`.
fn index_value(c: &Value, key: &Value) -> Value {
    let ct = c.ty();
    match (c, key) {
        (Value::List(_, xs), Value::Number(k)) => xs[int64_exact(k).unwrap_or(0) as usize].clone(),
        (Value::Tuple(xs), Value::Number(k)) => xs[int64_exact(k).unwrap_or(0) as usize].clone(),
        (Value::Map(_, kv), Value::String(k)) => kv
            .iter()
            .find(|(x, _)| x == k)
            .map(|(_, v)| v.clone())
            .unwrap_or(DYN),
        (Value::Unknown(Type::Tuple(ts), _), Value::Number(k)) => {
            unknown(ts[int64_exact(k).unwrap_or(0) as usize].clone())
        }
        (_, Value::Unknown(..)) if matches!(ct, Type::Tuple(_)) => DYN,
        _ => unknown(ct.elem()),
    }
}

/// `hcl.Index`: (value, has error).
fn hcl_index(c: &Value, key: &Value) -> Result<(Value, bool), Fail> {
    if c.is_null() || key.is_null() {
        return Ok((DYN, true));
    }
    let ty = c.ty();
    let kty = key.ty();
    if kty == Type::Dynamic || ty == Type::Dynamic {
        return Ok((DYN, false));
    }
    match &ty {
        Type::List(_) | Type::Tuple(_) | Type::Map(_) => {
            let want = if matches!(ty, Type::Map(_)) {
                Type::String
            } else {
                Type::Number
            };
            let key = match convert(key, &want) {
                Ok(k) => k,
                Err(Fail::Error) => return Ok((DYN, true)),
                Err(e) => return Err(e),
            };
            match has_index(c, &key) {
                None => Ok((
                    if matches!(ty, Type::Tuple(_)) {
                        DYN
                    } else {
                        unknown(ty.elem())
                    },
                    false,
                )),
                Some(false) => Ok((DYN, true)),
                Some(true) => Ok((index_value(c, &key), false)),
            }
        }
        Type::Object(_) => {
            let key = match convert(key, &Type::String) {
                Ok(k) => k,
                Err(Fail::Error) => return Ok((DYN, true)),
                Err(e) => return Err(e),
            };
            let Value::String(name) = &key else {
                return Ok((DYN, false));
            };
            let Some(aty) = ty.attr(name) else {
                return Ok((DYN, true));
            };
            match c {
                Value::Object(kv) => Ok((
                    kv.iter()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.clone())
                        .unwrap_or(DYN),
                    false,
                )),
                _ => Ok((unknown(aty.clone()), false)),
            }
        }
        _ => Ok((DYN, true)),
    }
}

/// `hcl.GetAttr`: (value, has error).
fn hcl_get_attr(obj: &Value, name: &[u8]) -> (Value, bool) {
    if obj.is_null() {
        return (DYN, true);
    }
    let ty = obj.ty();
    match &ty {
        Type::Object(_) => match ty.attr(name) {
            None => (DYN, true),
            Some(aty) => match obj {
                Value::Object(kv) => (
                    kv.iter()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.clone())
                        .unwrap_or(DYN),
                    false,
                ),
                _ => (unknown(aty.clone()), false),
            },
        },
        Type::Map(e) => match obj {
            Value::Map(_, kv) => {
                let k = nfc(name);
                match kv.iter().find(|(x, _)| *x == k) {
                    None => (DYN, true),
                    Some((_, v)) => (v.clone(), false),
                }
            }
            _ => (unknown((**e).clone()), false),
        },
        Type::Dynamic => (DYN, false),
        _ => (DYN, true),
    }
}

fn lit_value(l: &Lit) -> Value {
    match l {
        Lit::Null => Value::Null(Type::Dynamic),
        Lit::Bool(b) => Value::Bool(*b),
        Lit::Number(f) => Value::Number(f.clone()),
        Lit::String(s) => Value::String(s.clone()),
    }
}

// ---------------------------------------------------------------------------
// expression evaluation

struct Scope {
    parent: Option<usize>,
    vars: Option<Vec<(Name, Value)>>,
}

struct Ev {
    scopes: Vec<Scope>,
    anon: Vec<((usize, usize), Value)>,
}

type ER = Result<(Value, bool), Fail>;

fn addr(e: &Expr) -> usize {
    e as *const Expr as usize
}

/// The splat's item symbol: the leftmost node of its `Each` chain.
fn find_anon(e: &Expr) -> Option<usize> {
    match &e.kind {
        ExprKind::AnonSymbol => Some(addr(e)),
        ExprKind::RelativeTraversal(s, _) | ExprKind::Index(s, _) | ExprKind::Splat(s, _) => {
            find_anon(s)
        }
        _ => None,
    }
}

fn keyword_name(e: &Expr) -> Option<Vec<u8>> {
    match &e.kind {
        ExprKind::ScopeTraversal(t) if t.len() == 1 => match &t[0] {
            Traverser::Root(n) => Some(n.clone()),
            _ => None,
        },
        ExprKind::Literal(Lit::Null) => Some(b"null".to_vec()),
        ExprKind::Literal(Lit::Bool(true)) => Some(b"true".to_vec()),
        ExprKind::Literal(Lit::Bool(false)) => Some(b"false".to_vec()),
        _ => None,
    }
}

impl Ev {
    fn child(&mut self, parent: Option<usize>, vars: Option<Vec<(Name, Value)>>) -> usize {
        self.scopes.push(Scope { parent, vars });
        self.scopes.len() - 1
    }

    fn set_anon(&mut self, a: usize, ctx: usize, v: Option<Value>) {
        self.anon.retain(|(k, _)| *k != (a, ctx));
        if let Some(v) = v {
            self.anon.push(((a, ctx), v));
        }
    }

    fn traverse_rel(&self, mut cur: Value, steps: &[Traverser]) -> Result<(Value, bool), Fail> {
        for s in steps {
            let (v, err) = match s {
                Traverser::Root(_) => return Err(Fail::Panic),
                Traverser::Attr(n) => hcl_get_attr(&cur, n),
                Traverser::Index(l) => hcl_index(&cur, &lit_value(l))?,
            };
            if err {
                return Ok((DYN, true));
            }
            cur = v;
        }
        Ok((cur, false))
    }

    #[inline(never)]
    fn lookup(&self, trav: &[Traverser], ctx: Option<usize>) -> ER {
        let Some(Traverser::Root(name)) = trav.first() else {
            return Err(Fail::Panic);
        };
        let mut c = ctx;
        while let Some(i) = c {
            let sc = &self.scopes[i];
            if let Some(vars) = &sc.vars {
                if let Some((_, v)) = vars.iter().rev().find(|(n, _)| n == name) {
                    return self.traverse_rel(v.clone(), &trav[1..]);
                }
            }
            c = sc.parent;
        }
        Ok((DYN, true))
    }

    fn eval(&mut self, e: &Expr, ctx: Option<usize>) -> ER {
        match &e.kind {
            ExprKind::Literal(l) => Ok((lit_value(l), false)),
            ExprKind::Paren(x) | ExprKind::TemplateWrap(x) => self.eval(x, ctx),
            ExprKind::Template(parts) => self.template(parts, ctx),
            ExprKind::TemplateJoin(x) => self.template_join(x, ctx),
            ExprKind::ScopeTraversal(t) => self.lookup(t, ctx),
            ExprKind::RelativeTraversal(src, t) => self.relative(src, t, ctx),
            ExprKind::FunctionCall { .. } => Ok((DYN, true)),
            ExprKind::Conditional(c, t, f) => self.conditional(c, t, f, ctx),
            ExprKind::Binary(op, l, r) => self.binary(*op, l, r, ctx),
            ExprKind::Unary(op, x) => {
                self.unary(if *op == UnOp::Neg { Op::Neg } else { Op::Not }, x, ctx)
            }
            ExprKind::Tuple(xs) => self.tuple(xs, ctx),
            ExprKind::Object(items) => self.object(items, ctx),
            ExprKind::ObjectKey {
                wrapped,
                force_non_literal,
            } => self.object_key(wrapped, *force_non_literal, ctx),
            ExprKind::For { .. } => self.for_expr(e, ctx),
            ExprKind::Index(c, k) => self.index(c, k, ctx),
            ExprKind::Splat(src, each) => self.splat(src, each, ctx),
            ExprKind::AnonSymbol => self.anon_symbol(e, ctx),
        }
    }

    // The arms of `eval` live in separate, non-inlined functions so that the
    // frame `eval` itself keeps on the stack for every tree level stays small.

    #[inline(never)]
    fn relative(&mut self, src: &Expr, t: &[Traverser], ctx: Option<usize>) -> ER {
        let (v, err) = self.eval(src, ctx)?;
        let (r, terr) = self.traverse_rel(v, t)?;
        Ok((r, err || terr))
    }

    #[inline(never)]
    fn tuple(&mut self, xs: &[Expr], ctx: Option<usize>) -> ER {
        let mut vals = Vec::new();
        let mut err = false;
        for x in xs {
            let (v, e) = self.eval(x, ctx)?;
            err |= e;
            vals.push(v);
        }
        Ok((Value::Tuple(vals), err))
    }

    #[inline(never)]
    fn object_key(&mut self, wrapped: &Expr, force_non_literal: bool, ctx: Option<usize>) -> ER {
        if !force_non_literal {
            if let ExprKind::ScopeTraversal(t) = &wrapped.kind {
                if t.len() > 1 {
                    return Ok((DYN, true));
                }
            }
            if let Some(n) = keyword_name(wrapped) {
                return Ok((str_val(&n), false));
            }
        }
        self.eval(wrapped, ctx)
    }

    #[inline(never)]
    fn index(&mut self, c: &Expr, k: &Expr, ctx: Option<usize>) -> ER {
        let (cv, cerr) = self.eval(c, ctx)?;
        let (kv, kerr) = self.eval(k, ctx)?;
        let (v, ierr) = hcl_index(&cv, &kv)?;
        Ok((v, cerr || kerr || ierr))
    }

    #[inline(never)]
    fn anon_symbol(&self, e: &Expr, ctx: Option<usize>) -> ER {
        let Some(c) = ctx else {
            return Ok((DYN, false));
        };
        let a = addr(e);
        Ok((
            self.anon
                .iter()
                .find(|(k, _)| *k == (a, c))
                .map(|(_, v)| v.clone())
                .unwrap_or(DYN),
            false,
        ))
    }

    #[inline(never)]
    fn template(&mut self, parts: &[Expr], ctx: Option<usize>) -> ER {
        let mut buf = Vec::new();
        let mut err = false;
        let mut known = true;
        for p in parts {
            let (v, perr) = self.eval(p, ctx)?;
            err |= perr;
            if v.is_null() {
                err = true;
                continue;
            }
            if !v.is_known() {
                known = false;
                continue;
            }
            match convert(&v, &Type::String) {
                Ok(Value::String(s)) => {
                    if known && !err {
                        buf.extend_from_slice(&s);
                    }
                }
                Ok(_) => return Err(Fail::Panic),
                Err(Fail::Error) => err = true,
                Err(x) => return Err(x),
            }
        }
        if !known {
            return Ok((unknown_nn(Type::String), err));
        }
        Ok((str_val(&buf), err))
    }

    #[inline(never)]
    fn template_join(&mut self, x: &Expr, ctx: Option<usize>) -> ER {
        let (t, mut err) = self.eval(x, ctx)?;
        if t.is_null() {
            return Err(Fail::Panic);
        }
        if t.ty() == Type::Dynamic {
            return Ok((unknown(Type::String), err));
        }
        if !matches!(t.ty(), Type::Tuple(_)) {
            return Err(Fail::Panic);
        }
        let Value::Tuple(xs) = &t else {
            return Ok((unknown(Type::String), err));
        };
        let mut buf = Vec::new();
        for v in xs {
            if v.is_null() {
                err = true;
                continue;
            }
            if v.ty() == Type::Dynamic {
                return Ok((unknown(Type::String), err));
            }
            let s = match convert(v, &Type::String) {
                Ok(s) => s,
                Err(Fail::Error) => {
                    err = true;
                    continue;
                }
                Err(x) => return Err(x),
            };
            if !v.is_known() {
                return Ok((unknown(Type::String), err));
            }
            if let Value::String(s) = s {
                buf.extend_from_slice(&s);
            }
        }
        Ok((str_val(&buf), err))
    }

    #[inline(never)]
    fn conditional(&mut self, c: &Expr, t: &Expr, f: &Expr, ctx: Option<usize>) -> ER {
        let (tv, terr) = self.eval(t, ctx)?;
        let (fv, ferr) = self.eval(f, ctx)?;
        let null_dyn = |v: &Value| matches!(v, Value::Null(Type::Dynamic));
        let (tt, ft) = (tv.ty(), fv.ty());
        let mut convs: [Option<Conv>; 2] = [None, None];
        let result_ty: Option<Type> = if null_dyn(&tv) {
            convs[0] = get_conversion(&Type::Dynamic, &ft, true);
            Some(ft.clone())
        } else if null_dyn(&fv) {
            convs[1] = get_conversion(&Type::Dynamic, &tt, true);
            Some(tt.clone())
        } else if tt == Type::Dynamic || ft == Type::Dynamic {
            Some(Type::Dynamic)
        } else {
            let (u, cs) = unify(&[tt.clone(), ft.clone()], true);
            if u.is_some() {
                let mut it = cs.into_iter();
                convs[0] = it.next().flatten();
                convs[1] = it.next().flatten();
            }
            u
        };
        let Some(rty) = result_ty else {
            return Ok((DYN, true));
        };
        let (cv, cerr) = self.eval(c, ctx)?;
        if cv.is_null() {
            return Ok((unknown(rty), true));
        }
        if !cv.is_known() {
            if tv.is_null() && fv.is_null() {
                return Ok((Value::Null(rty), cerr));
            }
            let nn = tv.definitely_not_null() && fv.definitely_not_null() && rty != Type::Dynamic;
            return Ok((Value::Unknown(rty, nn), cerr));
        }
        let cb = match convert(&cv, &Type::Bool) {
            Ok(Value::Bool(b)) => b,
            Ok(_) => return Ok((unknown(rty), cerr)),
            Err(Fail::Error) => return Ok((unknown(rty), true)),
            Err(x) => return Err(x),
        };
        let (v, verr, conv) = if cb {
            (tv, terr, &convs[0])
        } else {
            (fv, ferr, &convs[1])
        };
        let mut err = cerr || verr;
        let mut v = v;
        if let Some(c) = conv {
            match c(&v) {
                Ok(x) => v = x,
                Err(Fail::Error) => {
                    err = true;
                    v = unknown(rty);
                }
                Err(x) => return Err(x),
            }
        }
        Ok((v, err))
    }

    #[inline(never)]
    fn operand(
        &mut self,
        x: &Expr,
        pty: &Type,
        ctx: Option<usize>,
    ) -> Result<(Value, bool, bool), Fail> {
        let (v, err) = self.eval(x, ctx)?;
        convert_operand(v, err, pty)
    }
}

#[inline(never)]
fn convert_operand(v: Value, err: bool, pty: &Type) -> Result<(Value, bool, bool), Fail> {
    {
        match convert(&v, pty) {
            Ok(c) => Ok((c, err, false)),
            Err(Fail::Error) => Ok((DYN, err, true)),
            Err(x) => Err(x),
        }
    }
}

impl Ev {
    #[inline(never)]
    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr, ctx: Option<usize>) -> ER {
        let pty = param_type(Op::Bin(op));
        let lhs = self.operand(l, &pty, ctx)?;
        let rhs = self.operand(r, &pty, ctx)?;
        binary_finish(op, lhs, rhs)
    }
}

#[inline(never)]
fn binary_finish(
    op: BinOp,
    (lv, lerr, lcerr): (Value, bool, bool),
    (rv, rerr, rcerr): (Value, bool, bool),
) -> ER {
    let o = Op::Bin(op);
    let rty = op_type(o);
    {
        if lcerr || rcerr {
            return Ok((unknown(rty), true));
        }
        if op == BinOp::Or || op == BinOp::And {
            let want = op == BinOp::Or;
            let (lk, rk) = (lv.is_known(), rv.is_known());
            // `True()` is `Equals(True)`, so a null bool counts as false.
            let is = |v: &Value, b: bool| match v {
                Value::Bool(x) => *x == b,
                Value::Null(_) => !b,
                _ => false,
            };
            if !lk && !rk {
                if !lerr {
                    return Ok((unknown_nn(Type::Bool), lerr));
                }
            } else if lk && is(&lv, want) {
                return Ok((Value::Bool(want), lerr));
            } else if rk && is(&rv, want) {
                return Ok((Value::Bool(want), rerr));
            } else if !lk && is(&rv, !want) {
                return Ok((unknown_nn(Type::Bool), lerr));
            } else if !rk && is(&lv, !want) {
                return Ok((unknown_nn(Type::Bool), rerr));
            }
        }
        if lerr || rerr {
            return Ok((unknown(rty), true));
        }
        match call_op(o, &[lv, rv]) {
            Ok(v) => Ok((v, false)),
            Err(Fail::Error) => Ok((unknown(rty), true)),
            Err(x) => Err(x),
        }
    }
}

impl Ev {
    #[inline(never)]
    fn unary(&mut self, op: Op, x: &Expr, ctx: Option<usize>) -> ER {
        let (v, err, cerr) = self.operand(x, &param_type(op), ctx)?;
        if err || cerr {
            return Ok((unknown(op_type(op)), true));
        }
        match call_op(op, &[v]) {
            Ok(v) => Ok((v, false)),
            Err(Fail::Error) => Ok((unknown(op_type(op)), true)),
            Err(x) => Err(x),
        }
    }

    #[inline(never)]
    fn object(&mut self, items: &[(Expr, Expr)], ctx: Option<usize>) -> ER {
        let mut vals = Vec::new();
        let mut err = false;
        let mut known = true;
        for (k, v) in items {
            let (kv, kerr) = self.eval(k, ctx)?;
            err |= kerr;
            let (vv, verr) = self.eval(v, ctx)?;
            err |= verr;
            if kerr {
                known = false;
                continue;
            }
            if kv.is_null() {
                err = true;
                known = false;
                continue;
            }
            let key = match convert(&kv, &Type::String) {
                Ok(k) => k,
                Err(Fail::Error) => {
                    err = true;
                    known = false;
                    continue;
                }
                Err(x) => return Err(x),
            };
            match key {
                Value::String(s) => vals.push((s, vv)),
                _ => known = false,
            }
        }
        if !known {
            return Ok((DYN, err));
        }
        Ok((object_val(vals), err))
    }

    #[inline(never)]
    fn for_expr(&mut self, e: &Expr, ctx: Option<usize>) -> ER {
        let ExprKind::For {
            key_var,
            val_var,
            coll,
            key,
            val,
            cond,
            group,
        } = &e.kind
        else {
            return Err(Fail::Panic);
        };
        let (cv, mut err) = self.eval(coll, ctx)?;
        if cv.is_null() {
            return Ok((DYN, true));
        }
        let cty = cv.ty();
        if cty == Type::Dynamic {
            return Ok((DYN, err));
        }
        if !cty.can_iterate() {
            return Ok((DYN, true));
        }
        let bind = |k: Value, v: Value| {
            let mut vars = Vec::new();
            if !key_var.is_empty() {
                vars.push((key_var.clone(), k));
            }
            vars.push((val_var.clone(), v));
            vars
        };
        if let Some(cond) = cond {
            let c = self.child(ctx, Some(bind(DYN, DYN)));
            let (r, rerr) = self.eval(cond, Some(c))?;
            err |= rerr;
            if r.is_null() {
                return Ok((DYN, true));
            }
            match convert(&r, &Type::Bool) {
                Ok(_) => {}
                Err(Fail::Error) => return Ok((DYN, true)),
                Err(x) => return Err(x),
            }
            if rerr {
                return Ok((DYN, err));
            }
        }
        if !cv.is_known() {
            return Ok((DYN, err));
        }
        let mut known = true;
        if let Some(key) = key {
            let mut vals: Vec<(Vec<u8>, Value)> = Vec::new();
            let mut groups: Vec<(Vec<u8>, Vec<Value>)> = Vec::new();
            // Where each key of `vals` or `groups` is (no key is there
            // twice): a linear search for it at every element took the
            // square of the number of keys.
            let mut seen: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
            for (k, v) in cv.elements() {
                let c = self.child(ctx, Some(bind(k, v)));
                if let Some(cond) = cond {
                    let (inc, ierr) = self.eval(cond, Some(c))?;
                    err |= ierr;
                    if inc.is_null() {
                        if known {
                            err = true;
                        }
                        known = false;
                        continue;
                    }
                    let inc = match convert(&inc, &Type::Bool) {
                        Ok(x) => x,
                        Err(Fail::Error) => {
                            if known {
                                err = true;
                            }
                            known = false;
                            continue;
                        }
                        Err(x) => return Err(x),
                    };
                    if !inc.is_known() {
                        known = false;
                        continue;
                    }
                    if matches!(inc, Value::Bool(false)) {
                        continue;
                    }
                }
                let (kr, kerr) = self.eval(key, Some(c))?;
                err |= kerr;
                if kr.is_null() {
                    if known {
                        err = true;
                    }
                    known = false;
                    continue;
                }
                if !kr.is_known() {
                    known = false;
                    continue;
                }
                let ks = match convert(&kr, &Type::String) {
                    Ok(Value::String(s)) => s,
                    Ok(_) => return Err(Fail::Panic),
                    Err(Fail::Error) => {
                        if known {
                            err = true;
                        }
                        known = false;
                        continue;
                    }
                    Err(x) => return Err(x),
                };
                let (vv, verr) = self.eval(val, Some(c))?;
                err |= verr;
                if *group {
                    match seen.get(&ks) {
                        Some(&i) => groups[i].1.push(vv),
                        None => {
                            seen.insert(ks.clone(), groups.len());
                            groups.push((ks, vec![vv]));
                        }
                    }
                } else if seen.contains_key(&ks) {
                    err = true;
                } else {
                    seen.insert(ks.clone(), vals.len());
                    vals.push((ks, vv));
                }
            }
            if !known {
                return Ok((DYN, err));
            }
            if *group {
                vals = groups
                    .into_iter()
                    .map(|(k, g)| (k, Value::Tuple(g)))
                    .collect();
            }
            Ok((object_val(vals), err))
        } else {
            let mut vals = Vec::new();
            for (k, v) in cv.elements() {
                let c = self.child(ctx, Some(bind(k, v)));
                if let Some(cond) = cond {
                    let (inc, ierr) = self.eval(cond, Some(c))?;
                    err |= ierr;
                    if inc.is_null() {
                        if known {
                            err = true;
                        }
                        known = false;
                        continue;
                    }
                    if !inc.is_known() {
                        known = false;
                        continue;
                    }
                    let inc = match convert(&inc, &Type::Bool) {
                        Ok(x) => x,
                        Err(Fail::Error) => {
                            if known {
                                err = true;
                            }
                            known = false;
                            continue;
                        }
                        Err(x) => return Err(x),
                    };
                    if matches!(inc, Value::Bool(false)) {
                        continue;
                    }
                }
                let (vv, verr) = self.eval(val, Some(c))?;
                err |= verr;
                vals.push(vv);
            }
            if !known {
                return Ok((DYN, err));
            }
            Ok((Value::Tuple(vals), err))
        }
    }

    fn splat_result_ty(
        &mut self,
        src_ty: &Type,
        each: &Expr,
        anon: Option<usize>,
        ctx: Option<usize>,
    ) -> Result<(Type, bool), Fail> {
        let chi = self.child(ctx, None);
        let mut err = false;
        let mut one = |ev: &mut Ev, ety: Type| -> Result<Type, Fail> {
            if let Some(a) = anon {
                ev.set_anon(a, chi, Some(unknown(ety)));
            }
            let (v, e) = ev.eval(each, Some(chi))?;
            err |= e;
            if let Some(a) = anon {
                ev.set_anon(a, chi, None);
            }
            Ok(v.ty())
        };
        let t = match src_ty {
            Type::List(e) | Type::Set(e) => Type::List(Box::new(one(self, (**e).clone())?)),
            Type::Tuple(ts) => {
                let mut out = Vec::new();
                for t in ts {
                    out.push(one(self, t.clone())?);
                }
                Type::Tuple(out)
            }
            _ => Type::Dynamic,
        };
        Ok((t, err))
    }

    #[inline(never)]
    fn splat(&mut self, src: &Expr, each: &Expr, ctx: Option<usize>) -> ER {
        let (sv, serr) = self.eval(src, ctx)?;
        if serr {
            return Ok((DYN, true));
        }
        let mut sty = sv.ty();
        let auto = !matches!(sty, Type::Tuple(_) | Type::List(_) | Type::Set(_));
        if sv.is_null() {
            if auto {
                return Ok((Value::Tuple(Vec::new()), false));
            }
            return Ok((DYN, true));
        }
        if sty == Type::Dynamic {
            return Ok((DYN, false));
        }
        let mut sv = sv;
        let mut upgraded_unknown = false;
        if auto {
            if !sv.is_known() && !sv.definitely_not_null() {
                upgraded_unknown = true;
            }
            sv = Value::Tuple(vec![sv]);
            sty = sv.ty();
        }
        let anon = find_anon(each);
        if !sv.is_known() {
            let (ty, terr) = self.splat_result_ty(&sty, each, anon, ctx)?;
            return Ok((unknown_nn(ty), terr));
        }
        let ctx2 = match ctx {
            Some(c) => c,
            None => self.child(None, None),
        };
        let mut known = true;
        let mut err = false;
        let mut vals = Vec::new();
        for (_, item) in sv.elements() {
            if let Some(a) = anon {
                self.set_anon(a, ctx2, Some(item));
            }
            let (v, e) = self.eval(each, Some(ctx2))?;
            err |= e;
            if e {
                known = false;
            }
            vals.push(v);
        }
        if let Some(a) = anon {
            self.set_anon(a, ctx2, None);
        }
        if upgraded_unknown {
            return Ok((DYN, err));
        }
        if !known {
            let (ty, _) = self.splat_result_ty(&sty, each, anon, Some(ctx2))?;
            return Ok((unknown(ty), err));
        }
        if matches!(sty, Type::List(_) | Type::Set(_)) {
            if vals.is_empty() {
                let (ty, terr) = self.splat_result_ty(&sty, each, anon, Some(ctx2))?;
                return Ok((Value::List(ty.elem(), Vec::new()), err || terr));
            }
            return match list_val(vals) {
                Some(l) => Ok((l, err)),
                None => Ok((DYN, true)),
            };
        }
        Ok((Value::Tuple(vals), err))
    }
}

/// `ctyjson.Marshal` succeeds: no unknowns, no infinities.
fn json_ok(v: &Value) -> bool {
    match v {
        Value::Unknown(..) => false,
        Value::Number(f) => !f.is_inf(),
        Value::List(_, xs) | Value::Set(_, xs) | Value::Tuple(xs) => xs.iter().all(json_ok),
        Value::Map(_, kv) | Value::Object(kv) => kv.iter().all(|(_, x)| json_ok(x)),
        _ => true,
    }
}

/// Evaluate a single expression with no variables and no functions.
pub fn eval_expr(e: &Expr) -> Result<(Value, bool), Fail> {
    let mut ev = Ev {
        scopes: Vec::new(),
        anon: Vec::new(),
    };
    ev.eval(e, None)
}

/// `JustAttributes` + `Value(nil)` for each attribute in name order, then
/// the JSON-marshal check, exactly as the oracle's EVAL field.
pub fn eval_body_attrs(body: &Body) -> Result<Vec<(Name, Value)>, EvalError> {
    if !body.blocks.is_empty() {
        return Err(EvalError::Error);
    }
    let mut attrs: Vec<&Attribute> = body.attributes.iter().collect();
    attrs.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out = Vec::new();
    for a in attrs {
        match eval_expr(&a.expr) {
            Err(Fail::Panic) => return Err(EvalError::Panic),
            Err(Fail::TooBig) => return Err(EvalError::TooBig),
            Err(Fail::Error) | Ok((_, true)) => return Err(EvalError::Error),
            Ok((v, false)) => {
                if !json_ok(&v) {
                    return Err(EvalError::Error);
                }
                out.push((a.name.clone(), v));
            }
        }
    }
    Ok(out)
}

/// JSON text of a wholly known, finite value (as `ctyjson.Marshal` writes
/// it, without the type wrapper). `None` for unknown or infinite values or
/// numbers too large to render.
pub fn to_json(v: &Value) -> Option<String> {
    let mut s = String::new();
    write_json(&mut s, v)?;
    Some(s)
}

fn json_str(out: &mut String, b: &[u8]) {
    out.push('"');
    let text = String::from_utf8_lossy(b);
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = core::fmt::Write::write_fmt(out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_json(out: &mut String, v: &Value) -> Option<()> {
    match v {
        Value::Unknown(..) => return None,
        Value::Null(_) => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(f) => {
            if f.is_inf() {
                return None;
            }
            out.push_str(core::str::from_utf8(&f.text_f_shortest(MAX_BITS)?).ok()?);
        }
        Value::String(s) => json_str(out, s),
        Value::List(_, xs) | Value::Set(_, xs) | Value::Tuple(xs) => {
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(out, x)?;
            }
            out.push(']');
        }
        Value::Map(_, kv) | Value::Object(kv) => {
            out.push('{');
            for (i, (k, x)) in kv.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_str(out, k);
                out.push(':');
                write_json(out, x)?;
            }
            out.push('}');
        }
    }
    Some(())
}

/// JSON string literal for arbitrary bytes (invalid UTF-8 replaced).
pub fn json_string(b: &[u8]) -> String {
    let mut s = String::new();
    json_str(&mut s, b);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sort_types` on the classes of identical types gives the order of
    /// comparing every type with every other, on random lists drawn from a
    /// few types of every kind.
    #[test]
    fn sorting_classes_of_types_keeps_the_order() {
        let obj = |a: &[(&str, Type)]| {
            Type::Object(a.iter().map(|(k, t)| (k.as_bytes().to_vec(), t.clone())).collect())
        };
        let list = |t: Type| Type::List(Box::new(t));
        let pool = [
            Type::Dynamic,
            Type::String,
            Type::Number,
            Type::Bool,
            list(Type::Number),
            list(Type::String),
            list(Type::Dynamic),
            Type::Map(Box::new(Type::Number)),
            Type::Map(Box::new(Type::String)),
            Type::Set(Box::new(Type::Bool)),
            Type::Tuple(Vec::new()),
            Type::Tuple(vec![Type::Number]),
            Type::Tuple(vec![Type::String]),
            Type::Tuple(vec![Type::Number, Type::String]),
            Type::Tuple(vec![Type::String, Type::Number]),
            Type::Tuple(vec![Type::Dynamic, Type::Bool]),
            obj(&[]),
            obj(&[("a", Type::Number)]),
            obj(&[("a", Type::String)]),
            obj(&[("a", Type::Number), ("b", Type::String)]),
            obj(&[("a", Type::String), ("b", Type::Number)]),
            obj(&[("a", Type::Dynamic), ("b", list(Type::Bool))]),
        ];
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = |k: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % k as u64) as usize
        };
        for _ in 0..30_000 {
            let len = 1 + next(14);
            let kinds = 1 + next(pool.len());
            let first = next(pool.len() - kinds + 1);
            let tys: Vec<Type> = (0..len).map(|_| pool[first + next(kinds)].clone()).collect();
            let (reps, class) = type_classes(&tys).expect("few types");
            let order = sort_type_classes(&tys, &reps, &class).expect("antisymmetric");
            assert_eq!(order, sort_types(&tys), "{tys:?}");
        }
    }
}
