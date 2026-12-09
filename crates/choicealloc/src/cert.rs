//! Certificates as JSON: the settings that define "best" plus the network's potentials.
//!
//! A certificate travels with a result file. Together with the two input tables (choices
//! or scores, and capacities) it is everything [`crate::prefs::verify`] or
//! [`crate::check::verify`] needs, so anyone can confirm the result is optimal without the
//! solver. Costs and potentials are `i128` and written as decimal strings, which every
//! JSON reader keeps exactly.
//!
//! ```json
//! {"format":"choicealloc/1","mode":"choices","people":3,"places":2,
//!  "policy":"min-unassigned","strict_lottery":false,"lottery":[2,0,1],
//!  "fixed":[[0,1]],"forbid":[],"cost":"18","potentials":["-3","0",...]}
//! ```

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::flow::Cost;
use crate::json::{self, Value, list, quote};
use crate::pairs::Scores;
use crate::prefs::{Instance, Policy};

/// The format name written in every certificate.
pub const FORMAT: &str = "choicealloc/1";

/// The settings that define the problem beyond the two tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settings {
    /// Ranked choices ([`crate::prefs`]).
    Choices {
        /// The policy within each group.
        policy: Policy,
        /// Strict draw order instead of the tie-break layer.
        strict_lottery: bool,
        /// Places each person needs (empty: 1 each).
        demand: Vec<u32>,
        /// Priority group of each person (empty: one group).
        tier: Vec<u32>,
        /// Draw position of each person (empty: input order).
        lottery: Vec<u32>,
        /// Fixed (person, place) pairs.
        fixed: Vec<(u32, u32)>,
        /// Forbidden (person, place) pairs.
        forbid: Vec<(u32, u32)>,
    },
    /// Scores per pair ([`crate::pairs`]).
    Scores {
        /// Places per person.
        per: u32,
        /// Highest score.
        max_score: u32,
        /// Loads evened out as the last layer.
        even: bool,
    },
}

/// A certificate: sizes, settings, the claimed cost and the potentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// Number of people (rows of the first table).
    pub people: usize,
    /// Number of places (rows of the capacity table).
    pub places: usize,
    /// What the answer is optimal for.
    pub settings: Settings,
    /// Cost of the answer in the stacked objective.
    pub cost: Cost,
    /// Potentials: people, places, source, sink.
    pub potentials: Vec<Cost>,
}

fn nums(v: &[u32]) -> String {
    list(v.iter().map(u32::to_string))
}

fn pairs(v: &[(u32, u32)]) -> String {
    list(v.iter().map(|(a, b)| format!("[{a},{b}]")))
}

impl Certificate {
    /// The certificate of a choice problem's answer.
    pub fn choices(inst: &Instance, cost: Cost, potentials: &[Cost]) -> Certificate {
        Certificate {
            people: inst.prefs.len(),
            places: inst.cap.len(),
            settings: Settings::Choices {
                policy: inst.policy,
                strict_lottery: inst.strict_lottery,
                demand: inst.demand.clone(),
                tier: inst.tier.clone(),
                lottery: inst.lottery.clone(),
                fixed: inst.fixed.clone(),
                forbid: inst.forbid.clone(),
            },
            cost,
            potentials: potentials.to_vec(),
        }
    }

    /// The certificate of a score problem's answer.
    pub fn scores(s: &Scores, cost: Cost, potentials: &[Cost]) -> Certificate {
        Certificate {
            people: s.score.len(),
            places: s.cap.len(),
            settings: Settings::Scores { per: s.per, max_score: s.max_score, even: s.even },
            cost,
            potentials: potentials.to_vec(),
        }
    }

    /// The problem this certificate speaks about, from the two tables.
    pub fn choice_instance(&self, cap: Vec<u32>, prefs: Vec<Vec<u32>>) -> Result<Instance, String> {
        self.sizes(prefs.len(), cap.len())?;
        let Settings::Choices { policy, strict_lottery, demand, tier, lottery, fixed, forbid } = &self.settings else {
            return Err("the certificate is for a score table, not for choices".into());
        };
        Ok(Instance {
            cap,
            prefs,
            demand: demand.clone(),
            fixed: fixed.clone(),
            forbid: forbid.clone(),
            tier: tier.clone(),
            lottery: lottery.clone(),
            policy: *policy,
            strict_lottery: *strict_lottery,
        })
    }

    /// The score problem this certificate speaks about, from the two tables.
    pub fn score_instance(&self, cap: Vec<u32>, score: Vec<Vec<Option<u32>>>) -> Result<Scores, String> {
        self.sizes(score.len(), cap.len())?;
        let Settings::Scores { per, max_score, even } = self.settings else {
            return Err("the certificate is for choices, not for a score table".into());
        };
        Ok(Scores { score, cap, per, max_score, even })
    }

    fn sizes(&self, people: usize, places: usize) -> Result<(), String> {
        if people != self.people || places != self.places {
            return Err(format!(
                "the certificate is for {} people and {} places, the tables have {people} and {places}",
                self.people, self.places
            ));
        }
        Ok(())
    }

    /// The certificate as one line of JSON.
    pub fn to_json(&self) -> String {
        let mut o = format!("{{\"format\":{},", quote(FORMAT));
        match &self.settings {
            Settings::Choices { policy, strict_lottery, demand, tier, lottery, fixed, forbid } => {
                o.push_str(&format!(
                    "\"mode\":\"choices\",\"people\":{},\"places\":{},\"policy\":{},\"strict_lottery\":{strict_lottery},",
                    self.people,
                    self.places,
                    quote(policy.name())
                ));
                for (k, v) in [("demand", demand), ("tier", tier), ("lottery", lottery)] {
                    if !v.is_empty() {
                        o.push_str(&format!("\"{k}\":{},", nums(v)));
                    }
                }
                o.push_str(&format!("\"fixed\":{},\"forbid\":{},", pairs(fixed), pairs(forbid)));
            }
            Settings::Scores { per, max_score, even } => {
                o.push_str(&format!(
                    "\"mode\":\"scores\",\"people\":{},\"places\":{},\"per\":{per},\"max_score\":{max_score},\"even\":{even},",
                    self.people, self.places
                ));
            }
        }
        o.push_str(&format!(
            "\"cost\":{},\"potentials\":{}}}",
            quote(&self.cost.to_string()),
            list(self.potentials.iter().map(|p| quote(&p.to_string())))
        ));
        o
    }

    /// Read a certificate written by [`to_json`](Self::to_json).
    pub fn from_json(s: &str) -> Result<Certificate, String> {
        let v = json::parse(s)?;
        let bad = |what: &str| format!("certificate: {what}");
        if v.get("format") != Some(&Value::Str(FORMAT.into())) {
            return Err(bad(&format!("not a {FORMAT} certificate")));
        }
        let count =
            |k: &str| v.get(k).and_then(Value::as_u32).ok_or_else(|| bad(&format!("'{k}' missing or not a count")));
        let people = count("people")? as usize;
        let places = count("places")? as usize;
        let nums = |k: &str| -> Result<Vec<u32>, String> {
            match v.get(k) {
                None => Ok(Vec::new()),
                Some(x) => x
                    .as_arr()
                    .and_then(|a| a.iter().map(Value::as_u32).collect::<Option<Vec<u32>>>())
                    .ok_or_else(|| bad(&format!("'{k}' is not a list of counts"))),
            }
        };
        let pairs = |k: &str| -> Result<Vec<(u32, u32)>, String> {
            let a = v.get(k).and_then(Value::as_arr).ok_or_else(|| bad(&format!("'{k}' missing")))?;
            a.iter()
                .map(|p| match p.as_arr() {
                    Some([a, b]) => Some((a.as_u32()?, b.as_u32()?)),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| bad(&format!("'{k}' is not a list of [person, place] pairs")))
        };
        let flag = |k: &str| match v.get(k) {
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(bad(&format!("'{k}' missing or not true/false"))),
        };
        let settings = match v.get("mode") {
            Some(Value::Str(m)) if m == "choices" => {
                let policy = match v.get("policy") {
                    Some(Value::Str(p)) => Policy::parse(p).ok_or_else(|| bad("unknown policy"))?,
                    _ => return Err(bad("'policy' missing")),
                };
                Settings::Choices {
                    policy,
                    strict_lottery: flag("strict_lottery")?,
                    demand: nums("demand")?,
                    tier: nums("tier")?,
                    lottery: nums("lottery")?,
                    fixed: pairs("fixed")?,
                    forbid: pairs("forbid")?,
                }
            }
            Some(Value::Str(m)) if m == "scores" => {
                Settings::Scores { per: count("per")?, max_score: count("max_score")?, even: flag("even")? }
            }
            _ => return Err(bad("'mode' must be \"choices\" or \"scores\"")),
        };
        let cost = v.get("cost").and_then(Value::as_i128).ok_or_else(|| bad("'cost' missing"))?;
        let potentials = v
            .get("potentials")
            .and_then(Value::as_arr)
            .and_then(|a| a.iter().map(Value::as_i128).collect::<Option<Vec<Cost>>>())
            .ok_or_else(|| bad("'potentials' missing or not a list of integers"))?;
        if potentials.len() != people + places + 2 {
            return Err(bad(&format!("{} potentials, need {}", potentials.len(), people + places + 2)));
        }
        Ok(Certificate { people, places, settings, cost, potentials })
    }
}
