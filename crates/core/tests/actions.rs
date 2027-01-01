//! The action catalogue: self-description, checks, warnings, authors.

mod common;
use common::*;
use corpus_core::actions::{Response, Warning, catalogue};
use corpus_core::checks::{PlanChecks, SessionChange};
use corpus_core::msg::Msg;
use corpus_core::{Author, Ctx, Kind, PersonDoc};
use serde_json::{Value, json};

#[test]
fn every_action_describes_itself() {
    let s = mem_store(30, "2027-01-04", "dev-a");
    let all = corpus_core::actions::describe_all(&s);
    let list = all.as_array().unwrap();
    assert_eq!(list.len(), catalogue().len());
    assert!(list.len() > 60);
    for a in list {
        assert!(a["id"].is_string() && a["label"].is_string() && a["help"].is_string());
        for f in a["fields"].as_array().unwrap() {
            assert!(
                f["name"].is_string() && f["type"].is_string() && f["label"].is_string(),
                "{a}"
            );
        }
    }
    // Limits come from the settings, and follow the person's value.
    let minutes = |s: &corpus_core::Store| {
        corpus_core::actions::describe_all(s)
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "done.record")
            .unwrap()["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == "minutes")
            .unwrap()["max"]
            .clone()
    };
    assert_eq!(minutes(&s), json!(1440.0));
    let mut s = s;
    run(
        &mut s,
        &ctx("2027-01-04", "dev-a"),
        "setting.set",
        json!({"key": "limits.session_minutes_max", "value": 600}),
    );
    assert_eq!(minutes(&s), json!(600.0));
}

/// A stand-in for the engine of step 2: warns about load on any session longer than 90 min.
struct FakeEngine;
impl PlanChecks for FakeEngine {
    fn session_change(&self, _: &PersonDoc, c: &SessionChange) -> Vec<Warning> {
        if c.session["minutes"].as_i64().unwrap_or(0) > 90 {
            vec![Warning::new("load-session", Msg::new("warn-erase-final"))]
        } else {
            vec![]
        }
    }
    fn goal_change(&self, _: &PersonDoc, _: &Value) -> Vec<Warning> {
        vec![]
    }
}

#[test]
fn engine_checks_warn_once_then_run() {
    let c = ctx("2027-01-04", "dev-a");
    let mut s = mem_store(31, "2027-01-04", "dev-a");
    s.checks = Box::new(FakeEngine);
    let args = json!({"day": "2027-01-06", "activity": "running", "minutes": 120});
    let r = try_run(&mut s, &c, "planned.add", args.clone());
    let Response::NeedsConfirmation { warnings } = &r else {
        panic!("{r:?}")
    };
    assert_eq!(warnings[0].key, "load-session");
    assert_eq!(
        s.doc.count(Kind::Planned),
        0,
        "nothing written before confirmation"
    );
    let r = s
        .execute(
            &c,
            &corpus_core::actions::Request::new("planned.add", args).confirmed(&r.warning_keys()),
        )
        .unwrap();
    assert!(r.is_done());
    assert_eq!(s.doc.count(Kind::Planned), 1);
}

#[test]
fn only_the_impossible_is_refused() {
    let c = ctx("2027-01-04", "dev-a");
    let mut s = mem_store(32, "2027-01-04", "dev-a");
    let refused = |r: Response| matches!(r, Response::Refused { .. });
    assert!(
        refused(try_run(
            &mut s,
            &c,
            "planned.add",
            json!({"day": "2027-01-01"})
        )),
        "past day"
    );
    run(
        &mut s,
        &c,
        "planned.add",
        json!({"day": "2027-01-05", "time": "07:00"}),
    );
    assert!(
        refused(try_run(
            &mut s,
            &c,
            "planned.add",
            json!({"day": "2027-01-05", "time": "07:00"})
        )),
        "same time"
    );
    assert!(
        refused(try_run(
            &mut s,
            &c,
            "done.record",
            json!({"day": "2027-01-05"})
        )),
        "future"
    );
    assert!(
        refused(try_run(
            &mut s,
            &c,
            "done.record",
            json!({"day": "2027-01-04", "minutes": 5000})
        )),
        "outside possible"
    );
    assert!(
        refused(try_run(
            &mut s,
            &c,
            "done.record",
            json!({"day": "2027-01-04", "difficulty": 11})
        )),
        "scale"
    );
    assert!(
        refused(try_run(
            &mut s,
            &c,
            "done.record",
            json!({"day": "2027-01-04", "nonsense": 1})
        )),
        "unknown field"
    );
    assert!(refused(try_run(
        &mut s,
        &c,
        "availability.set",
        json!({"slots": [{"day": 1, "start": "10:00", "end": "09:00"}]})
    )));
    assert!(refused(try_run(
        &mut s,
        &c,
        "setting.set",
        json!({"key": "load.window_days", "value": 100000})
    )));
    // Risky but possible: a warning, then it runs.
    assert!(matches!(
        try_run(
            &mut s,
            &c,
            "setting.set",
            json!({"key": "load.window_days", "value": 60})
        ),
        Response::NeedsConfirmation { .. }
    ));
    assert!(matches!(
        try_run(&mut s, &c, "done.record", json!({"day": "2026-11-01"})),
        Response::NeedsConfirmation { .. }
    ));
    assert!(matches!(
        try_run(
            &mut s,
            &c,
            "goal.add",
            json!({"title": "x", "deadline": "2026-01-01"})
        ),
        Response::NeedsConfirmation { .. }
    ));
}

#[test]
fn one_time_notices_are_given_once() {
    let c = ctx("2027-01-04", "dev-a");
    let mut s = mem_store(33, "2027-01-04", "dev-a");
    let notices = |r: Response| match r {
        Response::Done { notices, .. } => notices.into_iter().map(|m| m.id).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        notices(try_run(&mut s, &c, "person.welcome", json!({}))),
        vec!["notice-not-medical", "notice-noting-optional"]
    );
    assert!(notices(try_run(&mut s, &c, "person.welcome", json!({}))).is_empty());
    assert_eq!(
        notices(try_run(
            &mut s,
            &c,
            "identity.set",
            json!({"birth_date": "2012-05-01"})
        )),
        vec!["notice-minor"]
    );
    assert!(
        notices(try_run(
            &mut s,
            &c,
            "identity.set",
            json!({"birth_date": "2012-05-02"})
        ))
        .is_empty()
    );
    assert_eq!(
        notices(try_run(&mut s, &c, "health.add", json!({"zone": "knee"}))),
        vec!["notice-consult"]
    );
    assert!(
        notices(try_run(
            &mut s,
            &c,
            "checkin.record",
            json!({"date": "2027-01-04", "general_pain": 8})
        ))
        .is_empty()
    );
}

#[test]
fn who_may_do_what() {
    let mut s = mem_store(34, "2027-01-04", "dev-a");
    let person = ctx("2027-01-04", "dev-a");
    let migration = Ctx::new(person.now, Author::Migration, "dev-a");
    let rec = json!({"kind": "notes", "id": "x", "record": {}});
    assert!(matches!(
        try_run(&mut s, &person, "record.restore", rec.clone()),
        Response::Refused { .. }
    ));
    let rec = json!({"kind": "messages", "id": "m1", "record": {"from": "person", "text": {"text": "hello"}}});
    assert!(try_run(&mut s, &migration, "record.restore", rec).is_done());
    assert!(matches!(
        try_run(
            &mut s,
            &person,
            "condition.open",
            json!({"name": "x", "start": "2027-01-01"})
        ),
        Response::Refused { .. }
    ));
    // Every change says who made it.
    let n = run(&mut s, &person, "note.add", json!({"text": "t"}));
    let f = s.doc.get(Kind::Fact, &id(&n)).unwrap();
    assert_eq!(f["created_by"], "person");
    assert_eq!(f["created_at"], "2027-01-04T09:00:00");
    assert_eq!(f["person"], s.doc.person().as_str());
    let connector = Ctx::new(person.now, Author::Connector, "dev-a");
    let p = run(
        &mut s,
        &connector,
        "planned.add",
        json!({"day": "2027-01-05"}),
    );
    assert_eq!(
        s.doc.get(Kind::Planned, &id(&p)).unwrap()["created_by"],
        "connector"
    );
    assert_eq!(s.doc.get(Kind::Planned, &id(&p)).unwrap()["frozen"], true);
}
