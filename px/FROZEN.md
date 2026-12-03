# px/ is frozen

`px/` is the first, hand-drawn interface of Nemo Monitor. It is kept so that it still builds and so that its tests still pass, and nothing more.

- **No new features go here.** All new work is in `core/` (data and logic, no UI) and `src/` (the egui application).
- Changes to `px/` are only allowed to keep it compiling when `core/` changes underneath it, or to fix a defect that would otherwise ship.
- If something in `px/` and in `src/` should behave the same way, the shared part belongs in `core/`, and `px/` calls it.
