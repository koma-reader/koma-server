#![allow(unsafe_code)]

use libmimalloc_sys::{mi_collect, mi_option_set_default, mi_option_t};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const _: () = assert!(libmimalloc_sys::_mi_option_last == 47);
const MI_OPTION_PURGE_DELAY: mi_option_t = 15;
#[cfg(target_os = "linux")]
const MI_OPTION_ALLOW_THP: mi_option_t = 43;

pub fn configure() {
    // SAFETY: The indices match libmimalloc-sys 0.1.49 v3/include/mimalloc.h. No worker threads exist yet.
    unsafe {
        mi_option_set_default(MI_OPTION_PURGE_DELAY, 200);
        #[cfg(target_os = "linux")]
        {
            mi_option_set_default(MI_OPTION_ALLOW_THP, 0);
            if !libmimalloc_sys::mi_option_is_enabled(MI_OPTION_ALLOW_THP) {
                // SAFETY: PR_SET_THP_DISABLE takes an unsigned long flag and three unused zero arguments.
                let zero: libc::c_ulong = 0;
                libc::prctl(
                    libc::PR_SET_THP_DISABLE,
                    libc::c_ulong::from(1_u8),
                    zero,
                    zero,
                    zero,
                );
            }
        }
    }
}

pub fn collect() {
    // SAFETY: mi_collect takes no pointers and operates on the calling thread's heap and shared arenas.
    unsafe { mi_collect(true) }
}
