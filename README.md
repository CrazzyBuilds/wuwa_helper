# WuWa Helper

A **0-Touch** desktop companion, build optimizer, and combat rotation telemetry tool for *Wuthering Waves*, built with **Tauri v2 (Rust)** and **React / TypeScript**.

> **Anti-Cheat Safety Guarantee (0-Touch):** WuWa Helper **never** reads game memory, injects DLLs, hooks DirectX/Vulkan, modifies game files, intercepts network traffic, or sends synthetic inputs. All telemetry relies strictly on passive OS screen capture (ROI analysis), read-only input logging, and an independent OS overlay window.

## Goals

1. **Build & Echo Optimizer**
   - Full *Wuthering Waves* team rotation damage calculator (including Amplification/Deepen, DEF/RES, and Negative Statuses).
   - Combinatorial Echo solver (`Cost ≤ 12`, Sonata sets, minimum Energy Regen thresholds, `4-3-3-1-1` vs `4-4-1-1-1`).
   - Fair A/B weapon/build comparison (auto re-optimizing Echo loadouts per option) and weak-link / farm priority scoring.
   - Community JSON import & Discord bot build-card OCR import.
2. **Combat Telemetry & Rotation Analyzer (ToA & WhiWa)**
   - Lightweight real-time overlay (3★ pace indicator, rolling team DPS, rotation & buff timers).
   - Post-run timeline dashboard (boss HP / real DPS vs theoretical team DPS, active character field time, input track).
   - Automatic **Build Issue vs. Skill/Rotation Issue** clearability diagnostic.

## Platform Support

- **v1 Target:** Windows (Keyboard & Mouse)
- **Planned:** Linux (PipeWire / `evdev` / Wayland) and Gamepad support (`gilrs`) — isolated behind platform traits in `crates/wuwa-capture`.

## Architecture

- `crates/wuwa-domain` — Pure Rust core (damage engine, echo optimizer, rotation & run analyzer).
- `crates/wuwa-data` — Versioned static game datasets & local SQLite persistence.
- `crates/wuwa-capture` — Platform-abstracted `FrameSource`, `InputSource`, and `OcrEngine` (Windows DXGI/Raw Input, plus deterministic video replay adapter for testing).
- `src-tauri` — Tauri v2 shell (multi-window Dashboard + Overlay, typed IPC).
- `src` — React + TypeScript frontend (Vite, Biome, Vitest).

## Status

Early architecture & setup phase.

## License

[MIT](LICENSE)
