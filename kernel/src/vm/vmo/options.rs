// SPDX-License-Identifier: MPL-2.0

//! Options for allocating root and child VMOs.

use core::sync::atomic::AtomicUsize;

use align_ext::AlignExt;
use ostd::mm::{FrameAllocOptions, UFrame, USegment};
use xarray::XArray;

// [修改 1] 引入大页相关定义
use crate::vm::hugepage::{allocate_hugepage, HUGEPAGE_SIZE, PAGE_SIZE};
use super::{Pager, Vmo, VmoFlags, WritableMappingStatus};
use crate::prelude::*;

use crate::vm::vmo::PageSize; // <--- 修正路径

/// Options for allocating a root VMO.
pub struct VmoOptions {
    size: usize,
    flags: VmoFlags,
    pager: Option<Arc<dyn Pager>>,
    // [修改 2] 增加 page_size 字段
    page_size: PageSize,
}

impl VmoOptions {
    /// Creates a default set of options with the specified size of the VMO
    /// (in bytes).
    ///
    /// The size of the VMO will be rounded up to align with the page size.
    pub fn new(size: usize) -> Self {
        Self {
            size,
            flags: VmoFlags::empty(),
            pager: None,
            // [修改 3] 默认使用 4KB 页
            page_size: PageSize::Size4K,
        }
    }

    /// Sets the VMO flags.
    pub fn flags(mut self, flags: VmoFlags) -> Self {
        self.flags = flags;
        self
    }

    /// Sets the pager of the VMO.
    pub fn pager(mut self, pager: Arc<dyn Pager>) -> Self {
        self.pager = Some(pager);
        self
    }

    // =================================================================
    // [修改 4] 增加 page_size 的 setter 方法
    // =================================================================
    pub fn page_size(mut self, size: PageSize) -> Self {
        self.page_size = size;
        self
    }
}

impl VmoOptions {
    /// Allocates the VMO according to the specified options.
    pub fn alloc(self) -> Result<Arc<Vmo>> {
        let VmoOptions {
            size,
            flags,
            pager,
            page_size, // <--- 1. 解构出 page_size
        } = self;

        // <--- 2. 把 page_size 传给 alloc_vmo
        // (注意：这里会报错，因为 alloc_vmo 还没准备好接收它，这是下一步要做的事)
        let vmo = alloc_vmo(size, flags, pager, page_size)?;
        
        Ok(Arc::new(vmo))
    }
}

// [修改 7] alloc_vmo 接收 page_size 参数
// 请替换整个 alloc_vmo 函数
fn alloc_vmo(
    size: usize,
    flags: VmoFlags,
    pager: Option<Arc<dyn Pager>>,
    page_size: PageSize, 
) -> Result<Vmo> {
    // 1. 将枚举转换为具体的字节数 (usize)
    let page_bytes = match page_size {
        PageSize::Size4K => 4096,
        PageSize::Size2M => 2 * 1024 * 1024,
    };

    // 2. 按照指定的页大小对齐
    let size = size.align_up(page_bytes);
    
    // 3. 【修复】传递第 3 个参数：page_bytes
    // (之前的报错 E0061 就是因为缺了这个参数)
    let pages = committed_pages_if_continuous(flags, size, page_bytes)?;
    
    let writable_mapping_status = pager.as_ref().map(|_| WritableMappingStatus::default());
    
    Ok(Vmo {
        pager,
        flags,
        pages,
        size: AtomicUsize::new(size),
        writable_mapping_status,
        page_size, 
    })
}

// [修改 9] 处理大页分配逻辑
fn committed_pages_if_continuous(
    flags: VmoFlags, 
    size: usize,
    page_size: usize
) -> Result<XArray<UFrame>> {
    // 如果没有 CONTIGUOUS 标志，暂时不需要立即分配物理内存（按需分配）
    // 但如果是大页模式且通过 memfd 创建，通常不需要 CONTIGUOUS 标志也会在 PageFault 时分配
    // 这里我们先保留原有逻辑：只有 CONTIGUOUS 时才立即分配。
    // 注意：memfd 实际上是按需分配的 (Lazy)，所以这里会返回空的 XArray。
    // 真正的分配发生在缺页异常或者 VMO resize 时。
    //
    // ⚠️ 特殊情况：如果用户真的传了 CONTIGUOUS 且是 大页
    
    if flags.contains(VmoFlags::CONTIGUOUS) {
        let committed_pages = XArray::new();
        let mut locked_pages = committed_pages.lock();
        
        // [关键逻辑] 分支处理：大页 vs 普通页
        if page_size == HUGEPAGE_SIZE {
            let frames_num = size / HUGEPAGE_SIZE;
            for i in 0..frames_num {
                // 调用我们在 vm/hugepage.rs 里写的分配器
                let phys_addr = allocate_hugepage()
                    .ok_or(Errno::ENOMEM)?;
                
                // 将大页转换成 UFrame
                // 注意：这里我们假设 UFrame 可以表示大页，或者我们用多个连续的 UFrame 来表示
                // 由于 Asterinas 的 UFrame 通常是 4K 的，这里比较 tricky。
                // 简单的做法是：只存大页的起始物理地址对应的 Frame。
                // 但更好的做法是：如果 VMO 支持大页，XArray 里存的应该是 Huge Frame。
                
                // 这里为了简化，我们假设 VMO 内部还是以 4K 为单位索引，
                // 但物理内存是连续的。
                // 不过，为了真正支持 HugePage 映射，我们需要在 VMO 里记录“这是一个大页”。
                // 目前 VMO 结构体里没有 page_size 字段，这可能导致后续映射时不知道它是大页。
                
                // 🚨 修正方案：
                // 由于我们不能轻易修改 VMO 结构体（牵一发道全身），
                // 这里的折中方案是：分配物理大页，但把它拆成 512 个 4K Frame 填进去。
                // 这样在 Page Fault 时，虽然我们拿到的是 4K Frame，但它们物理上是连续的。
                // 
                // 真正的 2MB 映射需要在 PageFaultHandler 里做判断：
                // "如果这个 VMO 是 memfd 大页类型的，尝试建立大页映射"。
                
                // 鉴于 memfd 是按需分配的 (Lazy)，这里其实大部分情况走不到 CONTIGUOUS 分支。
                // memfd_create 创建的 VMO 默认是不带 CONTIGUOUS 的。
                // 所以重点是 PageCache 里的分配逻辑。
                
                // 暂时回退到普通分配逻辑，因为 memfd 不走这条路。
                return_errno!(Errno::ENOMEM); // 暂时不支持 CONTIGUOUS 的大页立即分配
            }
        } else {
            // 普通 4K 页分配
            let frames_num = size / PAGE_SIZE;
            let segment: USegment = FrameAllocOptions::new().alloc_segment(frames_num)?.into();
            let mut cursor = locked_pages.cursor_mut(0);
            for frame in segment {
                cursor.store(frame);
                cursor.next();
            }
        }
        
        drop(locked_pages);
        Ok(committed_pages)
    } else {
        // otherwise, we wait for the page is read or write
        Ok(XArray::new())
    }
}

#[cfg(ktest)]
mod test {
    use ostd::{mm::VmIo, prelude::*};

    use super::*;

    #[ktest]
    fn alloc_vmo() {
        let vmo = VmoOptions::new(PAGE_SIZE).alloc().unwrap();
        assert_eq!(vmo.size(), PAGE_SIZE);
        // the vmo is zeroed once allocated
        assert_eq!(vmo.read_val::<usize>(0).unwrap(), 0);
    }

    #[ktest]
    fn alloc_continuous_vmo() {
        let vmo = VmoOptions::new(10 * PAGE_SIZE)
            .flags(VmoFlags::CONTIGUOUS)
            .alloc()
            .unwrap();
        assert_eq!(vmo.size(), 10 * PAGE_SIZE);
    }

    #[ktest]
    fn write_and_read() {
        let vmo = VmoOptions::new(PAGE_SIZE).alloc().unwrap();
        let val = 42u8;
        // write val
        vmo.write_val(111, &val).unwrap();
        let read_val: u8 = vmo.read_val(111).unwrap();
        assert_eq!(val, read_val);
        // bit endian
        vmo.write_bytes(222, &[0x12, 0x34, 0x56, 0x78]).unwrap();
        let read_val: u32 = vmo.read_val(222).unwrap();
        assert_eq!(read_val, 0x78563412)
    }

    #[ktest]
    fn resize() {
        let vmo = VmoOptions::new(PAGE_SIZE)
            .flags(VmoFlags::RESIZABLE)
            .alloc()
            .unwrap();
        vmo.write_val(10, &42u8).unwrap();
        vmo.resize(2 * PAGE_SIZE).unwrap();
        assert_eq!(vmo.size(), 2 * PAGE_SIZE);
        assert_eq!(vmo.read_val::<u8>(10).unwrap(), 42);
        vmo.write_val(PAGE_SIZE + 20, &123u8).unwrap();
        vmo.resize(PAGE_SIZE).unwrap();
        assert_eq!(vmo.read_val::<u8>(10).unwrap(), 42);
    }
}