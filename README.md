# Learning Path Service

A Rust-based HTTP API service that generates personalized learning paths for developers based on their current skills and goals.

## Stack
- **Language**: Rust
- **Web Framework**: Axum
- **Persistence**: JSON file storage
- **Runtime**: Tokio (async)

## Features
1. **Skill Profile Management** - Store developer skills with levels and experience
2. **Gap Analysis** - Identify missing skills for a goal using a skill graph
3. **Learning Path Generation** - Create ordered learning paths respecting prerequisites

## Quick Start

### Prerequisites
- Rust 1.100.1 or later (or stable)
- Cargo

### Build and Run
```bash
# Install dependencies and build
cargo build

# Run the service
cargo run

# Or with custom configuration
HOST=127.0.0.1 PORT=3000 DATA_DIR=./data cargo run
```

The service will start on `http://127.0.0.1:3000` by default.

### Configuration
Environment variables:
- `HOST` - Server host (default: `127.0.0.1`)
- `PORT` - Server port (default: `3000`)
- `DATA_DIR` - Data storage directory (default: `./data`)
- `SKILLS_FILE` - Path to skills.json (default: `./skills.json`)

## API Examples

### 1. Create a Profile
```bash
curl -X POST http://127.0.0.1:3000/profiles \
  -H "Content-Type: application/json" \
  -d '{
    "name": "Juan Developer",
    "current_skills": [
      {
        "skill_id": 7,
        "level": "expert",
        "experience_months": 36
      },
      {
        "skill_id": 26,
        "level": "advanced",
        "experience_months": 24
      }
    ],
    "goal": "Become a Rust backend developer"
  }'
```

Response:
```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "name": "Juan Developer",
  "current_skills": [
    {"skill_id": 7, "level": "expert", "experience_months": 36},
    {"skill_id": 26, "level": "advanced", "experience_months": 24}
  ],
  "goal": "Become a Rust backend developer",
  "created_at": "2026-12-04T15:30:00Z"
}
```

### 2. Analyze Skill Gap
```bash
# Replace PROFILE_ID with the actual ID from step 1
curl -X POST http://127.0.0.1:3000/profiles/PROFILE_ID/gap/analyze \
  -H "Content-Type: application/json" \
  -d '{
    "target_skills": [52, 90]
  }'
```

Target skills example:
- 52 = Golang
- 90 = C++
- 7 = JavaScript (already have)
- 26 = TypeScript (already have)

Response:
```json
{
  "profile_id": "550e8400-e29b-41d4-a716-446655440000",
  "missing_skills": [
    {
      "skill_id": 52,
      "skill_name": "Golang",
      "reason": "Target skill for goal",
      "prerequisites": null
    },
    {
      "skill_id": 90,
      "skill_name": "C++",
      "reason": "Target skill for goal",
      "prerequisites": null
    }
  ],
  "timestamp": "2026-12-04T15:31:00Z"
}
```

### 3. Generate Learning Path
```bash
curl -X POST http://127.0.0.1:3000/profiles/PROFILE_ID/learning-path/generate
```

Response:
```json
{
  "profile_id": "550e8400-e29b-41d4-a716-446655440000",
  "steps": [
    {
      "skill_id": 90,
      "skill_name": "C++",
      "estimated_hours": 40,
      "order": 0,
      "prerequisites": null
    },
    {
      "skill_id": 52,
      "skill_name": "Golang",
      "estimated_hours": 40,
      "order": 1,
      "prerequisites": null
    }
  ],
  "total_hours": 80,
  "created_at": "2026-12-04T15:32:00Z"
}
```

### 4. Get Profile
```bash
curl http://127.0.0.1:3000/profiles/PROFILE_ID
```

### 5. Update Profile
```bash
curl -X PUT http://127.0.0.1:3000/profiles/PROFILE_ID \
  -H "Content-Type: application/json" \
  -d '{
    "goal": "Master distributed systems in Rust"
  }'
```

### 6. Add Custom Skill to Gap
```bash
curl -X POST http://127.0.0.1:3000/profiles/PROFILE_ID/gap/skills \
  -H "Content-Type: application/json" \
  -d '{
    "skill_id": 13,
    "reason": "Need Docker for deployment"
  }'
```

### 7. Remove Skill from Gap
```bash
curl -X DELETE http://127.0.0.1:3000/profiles/PROFILE_ID/gap/skills/90
```

## Development

### Run Tests
```bash
cargo test
```

### Format Code
```bash
cargo fmt
```

### Run Linter
```bash
cargo clippy -- -D warnings
```

### Check Everything
```bash
cargo fmt --check && cargo clippy -- -D warnings && cargo test
```

## Skills Graph
The service loads skills from `skills.json` which contains a hierarchical graph of skills. Skills can have parent-child relationships forming a prerequisite chain. For example:
- Programming (id: 1, parent: null)
  - JavaScript (id: 7, parent: 1)
    - TypeScript (id: 26, parent: 7)
    - React.js (id: 9, parent: 7)

## Project Structure
```
.
├── src/
│   ├── lib.rs           # Library exports
│   ├── main.rs          # Server entry point
│   ├── domain.rs        # Domain types
│   ├── error.rs         # Error handling
│   ├── skill_graph.rs   # Skill graph management
│   ├── storage.rs       # JSON persistence
│   ├── gap_analysis.rs  # Gap analysis logic
│   ├── learning_path.rs # Path generation
│   └── api.rs           # HTTP handlers
├── docs/                # Challenge documentation
├── skills.json          # Skill graph data
├── Cargo.toml          # Dependencies
├── AGENTS.md           # Development guide
└── README.md           # This file
```

## License
MIT
