use super::*;
use super::super::Document;
use std::{
    sync::{atomic::AtomicUsize, mpsc},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const BYTES: &[u8] = b"%PDF-synthetic INV/42";

fn invoice() -> Reviewed {
    Reviewed {
        company: 1,
        source: Source::Invoice("INV/42".into()),
        paper: Paper::Narrow,
        day: None,
        doc: Arc::new(Document {
            title: "INV/42".into(),
            footer: vec!["Received 50".into()],
            ..Default::default()
        }),
        stamp: (1, 2, "2026-12-01".into()).into(),
    }
}

fn targets() -> [Destination; 2] {
    [
        Destination::File("chosen.pdf".into()),
        Destination::Roll { root: "preferences".into(), queue: "Virtual Roll".into(), paper: Paper::Narrow },
    ]
}

fn until<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = poll() { return value; }
        assert!(start.elapsed() < TIMEOUT, "output stalled");
        std::thread::yield_now();
    }
}

fn finish(delivery: &mut Delivery, current: Option<&Reviewed>, count: &Arc<AtomicUsize>) -> Outcome {
    let result = until(|| {
        let calls = count.clone();
        delivery.advance(|_| current, move |target, bytes| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert!(target.selected(Path::new("chosen.pdf"), "Virtual Roll"));
            assert_eq!(bytes, BYTES);
            match target {
                Destination::Roll { .. } => Outcome::Queued,
                Destination::File(_) => Outcome::Saved,
            }
        })
    });
    assert!(!delivery.busy());
    for _ in 0..3 {
        assert_eq!(delivery.advance(|_| panic!("stale review"), |_, _| panic!("retry")), None);
    }
    result
}

#[test]
fn a_new_stamp_cannot_authorize_another_review_or_replace_export_access() {
    for change in ["denied", "company", "source", "paper", "totals", "revision", "reopened"] {
        for target in targets() {
            let mut delivery = Delivery::default();
            let mut review = invoice();
            let count = Arc::new(AtomicUsize::new(0));
            delivery.render(&review, target, |_| Ok(BYTES.to_vec())).unwrap();
            match change {
                "company" => review.company += 1,
                "source" => review.source = Source::Invoice("INV/43".into()),
                "paper" => review.paper = Paper::Wide,
                "totals" => review.doc = Arc::new(Document {
                    title: "INV/42".into(),
                    footer: vec!["Received 100".into()],
                    ..Default::default()
                }),
                "revision" => review.stamp.borrow_mut().0 += 1,
                "reopened" => review = invoice(),
                _ => {}
            }
            let current = (change != "denied").then_some(&review);
            assert_eq!(finish(&mut delivery, current, &count), Outcome::Unavailable, "{change}");
            assert_eq!(count.load(Ordering::SeqCst), 0);
        }
    }
}

#[test]
fn equivalent_statement_survives_a_refresh_but_a_changed_total_does_not() {
    for changed in [false, true] {
        let mut review = invoice();
        review.source = Source::Statement("Mira".into());
        review.doc = Arc::new(Document {
            rows: vec![vec!["Opening debt".into(), "100".into(), "50".into()]],
            footer: vec!["Total due 50".into()],
            ..Default::default()
        });
        let mut delivery = Delivery::default();
        let [target, roll] = targets();
        assert_eq!(delivery.render(&review, roll, |_| panic!()), Err(Outcome::QueueFailed));
        delivery.render(&review, target, |_| Ok(BYTES.to_vec())).unwrap();
        review.stamp.borrow_mut().0 += 1;
        if changed {
            review.doc = Arc::new(Document {
                footer: vec!["Total due 75".into()],
                ..Default::default()
            });
        }
        let count = Arc::new(AtomicUsize::new(0));
        assert_eq!(finish(&mut delivery, Some(&review), &count),
            if changed { Outcome::Unavailable } else { Outcome::Saved });
        assert_eq!(count.load(Ordering::SeqCst), usize::from(!changed));
    }
}

#[test]
fn closing_during_render_or_before_poll_never_submits() {
    for ready in [false, true] {
        for target in targets() {
            let mut delivery = Delivery::default();
            let (resume, wait) = mpsc::channel();
            let (done, finished) = mpsc::channel();
            delivery.render(&invoice(), target, move |cancel| {
                wait.recv_timeout(TIMEOUT).unwrap();
                done.send(cancel.clone()).unwrap();
                Ok(BYTES.to_vec())
            }).unwrap();
            assert_eq!(delivery.advance(|_| panic!(), |_, _| panic!()), None);
            if ready {
                resume.send(()).unwrap();
                until(|| match delivery.0.as_ref() {
                    Some(Job::Rendering(render, ..)) if render.worker.is_finished() => Some(()),
                    _ => None,
                });
            }
            drop(delivery);
            if !ready { resume.send(()).unwrap(); }
            assert!(finished.recv_timeout(TIMEOUT).unwrap().load(Ordering::Acquire));
        }
    }
    assert!(paper::render_pdf("", || true).is_err());
}

#[test]
fn duplicate_activation_and_late_completion_do_not_reach_a_replacement_preview() {
    for target in targets() {
        let roll = matches!(target, Destination::Roll { .. });
        let outcomes = if roll {
            [Outcome::Queued, Outcome::QueueFailed, Outcome::QueueUnconfirmed]
        } else {
            [Outcome::Saved, Outcome::SaveFailed, Outcome::SaveUnconfirmed]
        };
        for outcome in outcomes {
            let review = invoice();
            let mut old = Delivery::default();
            let [file, queue] = targets();
            old.render(&review, if roll { queue } else { file }, |_| Ok(BYTES.to_vec())).unwrap();
            old.render(&review, Destination::File("other.pdf".into()), |_| panic!()).unwrap();
            let calls = Arc::new(AtomicUsize::new(0));
            let (release, wait) = mpsc::channel();
            let (done, completed) = mpsc::channel();
            let wait = Arc::new(std::sync::Mutex::new(wait));
            until(|| {
                let calls = calls.clone();
                let done = done.clone();
                let gate = wait.clone();
                assert_eq!(old.advance(|_| Some(&review), move |target, bytes| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    assert!(target.selected(Path::new("chosen.pdf"), "Virtual Roll"));
                    assert_eq!(bytes, BYTES);
                    gate.lock().unwrap().recv_timeout(TIMEOUT).unwrap();
                    done.send(()).unwrap();
                    outcome
                }), None);
                matches!(&old.0, Some(Job::Submitted(..))).then_some(())
            });
            for _ in 0..3 {
                assert_eq!(old.advance(|_| panic!(), |_, _| panic!()), None);
            }
            drop(old);
            let mut new = Delivery::default();
            release.send(()).unwrap();
            completed.recv_timeout(TIMEOUT).unwrap();
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert_eq!(new.advance(|_| panic!(), |_, _| panic!()), None);
            let [file, queue] = targets();
            new.render(&review, if roll { queue } else { file }, |_| Ok(BYTES.to_vec())).unwrap();
            assert_eq!(finish(&mut new, Some(&review), &calls), outcomes[0]);
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }
    }
}

#[test]
fn failures_release_the_preview_for_a_deliberate_retry() {
    let mut delivery = Delivery::default();
    let review = invoice();
    let count = Arc::new(AtomicUsize::new(0));
    let [file, roll] = targets();
    delivery.render(&review, file, |_| Err(io::ErrorKind::Interrupted.into())).unwrap();
    assert_eq!(finish(&mut delivery, Some(&review), &count), Outcome::RenderFailed);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    delivery.render(&review, roll, |_| Ok(BYTES.to_vec())).unwrap();
    assert_eq!(until(|| delivery.advance(|_| Some(&review), |_, _| panic!("lost result"))),
        Outcome::QueueUnconfirmed);
    let [file, _] = targets();
    delivery.render(&review, file, |_| Ok(BYTES.to_vec())).unwrap();
    assert_eq!(until(|| delivery.advance(|_| Some(&review), Destination::submit)), Outcome::SaveFailed);
    let [file, _] = targets();
    delivery.render(&review, file, |_| Ok(BYTES.to_vec())).unwrap();
    assert_eq!(finish(&mut delivery, Some(&review), &count), Outcome::Saved);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
