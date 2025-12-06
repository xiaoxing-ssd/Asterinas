// SPDX-License-Identifier: MPL-2.0

//! Virtual memory (VM).
//!
//! There are two primary VM abstractions:
//!  * Virtual Memory Address Regions (VMARs) a type of capability that manages
//!    user address spaces.
//!  * Virtual Memory Objects (VMOs) are are a type of capability that
//!    represents a set of memory pages.
//!
//! The concepts of VMARs and VMOs are originally introduced by
//! [Zircon](https://fuchsia.dev/fuchsia-src/reference/kernel_objects/vm_object).
//! As capabilities, the two abstractions are aligned with our goal
//! of everything-is-a-capability, although their specifications and
//! implementations in C/C++ cannot apply directly to Asterinas.
//! In Asterinas, VMARs and VMOs, as well as other capabilities, are implemented
//! as zero-cost capabilities.

use osdk_frame_allocator::FrameAllocator;
use osdk_heap_allocator::{type_from_layout, HeapAllocator};

pub mod page_fault_handler;
pub mod perms;
pub mod util;
pub mod vmar;
pub mod vmo;
pub mod hugepage;
pub use hugepage::{HUGEPAGE_SIZE, allocate_hugepage, free_hugepage, get_hugepage_pool_info,init_hugepage_pool};


#[ostd::global_frame_allocator]
static FRAME_ALLOCATOR: FrameAllocator = FrameAllocator;

#[ostd::global_heap_allocator]
static HEAP_ALLOCATOR: HeapAllocator = HeapAllocator;

#[ostd::global_heap_allocator_slot_map]
const fn slot_type_from_layout(layout: core::alloc::Layout) -> Option<ostd::mm::heap::SlotInfo> {
    type_from_layout(layout)
}

/// Total physical memory in the entire system in bytes.
pub fn mem_total() -> usize {
    use ostd::boot::{boot_info, memory_region::MemoryRegionType};

    let regions = &boot_info().memory_regions;
    let total = regions
        .iter()
        .filter(|region| region.typ() == MemoryRegionType::Usable)
        .map(|region| region.len())
        .sum::<usize>();

    total
}

/// 初始化大页内存子系统
pub fn init_hugepage_subsystem() {
    #[cfg(target_arch = "x86_64")]
    {
        // [修正] 去掉 x86，直接用 crate::arch::memory
        // 因为 lib.rs 里已经把 arch 映射到了具体的 x86 文件夹
        if let Err(e) = crate::arch::memory::init_hugepage_pool() {
            log::warn!("Failed to initialize hugepage pool: {}", e);
        } else {
            if let Some(info) = get_hugepage_pool_info() {
                log::info!(
                    "Hugepage pool ready: {} free pages ({}MB each)",
                    info.free_pages,
                    info.page_size / 1024 / 1024
                );
            }
        }
    }
}

// [修正] 确保这里只有一份定义，并且使用了 debug_assertions
#[cfg(any(test, debug_assertions))]
pub mod hugepage_test;

#[cfg(any(test, debug_assertions))]
pub use hugepage_test::*;
