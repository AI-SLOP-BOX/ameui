use super::*;
use std::{sync::mpsc, time::Duration};

fn wait_for<T>(handle: &TaskHandle<T>, expected: TaskStatus) {
    let deadline = crate::wasm_time::Instant::now() + Duration::from_secs(2);
    while crate::wasm_time::Instant::now() < deadline {
        if handle.snapshot().status == expected {
            return;
        }
        thread::yield_now();
    }
    panic!(
        "task did not reach {expected:?}; got {:?}",
        handle.snapshot()
    );
}

#[test]
fn task_reports_progress_and_typed_result() {
    let (tx, _rx) = mpsc::channel();
    let manager = TaskManager::new(move |_| {
        let _ = tx.send(());
    });
    let handle = manager.spawn("index", |context| {
        context.report_progress(0.4, "Scanning");
        Ok(42usize)
    });
    wait_for(&handle, TaskStatus::Completed);
    assert_eq!(handle.snapshot().progress, Some(0.4));
    handle.cancel();
    assert_eq!(handle.snapshot().status, TaskStatus::Completed);
    assert_eq!(handle.take_result(), Some(Ok(42)));
    assert_eq!(handle.take_result(), None);
}

#[test]
fn task_manager_publishes_future_results_without_blocking_the_caller() {
    let manager = TaskManager::with_max_concurrency(1);
    let handle = manager.spawn_future("async lookup", async { Ok(42_u32) });

    wait_for(&handle, TaskStatus::Completed);
    assert_eq!(handle.take_result(), Some(Ok(42)));
}

#[test]
fn scoped_latest_future_discards_superseded_result() {
    let manager = TaskManager::with_max_concurrency(1);
    let mut scope = manager.scope();
    let old = scope.spawn_latest_future("query", "old lookup", async { Ok("old") });
    let new = scope.spawn_latest_future("query", "new lookup", async { Ok("new") });

    wait_for(&new, TaskStatus::Completed);
    assert!(scope.take_latest_result("query", &old).is_none());
    assert_eq!(scope.take_latest_result("query", &new), Some(Ok("new")));
}

#[test]
fn finished_event_task_remains_queryable_until_acknowledged() {
    let manager = TaskManager::new(|_| {});
    let finished = manager.spawn("finished", |_| Ok(()));
    wait_for(&finished, TaskStatus::Completed);

    // Starting unrelated work must not evict a completion whose UI event
    // is still queued; AmeRuntime reads the snapshot while handling it.
    let next = manager.spawn("next", |_| Ok(()));
    assert!(manager.snapshot_by_id(finished.id().get()).is_some());
    manager.acknowledge(finished.id());
    // The first notification may have represented Running, so a newer
    // completion remains registered until the follow-up is acknowledged.
    assert!(manager.snapshot_by_id(finished.id().get()).is_some());
    manager.acknowledge(finished.id());
    assert!(manager.snapshot_by_id(finished.id().get()).is_none());
    wait_for(&next, TaskStatus::Completed);
}

#[test]
fn polling_task_manager_prunes_finished_entries_when_spawning_again() {
    let manager = TaskManager::default();
    let finished = manager.spawn("finished", |_| Ok(()));
    wait_for(&finished, TaskStatus::Completed);
    let next = manager.spawn("next", |_| Ok(()));
    assert!(manager.snapshot_by_id(finished.id().get()).is_none());
    wait_for(&next, TaskStatus::Completed);
}

#[test]
fn task_scope_cancels_cooperatively_on_drop() {
    let manager = TaskManager::default();
    let (started_tx, started_rx) = mpsc::channel();
    let (cancelled_tx, cancelled_rx) = mpsc::channel();
    let handle: TaskHandle<usize>;
    {
        let mut scope = manager.scope();
        handle = scope.spawn::<usize>("search", move |context| {
            let _ = started_tx.send(());
            loop {
                if context.is_cancelled() {
                    let _ = cancelled_tx.send(());
                    return Err(TaskError::Cancelled);
                }
                thread::yield_now();
            }
        });
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    cancelled_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    wait_for(&handle, TaskStatus::Cancelled);
    assert_eq!(handle.take_result(), None);
}

#[test]
fn manager_shutdown_cancels_scoped_work_and_rejects_new_submissions() {
    let manager = TaskManager::default();
    let (started_tx, started_rx) = mpsc::channel();
    let (cancelled_tx, cancelled_rx) = mpsc::channel();
    let mut scope = manager.scope();
    let handle = scope.spawn_latest::<()>("window-owned", "window-owned", move |context| {
        let _ = started_tx.send(());
        loop {
            if context.is_cancelled() {
                let _ = cancelled_tx.send(());
                return Err(TaskError::Cancelled);
            }
            thread::yield_now();
        }
    });

    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    // Closing the window cancels its manager even though a host still
    // owns the scope (and therefore another manager reference).
    manager.shutdown();

    cancelled_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    wait_for(&handle, TaskStatus::Cancelled);
    assert_eq!(handle.take_result(), Some(Err(TaskError::Cancelled)));
    // Keep the external scope alive through the cancellation assertion.
    assert!(scope.is_latest("window-owned", &handle));

    let rejected = scope.spawn_latest("window-owned", "after-close", |_| Ok(()));
    wait_for(
        &rejected,
        TaskStatus::Failed("task manager is shutting down".to_owned()),
    );
}

#[test]
fn task_scope_discards_completed_results_after_drop() {
    let manager = TaskManager::default();
    let handle;
    {
        let mut scope = manager.scope();
        handle = scope.spawn("finished before view closes", |_| Ok("stale"));
        wait_for(&handle, TaskStatus::Completed);
    }
    assert_eq!(handle.take_result(), None);
}

#[test]
fn task_scope_discards_pruned_completed_results_after_drop() {
    let manager = TaskManager::default();
    let mut scope = manager.scope();
    let handle = scope.spawn("finished before unrelated work", |_| Ok("stale"));
    wait_for(&handle, TaskStatus::Completed);
    let unrelated = scope.spawn("unrelated", |_| Ok(()));
    wait_for(&unrelated, TaskStatus::Completed);

    drop(scope);
    assert_eq!(handle.take_result(), None);
}

#[test]
fn latest_task_scope_discards_a_delayed_result_from_an_old_request() {
    let manager = TaskManager::default();
    let mut scope = manager.scope();
    let old = scope.spawn_latest("search", "old search", |_| Ok("old"));
    wait_for(&old, TaskStatus::Completed);

    let current = scope.spawn_latest("search", "new search", |_| Ok("new"));
    wait_for(&current, TaskStatus::Completed);

    assert!(!scope.is_latest("search", &old));
    assert_eq!(old.take_result(), None);
    assert_eq!(scope.take_latest_result("search", &old), None);
    assert!(scope.is_latest("search", &current));
    assert_eq!(
        scope.take_latest_result("search", &current),
        Some(Ok("new"))
    );
}

#[test]
fn latest_task_scope_prunes_finished_keys_after_handles_are_dropped() {
    let manager = TaskManager::default();
    let mut scope = manager.scope();

    for index in 0..64 {
        let handle = scope.spawn_latest(format!("query-{index}"), "search", |_| Ok(()));
        wait_for(&handle, TaskStatus::Completed);
        drop(handle);
    }

    // The scope should retain live/latest handles, not one dead key for every
    // completed request made by a long-lived screen.
    let deadline = Instant::now() + Duration::from_secs(2);
    while scope.latest.len() > 1 && Instant::now() < deadline {
        scope.prune_finished_latest();
        thread::yield_now();
    }
    scope.prune_finished_latest();
    assert!(
        scope.latest.len() <= 1,
        "finished keyed requests accumulated: {}",
        scope.latest.len()
    );
}

#[test]
fn latest_task_scope_discards_old_result_after_unrelated_finished_work() {
    let manager = TaskManager::default();
    let mut scope = manager.scope();
    let old = scope.spawn_latest("search", "old search", |_| Ok("old"));
    wait_for(&old, TaskStatus::Completed);

    // Starting unrelated work prunes finished tasks from the scope's
    // cancellation list. The keyed latest request must still invalidate
    // the old handle when a replacement is started afterward.
    let unrelated = scope.spawn("unrelated", |_| Ok(()));
    wait_for(&unrelated, TaskStatus::Completed);
    let current = scope.spawn_latest("search", "new search", |_| Ok("new"));
    wait_for(&current, TaskStatus::Completed);

    assert_eq!(old.take_result(), None);
    assert_eq!(
        scope.take_latest_result("search", &current),
        Some(Ok("new"))
    );
}

#[test]
fn cancelling_latest_forgets_key_and_discards_an_unapplied_result() {
    let manager = TaskManager::default();
    let mut scope = manager.scope();
    let search = scope.spawn_latest("search", "search", |_| Ok("stale result"));
    wait_for(&search, TaskStatus::Completed);

    assert!(scope.is_latest("search", &search));
    assert!(scope.cancel_latest("search"));
    assert!(!scope.is_latest("search", &search));
    assert_eq!(search.take_result(), None);
    assert_eq!(scope.take_latest_result("search", &search), None);
    assert!(!scope.cancel_latest("search"));
}

#[test]
fn cancelling_latest_requests_cooperative_stop_for_running_work() {
    let manager = TaskManager::with_max_concurrency(1);
    let mut scope = manager.scope();
    let (started_tx, started_rx) = mpsc::channel();
    let search = scope.spawn_latest("search", "search", move |context| {
        started_tx.send(()).unwrap();
        while !context.is_cancelled() {
            thread::yield_now();
        }
        context.checkpoint()?;
        Ok(())
    });
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("search worker started");

    assert!(scope.cancel_latest("search"));
    wait_for(&search, TaskStatus::Cancelled);
    assert!(!scope.is_latest("search", &search));
    assert_eq!(search.take_result(), None);
}

#[test]
fn bounded_manager_rejects_tasks_when_its_pending_queue_is_full() {
    let manager = TaskManager::with_limits(1, 1);
    assert_eq!(manager.max_pending_tasks(), 1);

    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let running = manager.spawn("running", move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    let queued = manager.spawn("queued", |_| Ok(2));
    assert_eq!(manager.pending_tasks(), 1);
    let rejected = manager.spawn("rejected", |_| Ok(3));
    assert_eq!(manager.pending_tasks(), 1);
    assert_eq!(
        rejected.snapshot().status,
        TaskStatus::Failed("task queue is full".into())
    );
    assert_eq!(
        rejected.take_result(),
        Some(Err(TaskError::Failed("task queue is full".into())))
    );

    release_tx.send(()).unwrap();
    wait_for(&running, TaskStatus::Completed);
    wait_for(&queued, TaskStatus::Completed);
    assert_eq!(manager.pending_tasks(), 0);
}

#[test]
fn replacing_a_queued_latest_task_reclaims_its_queue_slot() {
    let manager = TaskManager::with_limits(1, 1);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let running = manager.spawn("running", move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    let mut scope = manager.scope();
    let stale = scope.spawn_latest("search", "old search", |_| Ok("old"));
    assert_eq!(manager.pending_tasks(), 1);
    let current = scope.spawn_latest("search", "new search", |_| Ok("new"));
    assert_eq!(stale.snapshot().status, TaskStatus::Cancelled);
    assert_eq!(stale.take_result(), None);
    assert_eq!(manager.pending_tasks(), 1);

    release_tx.send(()).unwrap();
    wait_for(&running, TaskStatus::Completed);
    wait_for(&current, TaskStatus::Completed);
    assert_eq!(
        scope.take_latest_result("search", &current),
        Some(Ok("new"))
    );
    assert_eq!(manager.pending_tasks(), 0);
}

#[test]
fn timing_out_a_queued_task_reclaims_its_queue_slot() {
    let manager = TaskManager::with_limits(1, 1);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let running = manager.spawn("running", move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    let expired = manager.spawn_with_timeout("expired", Duration::from_millis(30), |_| Ok(1));
    assert_eq!(manager.pending_tasks(), 1);
    thread::sleep(Duration::from_millis(40));
    assert_eq!(expired.snapshot().status, TaskStatus::TimedOut);
    assert_eq!(expired.take_result(), Some(Err(TaskError::TimedOut)));
    assert_eq!(manager.pending_tasks(), 0);

    let next = manager.spawn("next", |_| Ok(2));
    assert_eq!(manager.pending_tasks(), 1);
    release_tx.send(()).unwrap();
    wait_for(&running, TaskStatus::Completed);
    wait_for(&next, TaskStatus::Completed);
    assert_eq!(manager.pending_tasks(), 0);
}

#[test]
fn panic_is_reported_as_terminal_status() {
    let manager = TaskManager::default();
    let handle = manager.spawn::<usize>("panic", |_| panic!("worker panic"));
    wait_for(&handle, TaskStatus::Panicked);
    assert_eq!(handle.take_result(), Some(Err(TaskError::Panicked)));
}

#[test]
fn task_errors_are_available_without_blocking() {
    let manager = TaskManager::default();
    let handle = manager.spawn::<()>("read", |_| Err(TaskError::failed("disk unavailable")));
    wait_for(&handle, TaskStatus::Failed("disk unavailable".into()));
    assert_eq!(
        handle.take_result(),
        Some(Err(TaskError::Failed("disk unavailable".into())))
    );
}

#[test]
fn task_timeout_is_reported_at_a_cooperative_checkpoint() {
    let manager = TaskManager::with_max_concurrency(1);
    let (started_tx, started_rx) = mpsc::channel();
    let handle =
        manager.spawn_with_timeout::<()>("bounded scan", Duration::from_millis(200), move |ctx| {
            started_tx.send(()).unwrap();
            loop {
                ctx.checkpoint()?;
                thread::sleep(Duration::from_millis(1));
            }
        });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    wait_for(&handle, TaskStatus::TimedOut);
    assert!(handle.snapshot().status.is_finished());
    assert_eq!(handle.take_result(), Some(Err(TaskError::TimedOut)));
}

#[test]
fn noncooperative_timeout_is_published_without_waiting_for_the_worker() {
    let manager = TaskManager::with_max_concurrency(1);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let handle = manager.spawn_with_timeout(
        "blocked system call",
        Duration::from_millis(30),
        move |_| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            Ok(7)
        },
    );
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(manager.next_deadline().is_some());

    // Force the expiry deterministically: pass an instant past the deadline
    // instead of sleeping past a 30ms wall-clock timeout that CI load can
    // delay past (and the executor discards queued tasks it has marked
    // TimedOut before the worker ever runs them, dropping started_tx).
    assert!(manager.expire_due(Instant::now() + Duration::from_secs(3600)));
    assert_eq!(handle.snapshot().status, TaskStatus::TimedOut);
    assert_eq!(handle.take_result(), Some(Err(TaskError::TimedOut)));
    assert_eq!(manager.next_deadline(), None);

    release_tx.send(()).unwrap();
    wait_for(&handle, TaskStatus::TimedOut);
}

#[test]
fn timeout_still_finishes_a_task_after_cancellation_was_requested() {
    let manager = TaskManager::with_max_concurrency(1);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (finished_tx, finished_rx) = mpsc::channel();
    let handle = manager.spawn_with_timeout(
        "cancelled but still running",
        Duration::from_millis(30),
        move |_| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            finished_tx.send(()).unwrap();
            Ok(7)
        },
    );
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    handle.cancel();
    assert_eq!(handle.snapshot().status, TaskStatus::CancelRequested);

    // Deterministic forced expiry (see the noncooperative test above): an
    // instant past the deadline expires it regardless of scheduler delay.
    assert!(manager.expire_due(Instant::now() + Duration::from_secs(3600)));
    assert_eq!(handle.snapshot().status, TaskStatus::TimedOut);
    assert_eq!(handle.take_result(), Some(Err(TaskError::TimedOut)));
    assert_eq!(manager.next_deadline(), None);

    release_tx.send(()).unwrap();
    finished_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    wait_for(&handle, TaskStatus::TimedOut);
}

#[test]
fn late_success_is_discarded_and_queued_work_can_expire() {
    let manager = TaskManager::with_max_concurrency(1);
    let (first_started_tx, first_started_rx) = mpsc::channel();
    let (release_first_tx, release_first_rx) = mpsc::channel();
    let first = manager.spawn("hold worker", move |_| {
        first_started_tx.send(()).unwrap();
        release_first_rx.recv().unwrap();
        Ok(())
    });
    first_started_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap();

    let (queued_started_tx, queued_started_rx) = mpsc::channel();
    let queued =
        manager.spawn_with_timeout("queued request", Duration::from_millis(30), move |_| {
            queued_started_tx.send(()).unwrap();
            Ok(())
        });
    thread::sleep(Duration::from_millis(50));
    release_first_tx.send(()).unwrap();
    wait_for(&first, TaskStatus::Completed);
    wait_for(&queued, TaskStatus::TimedOut);
    assert!(queued_started_rx.try_recv().is_err());
    assert_eq!(queued.take_result(), Some(Err(TaskError::TimedOut)));

    let (late_started_tx, late_started_rx) = mpsc::channel();
    let late = manager.spawn_with_timeout("slow response", Duration::from_millis(100), move |_| {
        late_started_tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(150));
        Ok(42)
    });
    late_started_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    wait_for(&late, TaskStatus::TimedOut);
    assert_eq!(late.take_result(), Some(Err(TaskError::TimedOut)));
}

#[test]
fn worker_limit_queues_tasks_instead_of_spawning_more_threads() {
    let manager = TaskManager::with_max_concurrency(1);
    assert_eq!(manager.active_workers(), 0);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let first = manager.spawn("first", move |_| {
        started_tx.send(1).unwrap();
        release_rx.recv().unwrap();
        Ok(1usize)
    });
    let (second_tx, second_rx) = mpsc::channel();
    let second = manager.spawn("second", move |_| {
        second_tx.send(()).unwrap();
        Ok(2usize)
    });

    assert_eq!(manager.active_workers(), 1);
    assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
    assert!(second_rx.recv_timeout(Duration::from_millis(30)).is_err());
    release_tx.send(()).unwrap();
    second_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    wait_for(&first, TaskStatus::Completed);
    wait_for(&second, TaskStatus::Completed);
}

#[test]
fn queued_cancellation_completes_with_a_typed_error() {
    let manager = TaskManager::with_max_concurrency(1);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let first = manager.spawn("worker lock", move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    let (queued_started_tx, queued_started_rx) = mpsc::channel();
    let queued = manager.spawn("queued", move |_| {
        queued_started_tx.send(()).unwrap();
        Ok(())
    });
    queued.cancel();
    release_tx.send(()).unwrap();

    wait_for(&first, TaskStatus::Completed);
    wait_for(&queued, TaskStatus::Cancelled);
    assert!(queued_started_rx.try_recv().is_err());
    assert_eq!(queued.take_result(), Some(Err(TaskError::Cancelled)));
}

#[test]
fn dropping_manager_drains_cancelled_queued_jobs_without_running_them() {
    let manager = TaskManager::with_max_concurrency(1);
    let (started_tx, started_rx) = mpsc::channel();
    let first = manager.spawn::<()>("cooperative", move |context| {
        started_tx.send(()).unwrap();
        loop {
            context.checkpoint()?;
            thread::yield_now();
        }
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    let (queued_started_tx, queued_started_rx) = mpsc::channel();
    let queued = manager.spawn("queued", move |_| {
        queued_started_tx.send(()).unwrap();
        Ok(())
    });
    drop(manager);

    wait_for(&first, TaskStatus::Cancelled);
    wait_for(&queued, TaskStatus::Cancelled);
    assert!(queued_started_rx.try_recv().is_err());
    assert_eq!(first.take_result(), Some(Err(TaskError::Cancelled)));
    assert_eq!(queued.take_result(), Some(Err(TaskError::Cancelled)));
}

#[test]
fn unchanged_progress_does_not_advance_revision_or_wake_the_ui() {
    let manager = TaskManager::with_max_concurrency(1);
    let (context_tx, context_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let handle = manager.spawn("unchanged progress", move |context| {
        context.report_progress(0.5, "halfway");
        context_tx.send(context.clone()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });
    let context = context_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(handle.snapshot().progress, Some(0.5));

    // Drain any coalesced startup/progress notification before measuring
    // whether an identical progress report publishes another revision.
    for _ in 0..8 {
        manager.acknowledge(handle.id());
        if !handle.control.notification_pending.load(Ordering::Acquire) {
            break;
        }
    }
    assert!(!handle.control.notification_pending.load(Ordering::Acquire));
    let revision = handle.control.revision.load(Ordering::Acquire);
    context.report_progress(0.5, "halfway");
    assert_eq!(handle.control.revision.load(Ordering::Acquire), revision);
    assert!(!handle.control.notification_pending.load(Ordering::Acquire));

    context.report_progress(0.75, "three quarters");
    assert_eq!(
        handle.control.revision.load(Ordering::Acquire),
        revision + 1
    );
    assert!(handle.control.notification_pending.load(Ordering::Acquire));

    release_tx.send(()).unwrap();
    wait_for(&handle, TaskStatus::Completed);
}

#[test]
fn progress_notifications_coalesce_until_acknowledged() {
    let (tx, rx) = mpsc::channel();
    let (context_tx, context_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let manager = TaskManager::new(move |id| {
        let _ = tx.send(id);
    });
    let handle = manager.spawn("coalesce", move |context| {
        context.report_progress(0.1, "one");
        context_tx.send(context.clone()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });
    let context = context_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        handle.id()
    );
    context.report_progress(0.1, "one");
    context.report_progress(0.2, "two");
    assert!(rx.try_recv().is_err());
    manager.acknowledge(handle.id());
    context.report_progress(0.3, "three");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        handle.id()
    );
    release_tx.send(()).unwrap();
    wait_for(&handle, TaskStatus::Completed);
}

#[test]
fn completion_that_arrives_during_notification_handling_is_delivered_again() {
    let (notify_tx, notify_rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let manager = TaskManager::new(move |id| {
        let _ = notify_tx.send(id);
    });
    let handle = manager.spawn("finish during update", move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok(())
    });

    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(
        notify_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        handle.id()
    );
    assert_eq!(handle.snapshot().status, TaskStatus::Running);

    // Completion is coalesced into the already-pending Running event.
    release_tx.send(()).unwrap();
    wait_for(&handle, TaskStatus::Completed);
    assert!(notify_rx.try_recv().is_err());

    // Acknowledge that earlier event after reading its stale Running
    // snapshot. The revision check must enqueue the final state again.
    manager.acknowledge(handle.id());
    assert_eq!(
        notify_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        handle.id()
    );
    assert_eq!(handle.snapshot().status, TaskStatus::Completed);
    manager.acknowledge(handle.id());
    assert!(manager.snapshot_by_id(handle.id().get()).is_none());
}

#[test]
fn timeout_result_is_delivered_once_even_if_worker_finishes_later() {
    let m = TaskManager::with_max_concurrency(1);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let h = m.spawn_with_timeout("blocked", Duration::from_secs(10), move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok(7)
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(m.expire_due(Instant::now() + Duration::from_secs(20)));
    assert_eq!(h.take_result(), Some(Err(TaskError::TimedOut)));
    assert_eq!(h.take_result(), None);
    release_tx.send(()).unwrap();
    let barrier = m.spawn("barrier", |_| Ok(()));
    let until = Instant::now() + Duration::from_secs(2);
    while !barrier.snapshot().status.is_finished() && Instant::now() < until {
        std::thread::yield_now();
    }
    assert!(barrier.snapshot().status.is_finished());
    assert_eq!(h.take_result(), None);
}
