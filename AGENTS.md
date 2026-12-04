# Agent Development Guide

## Project Overview
Learning Path Service - A Rust-based API for generating personalized learning paths based on skill gaps and goals.

This is a hackathon project (Proxify "Go beyond your stack") implementing a service with 5 core capabilities:
1. **Skill Profile Management** - Store and manage developer skills, levels, and goals
2. **Gap Analysis** - Identify missing skills for a goal based on the skill graph
3. **Learning Path Generation** - Create ordered, prerequisite-aware learning paths
4. **Progress Tracking** - (Batch 2) Mark steps complete and track progress
5. **Agent Feature** - (Batch 2) LLM integration with robust error handling

**Current Status**: Batch 1 complete (capabilities 1-3)

## Stack & Architecture
- **Language**: Rust (idiomatic, edition 2021)
- **Web Framework**: Axum (HTTP JSON API)
- **Storage**: JSON file-based with RwLock for concurrency
- **Error Handling**: Custom Result type with thiserror
- **Skills Graph**: Loaded from `skills.json` with parent-child relationships

### Design Principles
1. **Rust-only core** - All 5 capabilities MUST be implemented in Rust
2. **No secrets in repo** - Use environment variables for sensitive data
3. **No unwrap in production code** - Use `Result` and `?` operator
4. **Idiomatic Rust** - Follow clippy and rustfmt recommendations
5. **Testable** - Unit tests for domain logic, integration tests for API

### Module Structure
```
src/
├── lib.rs           # Public module exports
├── main.rs          # Server entry point
├── domain.rs        # Domain types (Profile, Skill, Gap, LearningPath)
├── error.rs         # Error types with Display and Error traits
├── skill_graph.rs   # Skill graph loading and validation
├── storage.rs       # JSON file persistence
├── gap_analysis.rs  # Gap analysis logic
├── learning_path.rs # Learning path generation (topological sort)
└── api.rs           # Axum HTTP handlers
```

## Conventions
- **Commits**: Small, frequent, descriptive messages (git history is judged)
- **Git Identity**: MUST use repo owner's identity (see git config)
- **No force push**: Never rewrite history on the branch
- **Tests**: Run before committing - `cargo test`
- **Formatting**: Run before committing - `cargo fmt`
- **Linting**: Run before committing - `cargo clippy -- -D warnings`

## Verification Commands
```bash
# Build
cargo build

# Run all tests
cargo test

# Check formatting
cargo fmt --check

# Run clippy (treats warnings as errors)
cargo clippy -- -D warnings

# Run the service locally
cargo run
# Or with environment variables:
# HOST=127.0.0.1 PORT=3000 DATA_DIR=./data cargo run
```

## Development Workflow
1. Make changes to code
2. Run tests: `cargo test`
3. Format code: `cargo fmt`
4. Run clippy: `cargo clippy -- -D warnings`
5. Commit with descriptive message
6. Push to branch (NOT main)

## API Endpoints

### Profile Management
- `POST /profiles` - Create new profile
- `GET /profiles/:id` - Get profile
- `PUT /profiles/:id` - Update profile

### Gap Analysis
- `POST /profiles/:id/gap/analyze` - Analyze skill gaps
- `GET /profiles/:id/gap` - Get gap analysis
- `POST /profiles/:id/gap/skills` - Add custom skill to gap
- `DELETE /profiles/:id/gap/skills/:skill_id` - Remove skill from gap

### Learning Path
- `POST /profiles/:id/learning-path/generate` - Generate learning path
- `GET /profiles/:id/learning-path` - Get learning path

### Health Check
- `GET /health` - Service health status

## Future Work (Batch 2)
- Progress tracking (mark steps complete)
- LLM agent feature with robust error handling
- More sophisticated prerequisite resolution
- Path adaptation when goals change

## Secrets Management
No secrets are currently needed. When adding LLM integration:
- Never commit API keys
- Use environment variables
- Document in `.env.example`
- Reference in AGENTS.md
