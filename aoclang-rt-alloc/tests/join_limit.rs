use aoclang_rt_alloc::{seq::join_any, set_max_single_alloc_bytes};

#[test]
fn join_respects_capacity_limit() {
    set_max_single_alloc_bytes(100);
    let joined = join_any(&["a".repeat(80), "b".repeat(10)], "");
    assert_eq!(joined.len(), 90);
    assert!(joined.capacity() <= 100);
    assert!(std::panic::catch_unwind(|| join_any(&["a".repeat(80), "b".repeat(20)], ",")).is_err());
}
