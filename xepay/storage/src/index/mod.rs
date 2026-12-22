// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Optional indexes that the node keeps next to its consensus data. They are not part of
//! consensus: a node without them validates and relays exactly the same.

pub mod addr_index;
