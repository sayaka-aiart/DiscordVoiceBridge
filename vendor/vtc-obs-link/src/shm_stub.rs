// Copyright 2026 Emana Sayaka
// SPDX-License-Identifier: Apache-2.0

//! Windows 以外: 共有メモリは使えない（作れず、開けない）。時刻だけは数える。

use std::{sync::OnceLock, time::Instant};

use crate::{LinkError, Memory};

pub(crate) struct Mapping {
    _never: std::convert::Infallible,
}

impl Mapping {
    pub(crate) fn create(_name: &str, _len: usize) -> Result<Self, LinkError> {
        Err(LinkError::Unsupported)
    }

    pub(crate) fn open(_name: &str) -> Option<Self> {
        None
    }

    pub(crate) fn existed(&self) -> bool {
        match self._never {}
    }

    pub(crate) fn len(&self) -> usize {
        match self._never {}
    }

    pub(crate) fn memory(&self) -> Memory {
        match self._never {}
    }

    pub(crate) fn commit(&self, _offset: usize, _len: usize) -> Result<(), LinkError> {
        match self._never {}
    }

    pub(crate) fn committed_from(&self, _offset: usize) -> usize {
        match self._never {}
    }
}

pub(crate) fn now_ns() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}
