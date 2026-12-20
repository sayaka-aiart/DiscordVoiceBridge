// Copyright 2026 Emana Sayaka
// SPDX-License-Identifier: Apache-2.0

//! 名前つきの共有メモリと時刻（Windows）。

use std::{ffi::c_void, sync::OnceLock};

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        },
        System::{
            Memory::{
                CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEM_COMMIT, MEMORY_BASIC_INFORMATION,
                MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE,
                SEC_RESERVE, UnmapViewOfFile, VirtualAlloc, VirtualQuery,
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        },
    },
    core::{Error, PCWSTR},
};

use crate::{LinkError, Memory};

/// 共有メモリ1つと、それをこのプロセスから見る窓。手放すと、窓を閉じる（共有メモリは、
/// 誰も開いていなくなったら消える）。
pub(crate) struct Mapping {
    handle: HANDLE,
    view: *mut u8,
    len: usize,
    existed: bool,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn system_error() -> LinkError {
    LinkError::System(Error::from_thread().message())
}

impl Mapping {
    /// 作る（同じ名前のものがあれば、それを開く）。中身は、[`Mapping::commit`] で割り当てるまで使えない。
    pub(crate) fn create(name: &str, len: usize) -> Result<Self, LinkError> {
        let name = wide(name);
        // SAFETY: 名前は 0 で終わる。ページファイルを裏にした共有メモリを、予約だけで作る。
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE | SEC_RESERVE,
                (len as u64 >> 32) as u32,
                len as u32,
                PCWSTR(name.as_ptr()),
            )
        }
        .map_err(|err| LinkError::System(err.message()))?;
        // SAFETY: 直前の呼び出しの結果を見るだけ。
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // SAFETY: 開いたばかりの共有メモリを、作った大きさで見る。
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, len) };
        if view.Value.is_null() {
            let err = system_error();
            // SAFETY: 開いたものを閉じる。
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(err);
        }
        Ok(Self {
            handle,
            view: view.Value.cast(),
            len,
            existed,
        })
    }

    /// あるものを開く。なければ `None`。
    pub(crate) fn open(name: &str) -> Option<Self> {
        let name = wide(name);
        // SAFETY: 名前は 0 で終わる。
        let handle =
            unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(name.as_ptr())) }
                .ok()?;
        // SAFETY: 開いた共有メモリの全体を見る。
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 0) };
        if view.Value.is_null() {
            // SAFETY: 開いたものを閉じる。
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }
        let len = view_len(view.Value);
        Some(Self {
            handle,
            view: view.Value.cast(),
            len,
            existed: true,
        })
    }

    /// 作ろうとしたとき、すでにあったか。
    pub(crate) fn existed(&self) -> bool {
        self.existed
    }

    /// 窓の大きさ。
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn memory(&self) -> Memory {
        Memory { base: self.view }
    }

    /// `offset` から `len` バイトを使えるようにする（どの窓から見ても使えるようになる）。
    pub(crate) fn commit(&self, offset: usize, len: usize) -> Result<(), LinkError> {
        if offset.checked_add(len).is_none_or(|end| end > self.len) {
            return Err(LinkError::System("範囲の外です".into()));
        }
        // SAFETY: 範囲は窓の中。
        let committed = unsafe {
            VirtualAlloc(
                Some(self.view.add(offset).cast::<c_void>().cast_const()),
                len,
                MEM_COMMIT,
                PAGE_READWRITE,
            )
        };
        if committed.is_null() {
            return Err(system_error());
        }
        Ok(())
    }

    /// `offset` から続けて、使えるようになっている大きさ。
    pub(crate) fn committed_from(&self, offset: usize) -> usize {
        let mut at = offset;
        while at < self.len {
            let Some(info) = query(self.view.wrapping_add(at).cast()) else {
                break;
            };
            if info.State != MEM_COMMIT {
                break;
            }
            let end = info.BaseAddress as usize + info.RegionSize - self.view as usize;
            if end <= at {
                break;
            }
            at = end;
        }
        at.min(self.len) - offset.min(self.len)
    }
}

fn query(address: *const c_void) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: 調べるだけ（書き換えない）。
    let got = unsafe {
        VirtualQuery(
            Some(address),
            &mut info,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    (got != 0).then_some(info)
}

/// 窓の大きさ（同じ割り当てに属する領域を、端までたどる）。
fn view_len(base: *mut c_void) -> usize {
    let start = base as usize;
    let mut at = start;
    while let Some(info) = query(at as *const c_void) {
        if info.AllocationBase != base || info.RegionSize == 0 {
            break;
        }
        at = info.BaseAddress as usize + info.RegionSize;
    }
    at - start
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: 自分で開いた窓と共有メモリを、1回だけ閉じる。
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.view.cast(),
            });
            let _ = CloseHandle(self.handle);
        }
    }
}

/// いまの時刻（ナノ秒）。OBS の `os_gettime_ns` と同じ計算（切り捨て）。
pub(crate) fn now_ns() -> u64 {
    static FREQUENCY: OnceLock<u64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut frequency = 0i64;
        // SAFETY: 書き込み先は手元の変数。
        let _ = unsafe { QueryPerformanceFrequency(&mut frequency) };
        u64::try_from(frequency).unwrap_or(1).max(1)
    });
    let mut count = 0i64;
    // SAFETY: 書き込み先は手元の変数。
    let _ = unsafe { QueryPerformanceCounter(&mut count) };
    let count = u64::try_from(count).unwrap_or(0);
    ((u128::from(count) * 1_000_000_000) / u128::from(frequency)) as u64
}
