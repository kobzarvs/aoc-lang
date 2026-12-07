use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

#[test]
fn runtime_sync_func_reentrant_local_func_and_panic_sink() {
    // 1. SyncFunc1 передаётся в std::thread::spawn (Send + Sync)
    let sf = aoclang::rt::SyncFunc1::new(|x: &i64| *x * 3);
    let handle = std::thread::spawn(move || sf.call(&14));
    assert_eq!(handle.join().unwrap(), 42);

    // 2. Reentrant LocalFunc1 (read-only capture, без RefCell) рекурсивно работает без паники
    type FactSlot = Rc<RefCell<Option<aoclang::rt::LocalFunc1<'static, i64, i64>>>>;
    let slot: FactSlot = Rc::new(RefCell::new(None));
    let weak: Weak<RefCell<Option<aoclang::rt::LocalFunc1<'static, i64, i64>>>> =
        Rc::downgrade(&slot);
    let f = aoclang::rt::LocalFunc1::new(move |n: &i64| -> i64 {
        if *n <= 1 {
            1
        } else {
            let inner = weak.upgrade().unwrap();
            let func = inner.borrow().as_ref().unwrap().clone();
            *n * func.call(&(*n - 1))
        }
    });
    *slot.borrow_mut() = Some(f.clone());
    assert_eq!(f.call(&5), 120);

    // 3. RuntimeSink + RuntimePolicy::Panic перехватываются без abort процесса
    let sink = Arc::new(aoclang_rt_std::BufferSink::new());
    let caught = aoclang_rt_std::with_runtime_sink(sink.clone(), || {
        aoclang_rt_std::print(&[&"hello-sink"]);
        aoclang_rt_std::emit_stderr("err-sink\n");
        std::panic::catch_unwind(|| {
            aoclang_rt_std::fail_with_policy(
                aoclang_rt_core::RuntimePolicy::Panic,
                aoclang_rt_core::RuntimeErrorKind::Overflow,
                17,
                "m2-test",
                "overflow",
            );
        })
    });
    let payload = caught.expect_err("RuntimePolicy::Panic должен раскручивать стек");
    let msg = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .unwrap_or("");
    assert!(
        msg.contains("строка 17, Overflow): overflow"),
        "неожиданное сообщение паники: {msg}"
    );
    assert_eq!(sink.stdout_text(), "hello-sink\n");
    assert_eq!(sink.stderr_text(), "err-sink\n");
}
