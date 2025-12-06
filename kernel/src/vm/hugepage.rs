//! 大页内存管理

use core::sync::atomic::{AtomicUsize, Ordering};
use spin::Mutex;
use alloc::vec::Vec;
use alloc::vec;

// =========================================================
// [Bypass 方案] 本地定义 PhysAddr
// =========================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PhysAddr(usize);

impl PhysAddr {
    pub fn new(addr: usize) -> Self {
        Self(addr)
    }
    
    pub fn as_usize(self) -> usize {
        self.0
    }
    
    pub fn is_null(self) -> bool {
        self.0 == 0
    }
}

// 支持加法运算：PhysAddr + usize
impl core::ops::Add<usize> for PhysAddr {
    type Output = Self;
    fn add(self, rhs: usize) -> Self {
        Self(self.0 + rhs)
    }
}

// 支持减法运算：PhysAddr - PhysAddr = usize
impl core::ops::Sub for PhysAddr {
    type Output = usize;
    fn sub(self, rhs: Self) -> usize {
        self.0 - rhs.0
    }
}

impl core::fmt::Display for PhysAddr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "PA:{:#x}", self.0)
    }
}

// =========================================================

pub const PAGE_SIZE: usize = 4096;
pub const HUGEPAGE_SIZE: usize = 2 * 1024 * 1024;
const HUGEPAGE_PTE_FLAGS: usize = 0x80;

/// 大页内存池
pub struct HugePagePool {
    base_phys_addr: PhysAddr,
    end_phys_addr: PhysAddr,
    total_pages: usize,
    free_pages: AtomicUsize,
    bitmap: Mutex<Vec<u64>>,
}

impl HugePagePool {
    pub fn new(base_phys_addr: PhysAddr, size: usize) -> Option<Self> {
        if base_phys_addr.is_null() || size == 0 {
            return None;
        }
        
        // 向上取整对齐
        let aligned_size = (size + HUGEPAGE_SIZE - 1) & !(HUGEPAGE_SIZE - 1);
        let total_pages = aligned_size / HUGEPAGE_SIZE;
        let bitmap_size = (total_pages + 63) / 64;
        
        Some(Self {
            base_phys_addr,
            end_phys_addr: base_phys_addr + aligned_size,
            total_pages,
            free_pages: AtomicUsize::new(total_pages),
            bitmap: Mutex::new(vec![0; bitmap_size]),
        })
    }
    
    pub fn allocate(&self) -> Option<PhysAddr> {
        let mut bitmap = self.bitmap.lock();
        
        for (word_idx, word) in bitmap.iter_mut().enumerate() {
            if *word != u64::MAX {
                for bit_idx in 0..64 {
                    let page_idx = word_idx * 64 + bit_idx;
                    if page_idx >= self.total_pages {
                        break;
                    }
                    
                    let mask = 1u64 << bit_idx;
                    if (*word & mask) == 0 {
                        // 找到空闲位，标记为 1
                        *word |= mask;
                        self.free_pages.fetch_sub(1, Ordering::SeqCst);
                        let phys_addr = self.base_phys_addr + page_idx * HUGEPAGE_SIZE;
                        return Some(phys_addr);
                    }
                }
            }
        }
        None
    }
    
    // [修复] 使用 match 处理 Option，避免使用 ? 操作符
    pub fn free(&self, phys_addr: PhysAddr) -> bool {
        if phys_addr < self.base_phys_addr || phys_addr >= self.end_phys_addr {
            return false;
        }
        
        let page_idx = (phys_addr - self.base_phys_addr) / HUGEPAGE_SIZE;
        if page_idx >= self.total_pages {
            return false;
        }
        
        let word_idx = page_idx / 64;
        let bit_idx = page_idx % 64;
        let mask = 1u64 << bit_idx;
        
        let mut bitmap = self.bitmap.lock();
        
        // 获取位图字
        let word = match bitmap.get_mut(word_idx) {
            Some(w) => w,
            None => return false,
        };

        // 检查是否已分配
        if (*word & mask) == 0 {
            return false;
        }
        
        // 清除位
        *word &= !mask;
        self.free_pages.fetch_add(1, Ordering::SeqCst);
        true
    }

    // [之前缺失的方法] 统计空闲页
    pub fn free_pages_count(&self) -> usize {
        self.free_pages.load(Ordering::Relaxed)
    }

    // [之前缺失的方法] 统计总页数
    pub fn total_pages_count(&self) -> usize {
        self.total_pages
    }

    // [之前缺失的方法] 检查地址包含
    pub fn contains(&self, phys_addr: PhysAddr) -> bool {
        phys_addr >= self.base_phys_addr && phys_addr < self.end_phys_addr
    }

    // [之前缺失的方法] 获取信息结构体
    pub fn info(&self) -> HugePagePoolInfo {
        HugePagePoolInfo {
            base_phys_addr: self.base_phys_addr,
            end_phys_addr: self.end_phys_addr,
            total_pages: self.total_pages,
            free_pages: self.free_pages.load(Ordering::Relaxed),
            page_size: HUGEPAGE_SIZE,
        }
    }
}

/// 大页池信息结构体
#[derive(Debug, Clone, Copy)]
pub struct HugePagePoolInfo {
    pub base_phys_addr: PhysAddr,
    pub end_phys_addr: PhysAddr,
    pub total_pages: usize,
    pub free_pages: usize,
    pub page_size: usize,
}

// 全局静态单例
static HUGE_PAGE_POOL: spin::Once<HugePagePool> = spin::Once::new();

/// 全局初始化
pub fn init_hugepage_pool(base_phys_addr: PhysAddr, size: usize) -> Result<(), &'static str> {
    let pool = HugePagePool::new(base_phys_addr, size)
        .ok_or("Failed to create hugepage pool")?;
    HUGE_PAGE_POOL.call_once(|| pool);
    Ok(())
}

/// 获取全局实例
pub fn get_hugepage_pool() -> Option<&'static HugePagePool> {
    HUGE_PAGE_POOL.get()
}

/// 全局分配
pub fn allocate_hugepage() -> Option<PhysAddr> {
    get_hugepage_pool()?.allocate()
}

/// 全局释放
pub fn free_hugepage(phys_addr: PhysAddr) -> bool {
    get_hugepage_pool()
        .map(|pool| pool.free(phys_addr))
        .unwrap_or(false)
}

/// 获取全局信息
pub fn get_hugepage_pool_info() -> Option<HugePagePoolInfo> {
    get_hugepage_pool().map(|pool| pool.info())
}