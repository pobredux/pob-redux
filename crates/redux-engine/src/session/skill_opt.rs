use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use redux_core::{Build, Result};
use serde_json::{json, Value};

use super::skills::flag;
use super::{failed, number, whole, Method, Session};
use crate::reads::gear_goals::settled;
use crate::reads::support_swaps::{Costs, GroupLook, Offer, Socket, SwapReads, SwapRules};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("optimise_skills", optimise),
    ("skill_opt_start", start),
    ("skill_opt_step", step),
    ("skill_opt_cancel", cancel),
    ("skill_opt_result", result),
    ("apply_skill_swaps", apply),
];

const USUAL_BUDGET: f64 = 150.0;
const PER_THREAD: usize = 2;

fn rounded(own: f64) -> f64 {
    (own * 100.0 + 0.5).floor() / 100.0
}

fn percent(gain: f64, of: f64, own: f64) -> f64 {
    if of > 0.0 {
        gain / of * 100.0
    } else if own > 0.0 {
        100.0
    } else {
        0.0
    }
}

/// A support that beats the one in a socket.
struct Better {
    offer: usize,
    costs: Costs,
}

/// One socket on its way through the offers.
struct SocketRun {
    /// Its place in the list of sockets that are tried.
    turn: usize,
    socket: Socket,
    now: Costs,
    fitting: Vec<usize>,
    next: usize,
    better: Vec<Better>,
}

/// A socket at the start of the run, with what replaced it.
struct Tried {
    socket: Socket,
    top: Vec<Value>,
}

struct GroupRun {
    index: usize,
    name: String,
    offers: Vec<Offer>,
    full: bool,
    before: Costs,
    tried: Vec<Tried>,
    preserved: Vec<Value>,
    pass: usize,
    turn: usize,
    has_changed: bool,
    scored: usize,
    working: Option<SocketRun>,
}

pub(super) struct SkillRun {
    rules: SwapRules,
    never_crits: bool,
    locked: BTreeSet<String>,
    groups: Vec<usize>,
    at: usize,
    build: Build,
    group: Option<GroupRun>,
    reports: Vec<Value>,
    swaps: Vec<Value>,
    preserved: Vec<Value>,
    skipped: Vec<Value>,
    scored: usize,
    sockets: usize,
    done: usize,
    note: String,
    started: Instant,
    outcome: Option<Value>,
    is_cancelled: bool,
}

fn locked_of(params: &Value) -> BTreeSet<String> {
    match params {
        Value::Array(own) => own.iter().filter_map(|own| own.as_str().map(str::to_string)).collect(),
        Value::Object(own) => own.iter().filter(|(_, on)| **on == true).map(|(name, _)| name.clone()).collect(),
        _ => BTreeSet::new(),
    }
}

fn id_of(group: usize, socket: &Socket) -> String {
    format!("{}:{}", group + 1, socket.place)
}

impl SkillRun {
    fn new(session: &Session, params: &Value) -> Result<Self> {
        let known = session.known();
        let reads = SwapReads { engine: &session.engine, session: &known };
        let build = settled(&session.engine, &known, &session.build);
        let count = build.active_skill_set_ref().map_or(0, |set| set.groups.len());
        let asked: Vec<&Value> = params["groups"].as_array().into_iter().flatten().collect();
        let groups: Vec<usize> = if asked.is_empty() {
            Some(build.main_group_index()).filter(|index| *index < count).into_iter().collect()
        } else {
            asked.into_iter().filter_map(|own| (number(own)? as usize).checked_sub(1)).filter(|index| *index < count).collect()
        };
        let mut run = Self {
            rules: SwapRules::of(params),
            never_crits: reads.never_crits(&build)?,
            locked: locked_of(&params["locked"]),
            groups,
            at: 0,
            build,
            group: None,
            reports: Vec::new(),
            swaps: Vec::new(),
            preserved: Vec::new(),
            skipped: Vec::new(),
            scored: 0,
            sockets: 0,
            done: 0,
            note: "starting".into(),
            started: Instant::now(),
            outcome: None,
            is_cancelled: false,
        };
        for &index in &run.groups {
            let look = reads.look(&run.build, index, &run.rules, run.never_crits, false)?;
            run.sockets += look.map_or(0, |look| run.open_sockets(index, &look).count());
        }
        Ok(run)
    }

    fn open_sockets<'a>(&'a self, index: usize, look: &'a GroupLook) -> impl Iterator<Item = &'a Socket> {
        look.sockets.iter().filter(move |socket| socket.is_swappable && !self.locked.contains(&id_of(index, socket)))
    }

    fn state(&self) -> Value {
        let is_done = self.outcome.is_some() || self.is_cancelled;
        let total = self.sockets * if self.outcome.is_some() { 1 } else { self.rules.passes };
        let done = if self.outcome.is_some() { total } else { self.done };
        let mut out = json!({
            "done": is_done,
            "progress": { "done": done, "total": total, "group": self.group.as_ref().map(|group| &group.name), "note": self.note },
        });
        if self.is_cancelled {
            out["cancelled"] = true.into();
        }
        out
    }

    fn begin_group(&mut self, session: &Session, index: usize) -> Result<Option<GroupRun>> {
        let known = session.known();
        let reads = SwapReads { engine: &session.engine, session: &known };
        let mut skip = |label: &str, reason: &str| self.skipped.push(json!({ "groupIndex": index + 1, "label": label, "reason": reason }));
        let build = Build { main_socket_group: index as u32 + 1, ..self.build.clone() };
        let Some(look) = reads.look(&self.build, index, &self.rules, self.never_crits, true)? else { return Ok(None) };
        if !look.is_on {
            skip(&look.label, "group is disabled");
            return Ok(None);
        }
        let Some(name) = look.skill.clone() else {
            skip(&look.label, "no active skill in group");
            return Ok(None);
        };
        let open: Vec<Socket> = self.open_sockets(index, &look).cloned().collect();
        if open.is_empty() {
            self.skipped.push(json!({ "groupIndex": index + 1, "label": look.label, "reason": "no unlocked support gems" }));
            return Ok(None);
        }
        let full = self.rules.metric == "FullDPS" && look.counts_in_full_dps;
        if !full {
            self.build = build;
        }
        let (kept, tried): (Vec<Socket>, Vec<Socket>) = open.into_iter().partition(|socket| self.rules.keeps_utility && socket.role.is_some());
        let preserved: Vec<Value> = kept
            .iter()
            .map(|socket| {
                json!({
                    "id": id_of(index, socket), "groupIndex": index + 1, "groupLabel": name, "gemIndex": socket.place, "gemId": socket.id, "name": socket.name,
                    "role": socket.role.map(|role| role.name), "reason": socket.role.map(|role| role.reason),
                })
            })
            .collect();
        self.preserved.extend(preserved.iter().cloned());
        Ok(Some(GroupRun {
            index,
            name,
            offers: look.offers,
            full,
            before: reads.costs(&self.build, &self.rules.metric, true)?,
            tried: tried.into_iter().map(|socket| Tried { socket, top: Vec::new() }).collect(),
            preserved,
            pass: 1,
            turn: 0,
            has_changed: false,
            scored: 0,
            working: None,
        }))
    }

    fn begin_socket(&self, session: &Session, group: &GroupRun) -> Result<SocketRun> {
        let known = session.known();
        let reads = SwapReads { engine: &session.engine, session: &known };
        let look = reads.look(&self.build, group.index, &self.rules, self.never_crits, false)?;
        let at = group.tried[group.turn].socket.at;
        let socket = look.and_then(|look| look.sockets.into_iter().find(|socket| socket.at == at)).ok_or_else(|| failed("the socket group changed"))?;
        Ok(SocketRun {
            turn: group.turn,
            now: reads.costs(&self.build, &self.rules.metric, group.full)?,
            fitting: reads.fitting(&self.build, group.index, &socket, &group.offers)?,
            socket,
            next: 0,
            better: Vec::new(),
        })
    }

    fn score_offers(&mut self, session: &Session, group: &mut GroupRun, own: &mut SocketRun) -> Result<()> {
        let known = session.known();
        let reads = SwapReads { engine: &session.engine, session: &known };
        let to = (own.next + PER_THREAD * session.engine.thread_count()?).min(own.fitting.len());
        let chunk = &own.fitting[own.next..to];
        let worn = self.build.active_skill_set_ref().map(|set| &set.groups[group.index].gems[own.socket.at]);
        let score = |&offer: &usize| {
            let gem = group.offers[offer].gem(&self.rules.levels, worn);
            reads.costs(&reads.with_gem(&self.build, group.index, own.socket.at, gem), &self.rules.metric, group.full).ok()
        };
        let costs: Vec<Option<Costs>> = session.engine.with_calc_threads(|| chunk.par_iter().map(score).collect())?;
        for (&offer, costs) in chunk.iter().zip(costs) {
            let Some(costs) = costs.filter(|costs| self.rules.allows(costs, &own.now)) else { continue };
            if costs.metric - own.now.metric > 1e-6 || own.socket.dead.is_some() && costs.metric >= own.now.metric {
                own.better.push(Better { offer, costs });
            }
        }
        group.scored += chunk.len();
        self.scored += chunk.len();
        own.next = to;
        self.note = format!("{}: slot {}, pass {}/{} ({to}/{} supports)", group.name, own.socket.place, group.pass, self.rules.passes, own.fitting.len());
        Ok(())
    }

    fn pick(&mut self, session: &Session, group: &mut GroupRun, mut own: SocketRun) -> Result<()> {
        let known = session.known();
        let reads = SwapReads { engine: &session.engine, session: &known };
        own.better.sort_by(|a, b| b.costs.metric.total_cmp(&a.costs.metric).then_with(|| group.offers[a.offer].id.cmp(&group.offers[b.offer].id)));
        own.better.truncate(self.rules.top);
        let worn = self.build.active_skill_set_ref().map(|set| set.groups[group.index].gems[own.socket.at].clone());
        let gem_of = |offer: usize| group.offers[offer].gem(&self.rules.levels, worn.as_ref());
        own.better.sort_by(|a, b| rounded(b.costs.metric).total_cmp(&rounded(a.costs.metric)).then_with(|| group.offers[a.offer].name.cmp(&group.offers[b.offer].name)));
        let now = &own.now;
        let row = |better: &Better| {
            let (offer, gem, costs) = (&group.offers[better.offer], gem_of(better.offer), &better.costs);
            json!({
                "gemId": offer.id,
                "name": offer.name,
                "level": gem.level,
                "quality": gem.quality,
                "special": offer.is_special,
                "tags": offer.tags,
                "description": offer.description,
                "metricValue": rounded(costs.metric),
                "metricDelta": rounded(costs.metric - now.metric),
                "metricPct": rounded(percent(costs.metric - now.metric, now.metric, costs.metric)),
                "dpsDelta": rounded(costs.dps - now.dps),
                "ehpDelta": rounded(costs.ehp - now.ehp),
                "manaCostDelta": rounded(costs.mana - now.mana),
                "lifeCostDelta": rounded(costs.life - now.life),
                "spiritReservedDelta": rounded(costs.reserved - now.reserved),
            })
        };
        let gains = |better: &&Better| {
            let gain = better.costs.metric - now.metric;
            rounded(percent(gain, now.metric, better.costs.metric)) >= self.rules.least_gain || own.socket.dead.is_some() && rounded(gain) >= 0.0
        };
        if let Some(best) = own.better.first().filter(gains) {
            group.tried[own.turn].top = own.better.iter().map(row).collect();
            let mut gem = gem_of(best.offer);
            session.check_level(&mut gem);
            self.build = reads.with_gem(&self.build, group.index, own.socket.at, gem);
            group.has_changed = true;
        }
        self.done += 1;
        Ok(())
    }

    fn report(&mut self, session: &Session, group: GroupRun) -> Result<()> {
        let known = session.known();
        let reads = SwapReads { engine: &session.engine, session: &known };
        let after = reads.costs(&self.build, &self.rules.metric, true)?;
        let look = reads.look(&self.build, group.index, &self.rules, self.never_crits, false)?;
        let final_id = |at: usize| look.as_ref().and_then(|look| look.sockets.iter().find(|socket| socket.at == at)?.id.clone());
        let mut swaps = Vec::new();
        for Tried { socket, top } in &group.tried {
            if top.is_empty() || final_id(socket.at) == socket.id {
                continue;
            }
            let warning = socket.role.map(|role| format!("Replaces {} support ({}): {}. Verify clear, uptime, or feel before applying.", role.name, socket.name, role.reason));
            swaps.push(json!({
                "id": id_of(group.index, socket),
                "groupIndex": group.index + 1,
                "groupLabel": group.name,
                "gemIndex": socket.place,
                "fromGemId": socket.id,
                "fromName": socket.name,
                "fromLevel": socket.level,
                "fromQuality": socket.quality,
                "fromTags": socket.tags,
                "fromDescription": socket.description,
                "fromUnsupported": socket.dead,
                "fromRole": socket.role.map(|role| role.name),
                "utilityWarning": warning,
                "to": top[0],
                "alternatives": top,
            }));
        }
        self.swaps.extend(swaps.iter().cloned());
        let gain = after.metric - group.before.metric;
        self.reports.push(json!({
            "groupIndex": group.index + 1,
            "label": group.name,
            "before": group.before.shown(),
            "after": after.shown(),
            "metricDelta": rounded(gain),
            "metricPct": rounded(if group.before.metric > 0.0 { gain / group.before.metric * 100.0 } else { 0.0 }),
            "evaluations": group.scored,
            "swaps": swaps,
            "preserved": group.preserved,
        }));
        Ok(())
    }

    fn turn(&mut self, session: &Session) -> Result<()> {
        let Some(mut group) = self.group.take() else {
            match self.groups.get(self.at).copied() {
                Some(index) => {
                    self.at += 1;
                    self.group = self.begin_group(session, index)?;
                }
                None => self.finish(),
            }
            return Ok(());
        };
        if let Some(mut own) = group.working.take() {
            if own.next < own.fitting.len() {
                self.score_offers(session, &mut group, &mut own)?;
                group.working = Some(own);
            } else {
                self.pick(session, &mut group, own)?;
                group.turn += 1;
            }
        } else if group.turn < group.tried.len() {
            group.working = Some(self.begin_socket(session, &group)?);
        } else if group.has_changed && group.pass < self.rules.passes {
            (group.pass, group.turn, group.has_changed) = (group.pass + 1, 0, false);
        } else {
            return self.report(session, group);
        }
        self.group = Some(group);
        Ok(())
    }

    fn finish(&mut self) {
        self.note = "done".into();
        self.outcome = Some(json!({
            "metric": self.rules.metric,
            "supportTypes": self.rules.kinds,
            "gemLevelMode": self.rules.levels,
            "groups": std::mem::take(&mut self.reports),
            "swaps": std::mem::take(&mut self.swaps),
            "preserved": std::mem::take(&mut self.preserved),
            "skipped": std::mem::take(&mut self.skipped),
            "evaluations": self.scored,
            "ms": self.started.elapsed().as_secs_f64() * 1000.0,
        }));
    }
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.skill_run = None;
    session.skill_run = Some(SkillRun::new(session, params)?);
    step(session, &json!({ "budgetMs": 80 }))
}

fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut run = session.skill_run.take().ok_or_else(|| failed("no skill optimization is running"))?;
    let budget = Duration::from_secs_f64(number(&params["budgetMs"]).unwrap_or(USUAL_BUDGET).clamp(0.0, 600_000.0) / 1000.0);
    let started = Instant::now();
    while run.outcome.is_none() && !run.is_cancelled && started.elapsed() < budget {
        run.turn(session)?;
    }
    let state = run.state();
    session.skill_run = Some(run);
    Ok(state)
}

fn cancel(session: &mut Session, _: &Value) -> Result<Value> {
    if let Some(run) = session.skill_run.as_mut().filter(|run| run.outcome.is_none()) {
        run.is_cancelled = true;
        run.group = None;
    }
    Ok(json!({ "cancelled": true }))
}

fn result(session: &mut Session, _: &Value) -> Result<Value> {
    let outcome = session.skill_run.as_ref().and_then(|run| run.outcome.clone());
    outcome.ok_or_else(|| failed("no skill optimization result"))
}

fn optimise(session: &mut Session, params: &Value) -> Result<Value> {
    let mut state = start(session, params)?;
    while state["done"] != true {
        state = step(session, &json!({ "budgetMs": 1000 }))?;
    }
    result(session, params)
}

fn apply(session: &mut Session, params: &Value) -> Result<Value> {
    let swaps = params["swaps"].as_array().filter(|swaps| !swaps.is_empty()).ok_or_else(|| failed("swaps array required"))?;
    let mut changes = Vec::with_capacity(swaps.len());
    for swap in swaps {
        let (group, at) = session.gem_place(swap, "gemIndex").map_err(|_| failed(format!("unknown gem slot {}:{}", swap["groupIndex"], swap["gemIndex"])))?;
        changes.push((swap, group, at));
    }
    session.skill_edit(|own| {
        for (swap, group, at) in changes {
            let mut gem = own.skill_set()?.groups[group].gems[at].clone();
            if flag(&swap["gemId"]).is_some() {
                let id = swap["gemId"].as_str().unwrap_or_default();
                let info = own.engine.skills().gems_by_id.get(id).ok_or_else(|| failed(format!("No gem matches {id}. list_gems gives the ids.")))?;
                own.become_gem(&mut gem, info);
            }
            if let Some(level) = whole(&swap["level"]) {
                gem.level = level;
            }
            if let Some(quality) = whole(&swap["quality"]) {
                gem.quality = quality;
            }
            own.check_level(&mut gem);
            own.groups_mut()?[group].gems[at] = gem;
        }
        own.refit = redux_calc::Refit::Every;
        Ok(())
    })
}
