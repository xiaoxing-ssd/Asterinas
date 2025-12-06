/// x86 架构特定的内存初始化
// [关键修改] 使用 crate::vm::hugepage 里的定义
use crate::vm::hugepage::{self, PhysAddr, HUGEPAGE_SIZE};

/// 大页内存区域预留大小 (64MB)
pub const HUGEPAGE_MEMORY_SIZE: usize = 64 * 1024 * 1024;

/// 初始化大页内存池
pub fn init_hugepage_pool() -> Result<(), &'static str> {
    let base_addr = 0x2000_0000; 
    let size = HUGEPAGE_MEMORY_SIZE;
    
    if base_addr % HUGEPAGE_SIZE != 0 {
        return Err("Base address is not aligned to hugepage size");
    }

    log::info!(
        "Initializing x86 hugepage pool at {:#x} (size: {}MB, pages: {})",
        base_addr,
        size / 1024 / 1024,
        size / HUGEPAGE_SIZE
    );
    
    // 使用我们自己定义的 PhysAddr::new
    hugepage::init_hugepage_pool(PhysAddr::new(base_addr), size)
}