//! A filled-in roster: one shift per person per day.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::json::{self, Value};
use crate::model::{Model, ModelError, err};

/// One shift (an index into [`Model::shifts`]) per person per day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roster {
    people: usize,
    days: u32,
    cells: Vec<u8>,
}

impl Roster {
    /// A roster with every cell set to shift `fill`.
    pub fn new(people: usize, days: u32, fill: usize) -> Roster {
        Roster { people, days, cells: vec![fill as u8; people * days as usize] }
    }

    /// Number of people.
    pub fn people(&self) -> usize {
        self.people
    }

    /// Number of days.
    pub fn days(&self) -> u32 {
        self.days
    }

    /// Shift of person `p` on day index `d` (from 0).
    pub fn get(&self, p: usize, d: u32) -> usize {
        self.cells[p * self.days as usize + d as usize] as usize
    }

    /// Set the shift of person `p` on day index `d` (from 0).
    pub fn set(&mut self, p: usize, d: u32, s: usize) {
        self.cells[p * self.days as usize + d as usize] = s as u8;
    }

    /// The roster fits `m`: same people and days, and every shift exists.
    pub fn fits(&self, m: &Model) -> Result<(), ModelError> {
        if self.people != m.people.len() || self.days != m.days {
            return Err(err(
                "",
                format!(
                    "근무표 크기({}명 x {}일)가 모델({}명 x {}일)과 다릅니다",
                    self.people,
                    self.days,
                    m.people.len(),
                    m.days
                ),
            ));
        }
        if let Some(i) = self.cells.iter().position(|&c| c as usize >= m.shifts.len()) {
            return Err(err(
                format!("people[{}].shifts[{}]", i / self.days as usize, i % self.days as usize),
                "없는 근무입니다",
            ));
        }
        Ok(())
    }

    /// Read `{"people": [{"name": "...", "shifts": ["D", "E", ...]}, ...]}`; people are
    /// matched by name, every person of the model exactly once.
    pub fn from_json(m: &Model, text: &str) -> Result<Roster, ModelError> {
        let v = json::parse(text).map_err(|e| err("", format!("JSON 오류 ({}번째 바이트): {}", e.pos, e.msg)))?;
        Roster::from_value(m, &v)
    }

    /// Read a roster from a parsed JSON value (see [`Roster::from_json`]).
    pub fn from_value(m: &Model, v: &Value) -> Result<Roster, ModelError> {
        let Some(Value::Arr(rows)) = v.get("people") else {
            return Err(err("people", "근무표는 {\"people\": [...]} 형식이어야 합니다"));
        };
        let mut r = Roster::new(m.people.len(), m.days, 0);
        let mut seen = vec![false; m.people.len()];
        for (i, row) in rows.iter().enumerate() {
            let Some(Value::Str(name)) = row.get("name") else {
                return Err(err(format!("people[{i}].name"), "이름이 있어야 합니다"));
            };
            let p = m
                .person_index(name)
                .ok_or_else(|| err(format!("people[{i}].name"), format!("모델에 없는 사람 '{name}'")))?;
            if seen[p] {
                return Err(err(format!("people[{i}].name"), format!("'{name}'이 두 번 나옵니다")));
            }
            seen[p] = true;
            let Some(Value::Arr(cells)) = row.get("shifts") else {
                return Err(err(format!("people[{i}].shifts"), "근무 기호 배열이어야 합니다"));
            };
            if cells.len() != m.days as usize {
                return Err(err(format!("people[{i}].shifts"), format!("{}일이어야 합니다", m.days)));
            }
            for (d, c) in cells.iter().enumerate() {
                let Value::Str(id) = c else {
                    return Err(err(format!("people[{i}].shifts[{d}]"), "근무 기호여야 합니다"));
                };
                let s = m
                    .shift_index(id)
                    .ok_or_else(|| err(format!("people[{i}].shifts[{d}]"), format!("알 수 없는 근무 '{id}'")))?;
                r.set(p, d as u32, s);
            }
        }
        if let Some(p) = seen.iter().position(|&x| !x) {
            return Err(err("people", format!("'{}'의 근무가 없습니다", m.people[p].name)));
        }
        Ok(r)
    }

    /// The roster as a JSON value (see [`Roster::from_json`]).
    pub fn to_value(&self, m: &Model) -> Value {
        let rows = (0..self.people)
            .map(|p| {
                let cells = (0..self.days).map(|d| json::s(&m.shifts[self.get(p, d)].id)).collect();
                json::obj([("name", json::s(&m.people[p].name)), ("shifts", Value::Arr(cells))])
            })
            .collect();
        json::obj([("people", Value::Arr(rows))])
    }

    /// The roster as compact JSON text.
    pub fn to_json(&self, m: &Model) -> String {
        json::to_string(&self.to_value(m))
    }
}

/// Per-person totals for the roster screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    /// Days on each shift (indexed like [`Model::shifts`]).
    pub per_shift: Vec<u32>,
    /// Working days.
    pub work: u32,
    /// Working days on a Saturday or Sunday.
    pub weekend_work: u32,
    /// Working days on a holiday.
    pub holiday_work: u32,
}

/// Totals per person: days on each shift, working days, weekend and holiday work.
pub fn tally(m: &Model, r: &Roster) -> Result<Vec<Tally>, ModelError> {
    r.fits(m)?;
    let mut out = Vec::with_capacity(m.people.len());
    for p in 0..m.people.len() {
        let mut t = Tally { per_shift: vec![0; m.shifts.len()], work: 0, weekend_work: 0, holiday_work: 0 };
        for d in 0..m.days {
            let s = r.get(p, d);
            t.per_shift[s] += 1;
            if m.shifts[s].work {
                t.work += 1;
                t.weekend_work += m.is_weekend(d) as u32;
                t.holiday_work += m.is_holiday(d) as u32;
            }
        }
        out.push(t);
    }
    Ok(out)
}
