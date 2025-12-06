// SPDX-License-Identifier: MPL-2.0

use super::SyscallReturn;
use crate::{
    fs::{
        file_table::FdFlags,
        ramfs::memfd::{MemfdFile, MemfdFlags, MAX_MEMFD_NAME_LEN},
    },
    prelude::*,
};

pub fn sys_memfd_create(name_addr: Vaddr, flags: u32, ctx: &Context) -> Result<SyscallReturn> {
    // FIXME: When `name` is too long, `read_cstring` returns `EFAULT`.
    let name = ctx
        .user_space()
        .read_cstring(name_addr, MAX_MEMFD_NAME_LEN + 1)?;
    
    // [调试日志] 可以把 flags 打印出来确认
    debug!("sys_memfd_create: name = {:?}, flags = {:#x}", name, flags);

    let fd = {
        let memfd_flags = MemfdFlags::from_bits(flags).ok_or(Errno::EINVAL)?;
        
        let fd_flags = if memfd_flags.contains(MemfdFlags::MFD_CLOEXEC) {
            FdFlags::CLOEXEC
        } else {
            FdFlags::empty()
        };
        
        let file_table = ctx.thread_local.borrow_file_table();
        let mut file_table_locked = file_table.unwrap().write();

        // =============================================================
        // [修改] 删除原有的警告代码块
        // 原代码:
        // if memfd_flags.contains(MemfdFlags::MFD_HUGETLB) {
        //     warn!("`MFD_HUGETLB` not supported");
        // }
        // =============================================================

        // 检查互斥标志
        if memfd_flags.contains(MemfdFlags::MFD_NOEXEC_SEAL | MemfdFlags::MFD_EXEC) {
            return_errno_with_message!(
                Errno::EINVAL,
                "`MFD_EXEC` and `MFD_NOEXEC_SEAL` cannot be specified together"
            );
        }

        // 将 flags 透传给 MemfdFile::new，真正的逻辑将在那里实现
        let memfd_file = MemfdFile::new(name.to_string_lossy().as_ref(), memfd_flags)?;

        file_table_locked.insert(Arc::new(memfd_file), fd_flags)
    };

    Ok(SyscallReturn::Return(fd as _))
}
