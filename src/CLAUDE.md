# Ease Audits Plus - Coding Standards

## CRITICAL: Test-First Development Workflow (NON-NEGOTIABLE)

**STOP! Before writing ANY production code, you MUST follow this workflow. No exceptions.**

**Step 1: Create a todo list with these MANDATORY items:**

```
1. [ ] Write unit tests for new functions/logic (tests/*.test.ts)
2. [ ] Write E2E tests for user-facing features (tests/e2e/*.spec.ts)
3. [ ] Implement the feature/fix
4. [ ] Run unit tests - all tests must pass
5. [ ] Run E2E tests - verify they pass
6. [ ] build the app - must succeed
7. [ ] Commit code WITH tests in the same commit
```

**Step 2: Write tests FIRST (or concurrently), then implement.**

This is not optional. Every code change needs tests. If you find yourself writing code before tests, STOP and write the tests first.

**DO NOT commit code without tests. DO NOT treat testing as optional or as an afterthought. DO NOT skip E2E tests for user-facing features. Always validate that the test harness is working. Report immediately any authentication or framework errors. Do not just skip the tests silently**

---

## Testing Requirements (MANDATORY)

**Every feature, enhancement, or bug fix MUST include:**

1. **Unit Tests** - Test the core logic/functions
   - Frontend: place alongside source with `.test.ts` extension
   - Rust: place in `src-tauri/tests/` as integration tests
   - Test edge cases and error conditions
   - **Write tests BEFORE or DURING implementation, not after**

2. **Rust E2E / Integration Tests** - Test Tauri commands end-to-end
   - Place in `src-tauri/tests/` directory
   - **MUST call the actual Rust function** with real files and a tokio runtime
   - **MUST include a timeout** (e.g., `tokio::time::timeout(Duration::from_secs(30), ...)`)
     to catch deadlocks and hangs — these are silent failures that source-code tests miss
   - Use `#[tokio::test(flavor = "multi_thread", worker_threads = 2)]`
   - Create temp dirs with real test files, verify the output files exist
   - Example: `src-tauri/tests/face_save_e2e_test.rs`

3. **Frontend E2E Tests** - Test user-facing functionality
   - Place in `tests/e2e/` directory with `.spec.ts` extension
   - Test the happy path and key error states
   - **MUST perform actual CRUD operations** (create, read, update, delete)
   - **DO NOT just check if pages load** - actually fill forms and submit them

   **IMPORTANT**: Source-code structural tests (checking strings in source) are NOT a substitute
   for E2E tests. They verify code *looks* right but not that it *works*. Any feature that
   involves Tauri invoke() calls MUST have a Rust integration test that exercises the actual
   command function.



---

## CRITICAL: Tauri Async/Blocking Command Rules

**Any `#[tauri::command] async fn` that does heavy blocking work MUST use `tokio::task::spawn_blocking`.**

Blocking work includes:
- `std::sync::Mutex` locks (e.g., ONNX MODEL_SESSION)
- ONNX model loading or inference (`face_embedding::embed_face`, `try_compute_embedding`)
- Heavy image processing (`image::open`, resize, save on large files)
- Any CPU-bound work taking >50ms

**Why:** Tauri async commands run on the tokio runtime. Blocking the worker thread deadlocks the entire command pipeline — the frontend sends `invoke()` but never gets a response. The command appears to hang forever.

**Pattern:**
```rust
#[tauri::command]
pub async fn my_command(arg: String) -> Result<T, String> {
    tokio::task::spawn_blocking(move || {
        // All blocking work here
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}
```

**Tests:** `src-tauri/tests/async_blocking_test.rs` enforces this. Any new command using Mutex/ONNX must be added to the test.

---

## Before Submitting Work

Checklist:
- [ ] Unit tests written and passing
- [ ] E2E tests written for user-facing features and passing
- [ ] `npx vitest run` passes all tests
- [ ] **`cargo check`** passes (no Rust compilation errors)
- [ ] **`cargo test`** passes (including async_blocking_test)
- [ ] **`npm run build` succeeds** (no type errors, no build failures)
- [ ] Browser console has no critical errors
- [ ] Code follows existing patterns
- [ ] Any new Tauri command with Mutex/ONNX/heavy I/O uses `spawn_blocking`

## Quick Verification Commands

```bash
npx vitest run                           # Frontend tests
cd src-tauri && cargo test               # Rust tests (including blocking safety)
cd src-tauri && cargo check              # Rust type check
npx tsc --noEmit                         # TypeScript type check
```

