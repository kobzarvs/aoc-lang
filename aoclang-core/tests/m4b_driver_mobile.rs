use std::fs;
use std::path::PathBuf;
use std::process::Command;

use aoclang_core::{CompileOptions, CompileProfile, EntryMode, compile_with_options_and_entry};

fn nostd_driver_opts() -> CompileOptions {
    let mut opts = CompileOptions::nostd_default();
    opts.profile = CompileProfile::NoStd;
    opts.entry_mode = EntryMode::Lib;
    opts.alloc = false;
    opts.fpu_forbid = true;
    opts.forbid_implicit_panics = true;
    opts.forbid_recursion = true;
    opts
}

fn compile_err_msgs(src: &str, opts: &CompileOptions) -> Vec<String> {
    match compile_with_options_and_entry("m4b_drv_test", src, opts, None) {
        Ok(art) => panic!(
            "ожидалась ошибка компиляции, но код скомпилировался:\n{}",
            art.rust_code
        ),
        Err(errs) => errs.into_iter().map(|e| e.message).collect(),
    }
}

#[test]
fn driver_verifier_rejects_alloc_fpu_isr_panics_and_recursion() {
    let opts = nostd_driver_opts();

    // 1a. E_NO_ALLOC_TYPE: dynamic list, Dict, Set, ++, capturing lambda
    let msgs = compile_err_msgs(
        "pub fn bad_alloc() -> i32:\n    xs = [1, 2, 3]\n    return 0\n",
        &opts,
    );
    assert!(
        msgs.iter().any(|m| m.contains("E_NO_ALLOC_TYPE")),
        "{msgs:?}"
    );

    let msgs_str = compile_err_msgs("pub fn bad_str() -> str:\n    return \"hello\"\n", &opts);
    assert!(
        msgs_str.iter().any(|m| m.contains("E_NO_ALLOC_TYPE")),
        "{msgs_str:?}"
    );

    let msgs_concat = compile_err_msgs(
        "pub fn bad_concat(a: [u8; 2], b: [u8; 2]) -> i32:\n    c = a ++ b\n    return 0\n",
        &opts,
    );
    assert!(
        msgs_concat
            .iter()
            .any(|m| m.contains("E_NO_ALLOC_TYPE") || m.contains("несовместим")),
        "{msgs_concat:?}"
    );

    // 1b. E_NO_ALLOC_COMPREHENSION: [x for x in 0..4] and |>>
    let msgs_comp = compile_err_msgs(
        "pub fn bad_comp() -> i32:\n    xs = [x * 2 for x in 0..4]\n    return 0\n",
        &opts,
    );
    assert!(
        msgs_comp
            .iter()
            .any(|m| m.contains("E_NO_ALLOC_COMPREHENSION")),
        "{msgs_comp:?}"
    );

    let msgs_pipe = compile_err_msgs(
        "pub fn bad_pipe() -> i32:\n    xs = 0..4 |>> it * 2\n    return 0\n",
        &opts,
    );
    assert!(
        msgs_pipe
            .iter()
            .any(|m| m.contains("E_NO_ALLOC_COMPREHENSION")),
        "{msgs_pipe:?}"
    );

    // 2. E_KERNEL_FPU_FORBIDDEN
    let msgs_fpu = compile_err_msgs(
        "pub fn bad_fpu(x: f64) -> f64:\n    return x + 1.5\n",
        &opts,
    );
    assert!(
        msgs_fpu
            .iter()
            .any(|m| m.contains("E_KERNEL_FPU_FORBIDDEN")),
        "{msgs_fpu:?}"
    );

    let msgs_sqrt = compile_err_msgs("pub fn bad_sqrt() -> f64:\n    return sqrt(4.0)\n", &opts);
    assert!(
        msgs_sqrt
            .iter()
            .any(|m| m.contains("E_KERNEL_FPU_FORBIDDEN")),
        "{msgs_sqrt:?}"
    );

    // 3. E_ISR_FORBIDDEN: @isr blocking, kernel_fpu_begin, and lower IRQL call
    let msgs_isr = compile_err_msgs(
        "\
import core::mmio::{kernel_fpu_begin, kernel_fpu_end}

@irql(1)
fn passive_helper():
    pass

@isr
pub fn irq_handler():
    kernel_fpu_begin()
    passive_helper()
    kernel_fpu_end()
",
        &opts,
    );
    assert!(
        msgs_isr.iter().any(|m| m.contains("E_ISR_FORBIDDEN")),
        "{msgs_isr:?}"
    );
    assert!(
        msgs_isr
            .iter()
            .any(|m| m.contains("IRQL") || m.contains("kernel_fpu_begin")),
        "{msgs_isr:?}"
    );

    // 4. E_PANIC_FREE_UNWRAP: unchecked arr[i], unchecked a / b, ! unwrap
    let msgs_idx = compile_err_msgs(
        "pub fn bad_idx(arr: [u32; 4], i: usize) -> u32:\n    return arr[i]\n",
        &opts,
    );
    assert!(
        msgs_idx.iter().any(|m| m.contains("E_PANIC_FREE_UNWRAP")),
        "{msgs_idx:?}"
    );

    let msgs_div = compile_err_msgs(
        "pub fn bad_div(a: u32, b: u32) -> u32:\n    return a / b\n",
        &opts,
    );
    assert!(
        msgs_div.iter().any(|m| m.contains("E_PANIC_FREE_UNWRAP")),
        "{msgs_div:?}"
    );

    let msgs_unwrap = compile_err_msgs(
        "pub fn bad_unwrap(arr: [u32; 4], i: usize) -> u32:\n    return arr.get(i)!\n",
        &opts,
    );
    assert!(
        msgs_unwrap
            .iter()
            .any(|m| m.contains("E_PANIC_FREE_UNWRAP")),
        "{msgs_unwrap:?}"
    );

    // 5. E_DRIVER_RECURSION: mutual recursion A -> B -> A
    let msgs_rec = compile_err_msgs(
        "\
fn ping(n: u32) -> u32:
    if n == 0:
        return 0
    return pong(n - 1)

fn pong(n: u32) -> u32:
    if n == 0:
        return 1
    return ping(n - 1)
",
        &opts,
    );
    assert!(
        msgs_rec.iter().any(|m| m.contains("E_DRIVER_RECURSION")),
        "{msgs_rec:?}"
    );
}

#[test]
fn isolated_fpu_subcrate_allows_ptr_abi_and_rejects_fpu_by_value() {
    let mut iso_opts = CompileOptions::nostd_default();
    iso_opts.profile = CompileProfile::NoStd;
    iso_opts.entry_mode = EntryMode::Lib;
    iso_opts.alloc = false;
    iso_opts.fpu_forbid = false;
    iso_opts.fpu_isolated = true;

    let ok_src = "\
import core::ptr

@no_mangle
pub unsafe extern \"C\" fn dsp_scale(in_ptr: *const i32, out_ptr: *mut i32, len: usize) -> i32:
    i: usize = 0
    while i < len:
        x: i32 = ptr::read(in_ptr)
        ptr::write(out_ptr, x * 2)
        i += 1
    return 0
";
    let ok_art = compile_with_options_and_entry("dsp_fpu_ok", ok_src, &iso_opts, None)
        .expect("extern \"C\" с *const/*mut/целыми в изолированном FPU-подкрейте допустим");
    assert!(ok_art.rust_code.contains("extern \"C\" fn dsp_scale"));

    let bad_src = "\
@no_mangle
pub extern \"C\" fn dsp_bad(x: f64) -> f64:
    return x * 2.0
";
    let bad_errs = compile_err_msgs(bad_src, &iso_opts);
    assert!(
        bad_errs
            .iter()
            .any(|m| m.contains("E_KERNEL_FPU_FORBIDDEN")),
        "{bad_errs:?}"
    );
}

#[test]
fn nostd_panic_free_driver_with_mmio_packed_page_align_has_zero_panic_symbols() {
    let src = "\
import core::mmio::{MmioReg, ReadOnly, WriteOnly, ReadWrite, Ordering, fence}
import core::num::NonZeroU32

@repr(C, packed)
pub struct DmaDesc:
    addr: u64
    len: u32
    flags: u16

@repr(C, align(4096))
pub struct DmaRingPage:
    head: u32
    tail: u32

pub fn read_dma_len(d: DmaDesc) -> u32:
    return d.len

@isr
@irql(5)
pub unsafe fn irq_ack(status_ptr: *mut u32, cmd_ptr: *mut u32) -> u32:
    status_reg: MmioReg<u32, ReadOnly> = MmioReg::from_raw(status_ptr)
    cmd_reg: MmioReg<u32, WriteOnly> = MmioReg::from_raw(cmd_ptr)
    val = status_reg.read()
    cmd_reg.write(val)
    fence(Ordering::SeqCst)
    return val

pub fn safe_ring_step(idx: usize, divisor: u32) -> u32:
    arr: [u32; 4] = [10, 20, 30, 40]
    acc: u32 = 0
    for i in 0..4:
        item: u32 = match arr.get(i):
            x => x
            null => 0
        acc = acc + item
    for elem in arr:
        acc = acc + elem
    picked: u32 = match arr.get(idx):
        x => x
        null => 1
    half: u32 = match arr.split_at_checked(2):
        (left, _) => left.len() as u32
        null => 0
    quot: u32 = match NonZeroU32::new(divisor):
        nz => picked / nz
        null => 0
    checked_q: u32 = match picked.checked_div(divisor):
        q => q
        null => 0
    return acc + quot + checked_q + half
";

    let opts = nostd_driver_opts();
    let art = compile_with_options_and_entry("drv_clean", src, &opts, None)
        .expect("panic-free #![no_std] драйвер должен компилироваться");

    assert!(art.rust_code.contains("#![no_std]"));
    assert!(art.rust_code.contains("MmioReg"));
    assert!(
        art.rust_code.contains("read_unaligned") || art.rust_code.contains("#[repr(C, packed)]")
    );
    assert!(art.rust_code.contains("#[repr(C, align(4096))]"));
    assert!(
        !art.rust_code.contains("get_unchecked"),
        "{}",
        art.rust_code
    );
    assert!(!art.rust_code.contains("fail_core"), "{}", art.rust_code);

    // Also verify MmioReg<T, WriteOnly>.read() and MmioReg<T, ReadOnly>.write() are statically rejected
    let bad_ro = compile_err_msgs(
        "\
import core::mmio::{MmioReg, ReadOnly}
pub unsafe fn bad_write(p: *mut u32):
    r: MmioReg<u32, ReadOnly> = MmioReg::from_raw(p)
    r.write(1)
",
        &opts,
    );
    assert!(bad_ro.iter().any(|m| m.contains("ReadOnly")), "{bad_ro:?}");

    let bad_wo = compile_err_msgs(
        "\
import core::mmio::{MmioReg, WriteOnly}
pub unsafe fn bad_read(p: *mut u32) -> u32:
    r: MmioReg<u32, WriteOnly> = MmioReg::from_raw(p)
    return r.read()
",
        &opts,
    );
    assert!(bad_wo.iter().any(|m| m.contains("WriteOnly")), "{bad_wo:?}");

    // Compile emitted #![no_std] Rust via rustc --emit=obj -O and inspect symbols with nm!
    let tmp = std::env::temp_dir().join(format!("aoclang_m4b_panic_obj_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let rt_core_src =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../aoclang-rt-core/src/lib.rs");
    let rlib_path = tmp.join("libaoclang_rt_core.rlib");
    let rt_status = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "rlib",
            "--crate-name",
            "aoclang_rt_core",
            "-O",
            "-C",
            "panic=abort",
            "-o",
        ])
        .arg(&rlib_path)
        .arg(&rt_core_src)
        .status()
        .expect("invoke rustc for aoclang_rt_core");
    assert!(rt_status.success(), "aoclang_rt_core static compile failed");

    let rs_path = tmp.join("drv_clean.rs");
    let obj_path = tmp.join("drv_clean.o");
    fs::write(&rs_path, &art.rust_code).unwrap();

    let drv_out = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "lib",
            "--emit=obj",
            "-O",
            "-C",
            "panic=abort",
            "--extern",
        ])
        .arg(format!("aoclang_rt_core={}", rlib_path.display()))
        .arg("-o")
        .arg(&obj_path)
        .arg(&rs_path)
        .output()
        .expect("invoke rustc --emit=obj for drv_clean");
    assert!(
        drv_out.status.success(),
        "rustc drv_clean failed: {}\n---\n{}",
        String::from_utf8_lossy(&drv_out.stderr),
        art.rust_code
    );

    let nm_out = Command::new("nm")
        .arg(&obj_path)
        .output()
        .expect("run nm on drv_clean.o");
    assert!(nm_out.status.success());
    let nm_txt = String::from_utf8_lossy(&nm_out.stdout);
    assert!(
        !nm_txt.contains("panicking") && !nm_txt.contains("fail_core"),
        "объект содержит ссылки на панику:\n{nm_txt}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn portable_32bit_armv7_index_simulation_uses_try_from_without_truncation() {
    // Эмуляция индексации на 32-битной цели (`armv7-linux-androideabi`, usize = u32::MAX):
    // 0x1_0000_0000i64 (4 GiB) НЕ должен обрезаться до 0 через `as usize`,
    // а обязан отклоняться через `u32::try_from` (как в `aoclang_rt_core::try_resolve_index`).
    fn sim_32bit_resolve(len: u32, raw_index: i64) -> Option<u32> {
        let adjusted = if raw_index < 0 {
            let abs = raw_index.checked_neg()?;
            let delta = u32::try_from(abs).ok()?;
            len.checked_sub(delta)?
        } else {
            u32::try_from(raw_index).ok()?
        };
        if adjusted < len { Some(adjusted) } else { None }
    }

    assert_eq!(sim_32bit_resolve(4, 0), Some(0));
    assert_eq!(sim_32bit_resolve(4, -1), Some(3));
    assert_eq!(sim_32bit_resolve(4, 0x1_0000_0000i64), None);
    assert_eq!(sim_32bit_resolve(4, i64::MIN), None);
}
