# Repository Workflow Rules (`GogoIsland`)

## Mandatory Pull Request per Task

- Whenever a user prompt results in changes to code, tests, build configuration, workflows, or documentation in `D:\GogoIsland`:
  1. Do not push directly to `main` (and do not leave finished work only uncommitted locally).
  2. Sync with `origin/main` and create or use a dedicated feature/fix/docs branch (for example `feat/...`, `fix/...`, or `docs/...`) branched from `origin/main`.
  3. Preserve unrelated local user files in the working tree (do not stage unrelated files blindly).
  4. Verify changes locally (`powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package`, `ctest --test-dir build --output-on-failure`, and `.\build\GogoIsland.exe --click-test` when UI, hit-testing, or layout changes).
  5. Commit cleanly, push the branch to `origin`, and open a GitHub Pull Request targeting `main` (`gh pr create`) using `.github/PULL_REQUEST_TEMPLATE.md`.
  6. Include the Pull Request URL, branch name, exact checks run, and modified files in the final response.
- Do **not** merge the Pull Request, create tags, or publish releases unless explicitly instructed by the user.
- Skip creating a branch/PR for read-only questions or explanations that make no repository changes.

## Project Constraints

- Keep `100%` Native Windows C++20 (`Win32` + `Windows.UI.Composition` + `Direct3D 11` / `Direct2D` / `DirectWrite` + `C++/WinRT`). Do not add WebView, Electron, Qt, .NET, telemetry, or microphone permissions.
- Never modify `D:\GogoJarvis`.
