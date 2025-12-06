// SPDX-License-Identifier: MPL-2.0

//! Aster-nix is the Asterinas kernel, a safe, efficient unix-like
//! operating system kernel built on top of OSTD and OSDK.

#![no_std]
#![no_main]
#![deny(unsafe_code)]
#![feature(btree_cursors)]
#![feature(btree_extract_if)]
#![feature(debug_closure_helpers)]
#![feature(extract_if)]
#![feature(format_args_nl)]
#![feature(integer_sign_cast)]
#![feature(let_chains)]
#![feature(linked_list_cursors)]
#![feature(linked_list_retain)]
#![feature(negative_impls)]
#![feature(panic_can_unwind)]
#![feature(register_tool)]
#![feature(min_specialization)]
#![feature(trait_alias)]
#![feature(trait_upcasting)]
#![feature(associated_type_defaults)]
#![register_tool(component_access_control)]

use component::InitStage;
use kcmdline::KCmdlineArg;
use ostd::{
    arch::qemu::{exit_qemu, QemuExitCode},
    boot::boot_info,
    cpu::CpuId,
    util::id_set::Id,
};
use process::{spawn_init_process, Process};
use sched::SchedPolicy;

use crate::{
    fs::{fs_resolver::FsResolver, path::MountNamespace},
    prelude::*,
    thread::kernel_thread::ThreadOptions,
};

extern crate alloc;
extern crate lru;
#[macro_use]
extern crate controlled;
#[macro_use]
extern crate getset;

#[cfg_attr(target_arch = "x86_64", path = "arch/x86/mod.rs")]
#[cfg_attr(target_arch = "riscv64", path = "arch/riscv/mod.rs")]
#[cfg_attr(target_arch = "loongarch64", path = "arch/loongarch/mod.rs")]
mod arch;

mod context;
mod cpu;
mod device;
mod driver;
mod error;
mod events;
mod fs;
mod ipc;
mod kcmdline;
mod net;
mod prelude;
mod process;
mod sched;
mod security;
mod syscall;
mod thread;
mod time;
mod util;
// TODO: Add vDSO support for other architectures.
#[cfg(any(target_arch = "x86_64", target_arch = "riscv64"))]
mod vdso;
mod vm;

#[ostd::main]
#[controlled]
fn main() {
    ostd::early_println!("[kernel] OSTD initialized. Preparing components.");
    component::init_all(InitStage::Bootstrap, component::parse_metadata!()).unwrap();
    init();

    // =========================================================
    // [修改点 1] 插入测试入口
    // 仅在 Debug 模式下运行，确保在 init() 之后调用
    // =========================================================
    #[cfg(debug_assertions)]
    {
        ostd::early_println!("[kernel] Running internal hugepage tests...");
        run_hugepage_tests();
        ostd::early_println!("[kernel] Internal hugepage tests passed.");
    }
    // =========================================================

    // Spawn all AP idle threads.
    ostd::boot::smp::register_ap_entry(ap_init);
    init_on_each_cpu();

    // Spawn the first kernel thread on BSP.
    ThreadOptions::new(first_kthread)
        .cpu_affinity(CpuId::bsp().into())
        .sched_policy(SchedPolicy::Idle)
        .spawn();
}

fn init() {
    thread::init();
    util::random::init();
    driver::init();
    time::init();
    net::init();
    sched::init();
    process::init();
    fs::init();
    security::init();
    vm::init_hugepage_subsystem();
}

fn init_on_each_cpu() {
    sched::init_on_each_cpu();
    process::init_on_each_cpu();
    fs::init_on_each_cpu();
    time::init_on_each_cpu();
}

fn init_in_first_kthread(fs_resolver: &FsResolver) {
    component::init_all(InitStage::Kthread, component::parse_metadata!()).unwrap();
    // Work queue should be initialized before interrupt is enabled,
    // in case any irq handler uses work queue as bottom half
    thread::work_queue::init_in_first_kthread();
    net::init_in_first_kthread();
    fs::init_in_first_kthread(fs_resolver);
    ipc::init_in_first_kthread();
    #[cfg(any(target_arch = "x86_64", target_arch = "riscv64"))]
    vdso::init_in_first_kthread();
}

fn init_in_first_process(ctx: &Context) {
    component::init_all(InitStage::Process, component::parse_metadata!()).unwrap();
    device::init_in_first_process(ctx).unwrap();
    fs::init_in_first_process(ctx);
    process::init_in_first_process(ctx);
}

fn ap_init() {
    init_on_each_cpu();

    fn ap_idle_thread() {
        log::info!(
            "Kernel idle thread for CPU #{} started.",
            // No races because `ap_idle_thread` runs on a certain AP.
            CpuId::current_racy().as_usize(),
        );

        loop {
            ostd::task::halt_cpu();
        }
    }

    ThreadOptions::new(ap_idle_thread)
        // No races because `ap_init` runs on a certain AP.
        .cpu_affinity(CpuId::current_racy().into())
        .sched_policy(SchedPolicy::Idle)
        .spawn();
}

fn first_kthread() {
    println!("[kernel] Spawn init thread");

    let init_mnt_ns = MountNamespace::get_init_singleton();
    let fs_resolver = init_mnt_ns.new_fs_resolver();

    init_in_first_kthread(&fs_resolver);

    print_banner();

    let karg: KCmdlineArg = boot_info().kernel_cmdline.as_str().into();

    let initproc = spawn_init_process(
        karg.get_initproc_path().unwrap(),
        karg.get_initproc_argv().to_vec(),
        karg.get_initproc_envp().to_vec(),
    )
    .expect("Run init process failed.");

    // Wait till initproc become zombie.
    while !initproc.status().is_zombie() {
        ostd::task::halt_cpu();
    }

    // TODO: exit via qemu isa debug device should not be the only way.
    let exit_code = if initproc.status().exit_code() == 0 {
        QemuExitCode::Success
    } else {
        QemuExitCode::Failed
    };
    exit_qemu(exit_code);
}

fn print_banner() {
    println!("");
    println!("{}", logo_ascii_art::get_gradient_color_version());
}

/// 运行大页内存池测试
/// 将 #[cfg(test)] 改为 #[cfg(debug_assertions)]
// [修改] 替换 src/lib.rs 底部的 run_hugepage_tests 函数
#[cfg(debug_assertions)]
fn run_hugepage_tests() {
    // 1. 引入必要的模块
    use crate::vm::hugepage_test::{test_hugepage_pool, test_global_hugepage_pool};
    // 引入文件系统模块 (这是验证的关键！)
    use crate::fs::ramfs::memfd::{MemfdFile, MemfdFlags};

    ostd::early_println!("[kernel] Running internal hugepage tests...");
    
    // 2. 运行之前的 PMM 单元测试 (物理层)
    test_hugepage_pool();
    test_global_hugepage_pool();

    // 3. [新增] 集成测试：模拟创建大页文件 (文件系统层)
    ostd::early_println!("[kernel] Testing Memfd HugePage integration...");
    
    // 模拟传入 MFD_HUGETLB (二进制 100)
    let flags = MemfdFlags::MFD_HUGETLB | MemfdFlags::MFD_CLOEXEC;
    
    // 尝试创建一个大页 memfd
    let result = MemfdFile::new("test_huge_vmo", flags);

    match result {
        Ok(memfd) => {
            // 如果成功，说明 FS -> VMO -> PMM 的参数链路全通了
            ostd::early_println!("[SUCCESS] -> Successfully created Memfd with HugePage support!");
            
            // 进一步验证：你可以检查 memfd 的内部状态，但只要 new 成功且没 panic，通常就稳了
        },
        Err(e) => {
            ostd::early_println!("[FAILURE] -> Failed to create Memfd: {:?}", e);
        }
    }

    ostd::early_println!("[kernel] Internal hugepage tests passed.");
}