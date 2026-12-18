# Rust Plugin

Rust development and independent verification expertise with a consistent
preference for highly idiomatic code, clear ownership, and reliable error handling.

## Agents

- `rust-specialist` - use for Rust implementation, refactoring, debugging, and
  idiomatic code review. Covers ownership and borrowing, lifetimes, traits,
  error handling, async concurrency, unsafe code and FFI, and Cargo workflows.
- `rust-verifier` - use after Rust changes are declared complete to independently
  check acceptance criteria, regression coverage, formatting, builds, tests,
  doctests, Clippy, and relevant feature and target combinations. Reports
  evidence, failures, and validation gaps without implementing fixes.

The shared definitions are in `agents/*.agent.md` and are bundled with this
plugin for Claude Code and Copilot. Their prompts are agent-agnostic and inherit
the host's model. The specialist uses the host's available tools; the verifier
uses read, search, and shell tools to run checks without editing project files.

Ask your agent to use `rust-specialist` for a bounded Rust task, such as
implementing a feature or diagnosing a borrow-checker error. It implements
requested changes; explicit review requests remain report-only unless fixes
are requested. It respects the project's Rust edition, minimum supported Rust
version (MSRV), feature flags, target platforms, and existing conventions.

Ask your agent to use `rust-verifier` with the completed change and its acceptance
criteria. It returns `VERIFIED`, `FAILED`, or `INCOMPLETE`, with the actual commands
and outcomes and any missing coverage. Passing compilation alone is not proof
of correct behavior, and unavailable checks remain explicit validation gaps.
