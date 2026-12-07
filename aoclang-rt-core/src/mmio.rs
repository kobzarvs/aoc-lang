//! Типобезопасный доступ к отображаемым в память регистрам (MMIO) в `#![no_std]`.

use core::marker::PhantomData;
use core::ptr::{read_volatile, write_volatile};
pub use core::sync::atomic::{Ordering, compiler_fence};

/// Барьер памяти для синхронизации MMIO и DMA-дескрипторов.
#[inline]
pub fn fence(order: Ordering) {
    core::sync::atomic::fence(order);
}

/// Вход в изолированный контекст FPU ядра (маркер/барьер для хоста; в ядре — `kernel_fpu_begin`).
#[inline]
pub fn kernel_fpu_begin() {
    compiler_fence(Ordering::SeqCst);
}

/// Выход из изолированного контекста FPU ядра (`kernel_fpu_end`).
#[inline]
pub fn kernel_fpu_end() {
    compiler_fence(Ordering::SeqCst);
}

pub struct ReadOnly;
pub struct WriteOnly;
pub struct ReadWrite;

pub trait Readable {}
pub trait Writable {}

impl Readable for ReadOnly {}
impl Readable for ReadWrite {}
impl Writable for WriteOnly {}
impl Writable for ReadWrite {}

/// Обёртка над MMIO-регистром размером `T` (4A-drv).
#[repr(transparent)]
pub struct MmioReg<T, Mode = ReadWrite> {
    addr: *mut T,
    _mode: PhantomData<Mode>,
}

impl<T, Mode> MmioReg<T, Mode> {
    /// Создаёт обёртку над физическим/виртуальным адресом регистра.
    ///
    /// # Safety
    /// Адрес обязан указывать на корректно выровненный MMIO-регистр на весь срок жизни объекта.
    pub const unsafe fn from_raw(addr: *mut T) -> Self {
        Self {
            addr,
            _mode: PhantomData,
        }
    }

    /// Создаёт обёртку из числового адреса регистра.
    ///
    /// # Safety
    /// Адрес обязан указывать на корректно выровненный MMIO-регистр.
    pub const unsafe fn from_addr(addr: usize) -> Self {
        Self {
            addr: addr as *mut T,
            _mode: PhantomData,
        }
    }

    pub const fn as_ptr(&self) -> *mut T {
        self.addr
    }
}

impl<T: Copy, Mode: Readable> MmioReg<T, Mode> {
    /// Читает значение регистра через `core::ptr::read_volatile`.
    ///
    /// # Safety
    /// Вызывающий код гарантирует корректность чтения MMIO-регистра в текущем контексте.
    #[inline]
    pub unsafe fn read(&self) -> T {
        unsafe { read_volatile(self.addr) }
    }
}

impl<T: Copy, Mode: Writable> MmioReg<T, Mode> {
    /// Записывает значение в регистр через `core::ptr::write_volatile`.
    ///
    /// # Safety
    /// Вызывающий код гарантирует корректность записи MMIO-регистра в текущем контексте.
    #[inline]
    pub unsafe fn write(&self, value: T) {
        unsafe { write_volatile(self.addr, value) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mmio_reg_volatile_read_write_and_fence() {
        let mut backing: u32 = 0x1234_5678;
        let ptr = &raw mut backing;

        let ro: MmioReg<u32, ReadOnly> = unsafe { MmioReg::from_raw(ptr) };
        let wo: MmioReg<u32, WriteOnly> = unsafe { MmioReg::from_raw(ptr) };
        let rw: MmioReg<u32, ReadWrite> = unsafe { MmioReg::from_raw(ptr) };

        assert_eq!(unsafe { ro.read() }, 0x1234_5678);
        fence(Ordering::Acquire);
        unsafe { wo.write(0xDEAD_BEEF) };
        fence(Ordering::Release);
        assert_eq!(unsafe { rw.read() }, 0xDEAD_BEEF);
        unsafe { rw.write(0xCAFE_BABE) };
        fence(Ordering::SeqCst);
        assert_eq!(unsafe { ro.read() }, 0xCAFE_BABE);
    }
}
