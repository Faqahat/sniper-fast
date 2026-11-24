//! TEST ONLY: returns success whatever it is given (the SVM tests put it where the pump buy sits in a try). Never deployed.
#![cfg_attr(target_os = "solana", no_std)]
#[cfg(target_os = "solana")]
mod entry {
    #[panic_handler]
    fn on_panic(_: &core::panic::PanicInfo) -> ! { unsafe { solana_define_syscall::definitions::abort() } }
    /// # Safety
    /// the loader's entrypoint
    #[no_mangle]
    pub unsafe extern "C" fn entrypoint(_input: *mut u8) -> u64 { 0 }
}
