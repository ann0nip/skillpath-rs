# Stack and Storage Choices

**Date**: 2026-12-04  
**Decision**: Chose Rust as the implementation language over Elixir, and JSON file storage over SQLite for persistence.

## Context
Proxify Agentic Engineering Hackathon challenge "Go beyond your stack". Solo developer with TypeScript home stack assigned to FAR distance. Available options at FAR distance included Rust and Elixir. Deadline: Wed 9 Dec 2026 09:00 CET.

The service needs to implement 5 capabilities (batch 1 covers 1-3):
1. Skill profile management
2. Gap analysis
3. Learning path generation
4. Progress tracking (batch 2)
5. Agent feature with LLM integration (batch 2)

All 5 core capabilities MUST be implemented in the chosen language. Judges will score idiomatic code quality.

## Decision: Rust over Elixir

### Rust Advantages
1. **Idiomatic tooling** - `cargo fmt` and `clippy` enforce idiomatic patterns automatically, critical for learning a new language under time pressure
2. **Compile-time safety** - The compiler catches mistakes that would be runtime errors in Elixir, helpful when learning
3. **Strong typing for domain model** - Skills graph, prerequisites, and learning paths map naturally to Rust's type system
4. **Error handling for LLM failures** - Batch 2 requires robust handling when LLM calls fail. Rust's `Result<T, E>` with `thiserror` provides explicit, type-safe error propagation
5. **Agent safety** - Agents often make subtle mistakes. Rust's borrow checker and type system catch many of these at compile time
6. **Performance** - Not a primary concern, but Rust's zero-cost abstractions provide headroom

### Elixir Tradeoffs
- Excellent for concurrent systems and fault tolerance
- OTP would handle LLM failure recovery elegantly
- Pattern matching would be great for skill graph traversal
- BUT: Less familiar compile-time checking, harder to verify correctness under time pressure

### Why It Matters
The hackathon is judged on idiomatic code. Rust's tooling (`rustfmt`, `clippy`) guides toward idiomatic patterns. For a solo dev learning a new language in 5 days, this is essential.

## Decision: JSON File Storage over SQLite

### JSON File Storage Advantages
1. **Simplicity** - Single crate (serde_json), no schema migrations, no connection pooling
2. **Fast iteration** - Easy to inspect and debug data files
3. **Sufficient for MVP** - Profile count expected to be low (hackathon demo)
4. **Atomic writes** - RwLock provides thread-safe access
5. **No dependencies** - SQLite would add complexity for marginal benefit

### SQLite Tradeoffs
- Better for production scale
- Built-in query language
- Atomic transactions
- BUT: Schema migrations, connection management, more moving parts

### Why It Matters
The hackathon deadline is tight. JSON storage delivers all required capabilities with minimal complexity. If this were production code, SQLite would be the choice, but for proving the concept, JSON is sufficient and faster to implement correctly.

## Alternative Considered: In-Memory with Snapshots
Could use in-memory HashMap with periodic snapshots to disk. Rejected because:
- More complex than JSON files
- Risk of data loss on crash (not acceptable even for demo)
- Minimal performance gain for expected scale

## Implementation Notes
- Storage uses `Arc<RwLock<HashMap<String, T>>>` for thread-safe concurrent access
- Each entity type (profiles, gaps, paths) has its own JSON file
- Files are loaded at startup and saved after each mutation
- Error handling uses custom `Result<T, Error>` type

## Web Framework: Axum
Chose Axum over alternatives (Actix-web, Rocket, Warp):
- **Modern** - Built on tokio, hyper, tower
- **Type-safe** - Extractors catch errors at compile time
- **Simple** - Less boilerplate than Actix-web
- **Community** - Active development, good documentation

## Review Date
After batch 1 is complete and PR is open. If JSON storage becomes a bottleneck, can migrate to SQLite in batch 2 without changing domain logic.

## Outcome
Successfully implemented capabilities 1-3 with:
- Idiomatic Rust passing `cargo fmt --check` and `cargo clippy -- -D warnings`
- 16 unit tests covering core logic
- Clean separation of concerns (domain, storage, api, business logic)
- Type-safe error handling throughout
