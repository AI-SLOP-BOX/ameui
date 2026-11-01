use super::*;

#[test]
fn ame_runtime_exposes_the_host_task_manager_after_startup() {
    let mut runtime = compile("counter.ame", COUNTER).unwrap();
    assert!(runtime.task_manager().is_none());
    crate::app::App::on_task_manager_ready(&mut runtime, crate::task::TaskManager::default());
    assert!(runtime.task_manager().is_some());
}

#[test]
fn task_updates_drive_ame_async_status_and_optional_progress_bindings() {
    let source = r#"
app TaskStatusDemo {
  window { title: "Task status" size: 640, 480 min_size: 320, 240 }
  bind status: String = "loading";
  bind progress: Float? = null;
  view {
    VStack(spacing: 8) {
      Async(status) {
        loading: Text("Loading")
        error: Text("Failed")
        cancelled: Text("Cancelled")
        timeout: Text("Timed out")
        content: Text("Finished")
      }
    }
  }
}
"#;
    let mut runtime = compile("task_status.ame", source).unwrap();
    let manager = crate::task::TaskManager::with_max_concurrency(1);
    crate::app::App::on_task_manager_ready(&mut runtime, manager.clone());
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let task = manager.spawn("Load project", move |context| {
        context.report_progress(0.5, "Half complete");
        release_rx
            .recv()
            .map_err(|error| crate::task::TaskError::failed(error.to_string()))?;
        context.report_progress(1.0, "Complete");
        Ok(())
    });
    runtime
        .bind_task_status("status", Some("progress"), task.id())
        .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while task.snapshot().progress != Some(0.5) && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(task.snapshot().progress, Some(0.5));
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: task.id().get(),
        },
    );
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("loading".into()))
    );
    assert_eq!(
        runtime.state("progress"),
        Some(&Value::Optional(Some(Box::new(Value::Float(0.5)))))
    );

    release_tx.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !task.snapshot().status.is_finished() && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(task.snapshot().status, crate::task::TaskStatus::Completed);
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: task.id().get(),
        },
    );
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("content".into()))
    );
    assert_eq!(
        runtime.state("progress"),
        Some(&Value::Optional(Some(Box::new(Value::Float(1.0)))))
    );

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let cancelled = manager.spawn::<()>("Cancel project load", move |context| {
        let _ = started_tx.send(());
        loop {
            context.checkpoint()?;
            thread::yield_now();
        }
    });
    runtime
        .bind_task_status("status", Some("progress"), cancelled.id())
        .unwrap();
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("cancellable task should start");
    cancelled.cancel();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !cancelled.snapshot().status.is_finished() && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(
        cancelled.snapshot().status,
        crate::task::TaskStatus::Cancelled
    );
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: cancelled.id().get(),
        },
    );
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("cancelled".into()))
    );
    assert!(
        serde_json::to_string(&runtime.view_tree().unwrap())
            .unwrap()
            .contains("Cancelled")
    );

    let timed_out =
        manager.spawn_with_timeout("Slow project load", Duration::from_millis(1), |_| {
            thread::sleep(Duration::from_millis(10));
            Ok(())
        });
    runtime
        .bind_task_status("status", Some("progress"), timed_out.id())
        .unwrap();
    thread::sleep(Duration::from_millis(5));
    assert_eq!(
        timed_out.snapshot().status,
        crate::task::TaskStatus::TimedOut
    );
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: timed_out.id().get(),
        },
    );
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("timeout".into()))
    );
    assert!(
        serde_json::to_string(&runtime.view_tree().unwrap())
            .unwrap()
            .contains("Timed out")
    );
}

#[test]
fn task_search_example_compiles_and_starts_from_its_content_branch() {
    let runtime = compile(
        "task_search.ame",
        include_str!("../../../examples/task_search.ame"),
    )
    .expect("the host-task example compiles");
    runtime.view_tree().expect("initial search view builds");
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("content".into()))
    );
}

#[test]
fn typed_task_results_update_ame_bindings_and_report_conversion_errors() {
    let source = r#"
app TaskResultDemo {
  window { title: "Task result" size: 640, 480 min_size: 320, 240 }
  bind status: String = "loading";
  bind result: String = "";
  bind error: String = "";
  view {
    VStack(spacing: 8) {
      Async(status) {
        loading: Text("Loading")
        error: Text(error)
        cancelled: Text("Cancelled")
        timeout: Text("Timed out")
        content: Text(result)
      }
    }
  }
}

"#;
    let mut runtime = compile("task_result.ame", source).unwrap();
    let manager = crate::task::TaskManager::with_max_concurrency(1);
    crate::app::App::on_task_manager_ready(&mut runtime, manager.clone());
    let task = manager.spawn("Load title", |_| Ok("Loaded from task".to_owned()));
    let task_id = task.id();
    runtime
        .bind_task_result("status", "result", None, Some("error"), task, Value::String)
        .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let snapshot = loop {
        if let Some(snapshot) = manager.snapshot_by_id(task_id.get())
            && snapshot.status.is_finished()
        {
            break snapshot;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "successful task did not finish before the test deadline"
        );
        thread::yield_now();
    };
    assert!(matches!(
        snapshot.status,
        crate::task::TaskStatus::Completed
    ));
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: task_id.get(),
        },
    );
    assert_eq!(
        runtime.state("result"),
        Some(&Value::String("Loaded from task".into()))
    );
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("content".into()))
    );

    let broken = manager.spawn("Return wrong type", |_| Ok(42_i64));
    let broken_id = broken.id();
    runtime
        .bind_task_result("status", "result", None, Some("error"), broken, Value::Int)
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while manager
        .snapshot_by_id(broken_id.get())
        .is_none_or(|snapshot| !snapshot.status.is_finished())
        && std::time::Instant::now() < deadline
    {
        thread::yield_now();
    }
    let snapshot = manager.snapshot_by_id(broken_id.get()).unwrap();
    while runtime.state("status") != Some(&Value::String("error".into()))
        && std::time::Instant::now() < deadline
    {
        crate::app::App::on_event(
            &mut runtime,
            &crate::event::AmeEvent::TaskUpdated {
                task_id: snapshot.id.get(),
            },
        );
        manager.acknowledge(broken_id);
        thread::yield_now();
    }
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("error".into()))
    );
    assert!(
        matches!(runtime.state("error"), Some(Value::String(message)) if message.contains("expects String"))
    );

    let panicking = manager.spawn("Panic during conversion", |_| Ok("value".to_owned()));
    let panicking_id = panicking.id();
    runtime
        .bind_task_result(
            "status",
            "result",
            None,
            Some("error"),
            panicking,
            |_| -> Value { panic!("converter failure") },
        )
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while manager
        .snapshot_by_id(panicking_id.get())
        .is_none_or(|snapshot| !snapshot.status.is_finished())
        && std::time::Instant::now() < deadline
    {
        thread::yield_now();
    }
    while runtime.state("status") != Some(&Value::String("error".into()))
        && std::time::Instant::now() < deadline
    {
        crate::app::App::on_event(
            &mut runtime,
            &crate::event::AmeEvent::TaskUpdated {
                task_id: panicking_id.get(),
            },
        );
        manager.acknowledge(panicking_id);
        thread::yield_now();
    }
    assert!(
        matches!(runtime.state("error"), Some(Value::String(message)) if message == "Task panicked")
    );

    let consumed = manager.spawn("Result consumed elsewhere", |_| {
        Ok("already read".to_owned())
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !consumed.snapshot().status.is_finished() && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(consumed.take_result(), Some(Ok("already read".to_owned())));
    runtime
        .bind_task_result(
            "status",
            "result",
            None,
            Some("error"),
            consumed,
            Value::String,
        )
        .unwrap();
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("error".into()))
    );
    assert!(
        matches!(runtime.state("error"), Some(Value::String(message)) if message.contains("unavailable"))
    );
}

#[test]
fn completed_task_result_is_applied_when_binding_is_attached_late() {
    let source = r#"
app LateTaskBinding {
  window { title: "Late task binding" size: 480, 320 min_size: 320, 240 }
  bind status: String = "loading";
  bind result: String = "";
  view { Text(result) }
}
"#;
    let mut runtime = compile("late_task_binding.ame", source).unwrap();
    let manager = crate::task::TaskManager::with_max_concurrency(1);
    crate::app::App::on_task_manager_ready(&mut runtime, manager.clone());
    let task = manager.spawn("Finish before binding", |_| {
        Ok("already complete".to_owned())
    });

    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let snapshot = loop {
        let snapshot = task.snapshot();
        if snapshot.status.is_finished() {
            break snapshot;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "task did not finish before result binding was attached"
        );
        thread::yield_now();
    };
    assert!(matches!(
        snapshot.status,
        crate::task::TaskStatus::Completed
    ));

    runtime
        .bind_task_result("status", "result", None, None, task, Value::String)
        .expect("completed task should remain bindable until its result is consumed");

    assert_eq!(
        runtime.state("result"),
        Some(&Value::String("already complete".to_owned()))
    );
    assert_eq!(
        runtime.state("status"),
        Some(&Value::String("content".to_owned()))
    );
}
