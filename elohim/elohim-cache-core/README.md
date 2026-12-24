# Holochain Cache Core

High-performance Rust/WASM cache module for Elohim Protocol content.

## Status

`BlobCacheTiersService` uses a TypeScript cache with O(1) LRU eviction
by Map insertion order. It also initializes a reach-aware cache through
`WasmCacheService`. That cache tries the Rust/WASM module unless
`preferWasm` is false. If the module cannot load, it uses TypeScript.

Check `BlobCacheTiersService.cacheImplementation` after initialization
to see which reach-aware backend loaded (`wasm` or `typescript`).

## Build

```bash
cargo build --target wasm32-unknown-unknown --release
cargo test
```

## Features

- **O(log n)** LRU eviction via BTreeMap time index
- **Reach-level isolation**: 8 independent caches (private → commons)
- **Elohim Protocol metadata**: domain, epic, custodian, mastery, priority

## API

```rust
// Core caches
BlobCache::new(max_size_bytes)        // O(log n) per LRU eviction, O(1) average for has()
ChunkCache::new(max_size, ttl_ms)     // TTL-based cache
ReachAwareCache::new(size_per_reach)  // 8 isolated LRU caches

// Operations
cache.put(hash, size, reach, domain, epic, priority)
cache.get(hash) / cache.has(hash) / cache.delete(hash)
cache.stats() / cache.clear()

// Utilities
calculate_priority(reach, proximity, bandwidth, steward, affinity, age_penalty)
calculate_freshness(mastery_level, age_seconds)
```

## Reach Levels

```
0 = Private      4 = Municipal
1 = Invited      5 = Bioregional
2 = Local        6 = Regional
3 = Neighborhood 7 = Commons
```

## Mastery Decay Rates

```
0 NotStarted  → 0.0/day     4 Apply    → 0.015/day
1 Seen        → 0.05/day    5 Analyze  → 0.01/day
2 Remember    → 0.03/day    6 Evaluate → 0.008/day
3 Understand  → 0.02/day    7 Create   → 0.005/day
```
