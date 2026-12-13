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

#[test]
fn alloc_limit_guards_apply_to_windows_join_bits_and_comb() {
    struct LimitReset(u64);
    impl Drop for LimitReset {
        fn drop(&mut self) {
            aoclang::rt::set_max_single_alloc_bytes(self.0);
        }
    }

    let _reset = LimitReset(aoclang::rt::MAX_NATIVE_ALLOC_BYTES as u64);
    aoclang::rt::set_max_single_alloc_bytes(128);
    assert_eq!(aoclang::rt::max_single_alloc_bytes(), 128);

    // #114: try_windows, join_chars_policy, join_any_policy respect max_single_alloc_bytes
    assert!(aoclang::seq::try_windows(&[1i64; 100], 50).is_err());
    let chars = vec!['a'; 300];
    let join_c = std::panic::catch_unwind(|| {
        aoclang::seq::join_chars_policy(&chars, "-", 10, aoclang::rt::RuntimePolicy::Panic)
    });
    assert!(join_c.is_err());

    let nums = vec![100i64; 100];
    let join_a = std::panic::catch_unwind(|| {
        aoclang::seq::join_any_policy(&nums, ",", 11, aoclang::rt::RuntimePolicy::Panic)
    });
    assert!(join_a.is_err());
}

#[test]
fn bits_and_comb_enforce_max_single_alloc_bytes_via_exit101() {
    const CHILD_ENV: &str = "AOC_TEST_ALLOC_LIMIT_CHILD";
    if let Ok(mode) = std::env::var(CHILD_ENV) {
        aoclang::rt::set_max_single_alloc_bytes(128);
        match mode.as_str() {
            "bits_at" => {
                // 32 установленных бита * 8 байт = 256 байт > 128
                let b = aoclang::Bits::from_slice(&(0..32).collect::<Vec<_>>(), 1);
                let _ = b.bits_at(44);
            }
            "bits_invert" => {
                let b = aoclang::Bits::ZERO;
                let _ = b.invert(20_000, 45);
            }
            "subsets" => {
                let _ = aoclang::comb::subsets(&[1i64, 2, 3, 4], 46);
            }
            "all_pairs" => {
                let _ = aoclang::comb::all_pairs_at(&[1i64, 2, 3, 4, 5], 47);
            }
            _ => unreachable!(),
        }
        std::process::exit(0);
    }

    for (mode, line) in [
        ("bits_at", "44"),
        ("bits_invert", "45"),
        ("subsets", "46"),
        ("all_pairs", "47"),
    ] {
        let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args([
                "--exact",
                "bits_and_comb_enforce_max_single_alloc_bytes_via_exit101",
            ])
            .env(CHILD_ENV, mode)
            .output()
            .expect("spawn child test");
        assert_eq!(output.status.code(), Some(101), "mode={mode}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("строка {line}")) && stderr.contains("превышен лимит памяти"),
            "mode={mode}: {stderr}"
        );
    }
}
