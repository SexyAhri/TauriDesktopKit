use super::*;
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

type Trace = Arc<Mutex<Vec<String>>>;

fn module(id: &'static str) -> Plugin<Trace> {
    Plugin::new(id, move |trace: &Trace| {
        trace.lock().unwrap().push(format!("+{id}"));
        let events = trace.clone();
        Ok(Lease::new(move || {
            events.lock().unwrap().push(format!("-{id}"))
        }))
    })
}

#[test]
fn eager_diamond_starts_once_and_drops_in_reverse_order() {
    let trace = Trace::default();
    let mut reg = Registry::new();
    reg.register(module("app").requires(&["a", "b", "b"]))
        .unwrap();
    reg.register(module("b").requires(&["storage"])).unwrap();
    reg.register(module("a").requires(&["storage"])).unwrap();
    reg.register(module("storage").lazy()).unwrap();
    reg.register(module("optional").lazy()).unwrap();
    reg.start(&trace).unwrap();
    reg.start(&trace).unwrap();
    assert_eq!(
        reg.running().collect::<Vec<_>>(),
        ["storage", "a", "b", "app"]
    );
    assert_eq!(reg.stop("storage").unwrap_err().code(), "plugin.in-use");
    assert!(!reg.activate("app", &trace).unwrap());
    assert!(reg.activate("optional", &trace).unwrap());
    assert!(reg.stop("optional").unwrap());
    assert!(!reg.stop("optional").unwrap());
    drop(reg);
    assert_eq!(
        *trace.lock().unwrap(),
        [
            "+storage",
            "+a",
            "+b",
            "+app",
            "+optional",
            "-optional",
            "-app",
            "-b",
            "-a",
            "-storage"
        ]
    );
}

#[test]
fn invalid_graph_never_runs_an_earlier_hook_and_can_be_completed() {
    let trace = Trace::default();
    let mut reg = Registry::new();
    assert!(matches!(
        reg.register(module("bad id")),
        Err(Error::InvalidName(_))
    ));
    reg.register(module("early")).unwrap();
    assert!(matches!(
        reg.register(module("early")),
        Err(Error::Duplicate(_))
    ));
    reg.register(module("late").requires(&["missing"]).lazy())
        .unwrap();
    assert!(matches!(
        reg.start(&trace),
        Err(Error::Missing {
            plugin: "late",
            dependency: "missing"
        })
    ));
    assert!(trace.lock().unwrap().is_empty());
    reg.register(module("missing").lazy()).unwrap();
    reg.start(&trace).unwrap();
    assert_eq!(*trace.lock().unwrap(), ["+early"]);
    assert_eq!(
        reg.activate("absent", &trace).unwrap_err().code(),
        "plugin.unknown"
    );
    reg.activate("late", &trace).unwrap();
    reg.shutdown();
    reg.shutdown();
    assert_eq!(
        *trace.lock().unwrap(),
        ["+early", "+missing", "+late", "-late", "-missing", "-early"]
    );
}

#[test]
fn cycle_reports_only_the_closed_path_in_dependency_order() {
    let mut reg = Registry::new();
    reg.register(module("root").requires(&["a"])).unwrap();
    reg.register(module("a").requires(&["b"])).unwrap();
    reg.register(module("b").requires(&["a"])).unwrap();
    let Err(Error::Cycle(path)) = reg.validate() else {
        panic!("cycle expected")
    };
    assert_eq!(path, ["a", "b", "a"]);
    let mut single = Registry::new();
    single.register(module("self").requires(&["self"])).unwrap();
    assert_eq!(single.validate().unwrap_err().code(), "plugin.cycle");
}

#[test]
fn failed_lazy_branch_rolls_back_only_new_services_and_can_retry() {
    let trace = Trace::default();
    let mut reg = Registry::new();
    let fail = AtomicBool::new(true);
    reg.register(module("running")).unwrap();
    reg.register(module("store").lazy()).unwrap();
    reg.register(module("cache").requires(&["store"]).lazy())
        .unwrap();
    reg.register(
        Plugin::new("reader", move |_: &Trace| {
            if fail.swap(false, Ordering::SeqCst) {
                return Err(io::Error::other("temporary").into());
            }
            Ok(Lease::hold(()))
        })
        .requires(&["running", "cache"])
        .lazy(),
    )
    .unwrap();
    reg.start(&trace).unwrap();
    let err = reg.activate("reader", &trace).unwrap_err();
    assert_eq!(err.code(), "plugin.start");
    assert!(error::Error::source(&err).unwrap().is::<io::Error>());
    assert_eq!(reg.running().collect::<Vec<_>>(), ["running"]);
    assert_eq!(
        *trace.lock().unwrap(),
        ["+running", "+store", "+cache", "-cache", "-store"]
    );
    reg.activate("reader", &trace).unwrap();
    assert!(reg.is_active("store"));
    reg.shutdown();
    assert_eq!(
        *trace.lock().unwrap(),
        [
            "+running", "+store", "+cache", "-cache", "-store", "+store", "+cache", "-cache",
            "-store", "-running"
        ]
    );
}

#[test]
fn failed_eager_start_and_dropped_registry_release_exactly_once() {
    let trace = Trace::default();
    let mut reg = Registry::new();
    reg.register(module("guard")).unwrap();
    reg.register(Plugin::new("fail", |_| Err("unavailable".into())))
        .unwrap();
    assert!(reg.start(&trace).is_err());
    assert_eq!(reg.running().count(), 0);
    drop(reg);
    assert_eq!(*trace.lock().unwrap(), ["+guard", "-guard"]);
}
