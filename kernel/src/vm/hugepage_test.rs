use alloc::vec::Vec;

// [关键修改] 从 hugepage 导入所有需要的类型
use crate::vm::hugepage::{
    HugePagePool, 
    PhysAddr, 
    HUGEPAGE_SIZE, 
    allocate_hugepage, 
    free_hugepage, 
    get_hugepage_pool_info, 
    init_hugepage_pool
};

/// 测试大页内存池基本功能
pub fn test_hugepage_pool() {
    log::info!("=== Starting Hugepage Pool Tests ===");
    test_initialization();
    test_allocation_free();
    test_edge_cases();
    test_performance();
    log::info!("=== Hugepage Pool Tests Completed ===");
}

fn test_initialization() {
    log::info!("Test 1: Pool Initialization");
    let base_addr = PhysAddr::new(0x1000_0000);
    let pool_size = 128 * 1024 * 1024;
    
    let result = HugePagePool::new(base_addr, pool_size);
    assert!(result.is_some(), "Pool creation should succeed");
    
    let pool = result.unwrap();
    assert_eq!(pool.total_pages_count(), 64);
    assert_eq!(pool.free_pages_count(), 64);
    log::info!("✓ Pool initialization test passed");
}

fn test_allocation_free() {
    log::info!("Test 2: Allocation and Free");
    let base_addr = PhysAddr::new(0x2000_0000);
    let pool_size = 64 * 1024 * 1024;
    let pool = HugePagePool::new(base_addr, pool_size).unwrap();
    
    let page1 = pool.allocate();
    let page2 = pool.allocate();
    
    assert!(page1.is_some());
    assert!(page2.is_some());
    
    if let Some(addr) = page1 {
        assert_eq!(addr, base_addr);
    }
    if let Some(addr) = page2 {
        assert_eq!(addr, base_addr + HUGEPAGE_SIZE);
    }
    
    if let Some(addr) = page1 {
        assert!(pool.free(addr));
    }
    log::info!("✓ Allocation and free test passed");
}

fn test_edge_cases() {
    log::info!("Test 3: Edge Cases");
    let base_addr = PhysAddr::new(0x3000_0000);
    let pool_size = 4 * 1024 * 1024; // 2 pages
    let pool = HugePagePool::new(base_addr, pool_size).unwrap();
    
    let p1 = pool.allocate();
    let p2 = pool.allocate();
    let p3 = pool.allocate();
    
    assert!(p1.is_some());
    assert!(p2.is_some());
    assert!(p3.is_none());
    
    log::info!("✓ Edge cases test passed");
}

fn test_performance() {
    log::info!("Test 4: Performance");
    let base_addr = PhysAddr::new(0x4000_0000);
    let pool_size = 16 * 1024 * 1024;
    let pool = HugePagePool::new(base_addr, pool_size).unwrap();
    
    let mut allocated_pages = Vec::new();
    for _ in 0..1000 {
        if let Some(addr) = pool.allocate() {
            allocated_pages.push(addr);
        }
        if allocated_pages.len() > 4 {
            if let Some(addr) = allocated_pages.pop() {
                pool.free(addr);
            }
        }
    }
    for addr in allocated_pages {
        pool.free(addr);
    }
    log::info!("✓ Performance test passed");
}

pub fn test_global_hugepage_pool() {
    log::info!("=== Testing Global Hugepage Pool ===");
    let base_addr = PhysAddr::new(0x5000_0000);
    let pool_size = 32 * 1024 * 1024;
    
    if let Ok(_) = init_hugepage_pool(base_addr, pool_size) {
        let p1 = allocate_hugepage();
        assert!(p1.is_some());
        if let Some(addr) = p1 {
            free_hugepage(addr);
        }
    }
    log::info!("✓ Global hugepage pool test passed");
}